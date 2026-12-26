//! `memoria ack`: record a review result against its exact snapshot.

use memoria_domain::{AckError, AckRequest, InputChange, ReviewNote, ReviewResult, ReviewerName};

use crate::diff::{DiffText, diff_bytes};
use crate::error::{AppError, Detail, DetailMap, Diagnostic, ExitClass, Outcome};
use crate::packet::{
    ContentEncoding, FocusedReviewPacket, ReviewArtifact, compute_token_v3, validate_token_text,
};
use crate::ports::{PacketFailure, PacketSource, Services};
use crate::review_context;
use crate::snapshot::{self, Snapshot};

use super::invalidate::state_error;
use super::{acquire_lock, diff_changes, parse_document};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckArgs {
    pub document: String,
    /// A saved artifact. Without it, `token` alone names the review.
    pub packet: Option<PacketSource>,
    /// The token to check against the artifact. Without it, the token comes
    /// from the decoded, integrity-checked artifact itself.
    pub token: Option<String>,
    pub reviewer: String,
    /// The reviewer's own statement. It counts only where the bytes cannot
    /// tell whether the author changed the document.
    pub result: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckReport {
    pub document: String,
    pub revision: u64,
    pub result: String,
    pub reviewer: String,
    pub cleared: Vec<u64>,
    pub still_pending: Vec<(u64, String)>,
    /// `argument` when `--token` was given, `artifact` otherwise.
    pub token_source: String,
    /// Set when the history check ran out of budget before it verified
    /// every input. The human view prints how to finish it. JSON carries
    /// the same facts in the `historical_coverage` hint.
    pub coverage_stopped: Option<CoverageStopped>,
    /// Documents that still need a review after this one.
    pub pending_documents: u64,
    pub next_action: Option<(String, String)>,
}

/// A history check that ran out of budget during `ack`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageStopped {
    pub verified: usize,
    pub total: usize,
    /// The acknowledged worktree had uncommitted changes, so the reviewed
    /// bytes are committed before `--cover` can find them in HEAD.
    pub worktree_dirty: bool,
}

impl AckReport {
    pub fn to_detail(&self) -> Detail {
        DetailMap::default()
            .text("document", self.document.clone())
            .number("revision", self.revision)
            .text("result", self.result.clone())
            .text("reviewer", self.reviewer.clone())
            .text("token_source", self.token_source.clone())
            .with(
                "cleared_invalidations",
                Detail::list(self.cleared.iter().map(|id| Detail::Number(*id))),
            )
            .with(
                "still_pending_invalidations",
                Detail::list(self.still_pending.iter().map(|(id, reason)| {
                    DetailMap::default()
                        .number("id", *id)
                        .text("reason", reason.clone())
                        .build()
                })),
            )
            .bool("still_pending", !self.still_pending.is_empty())
            .number("pending_documents", self.pending_documents)
            .with(
                "next_action",
                super::plan::next_action_detail(self.next_action.as_ref()),
            )
            .build()
    }
}

fn packet_error(failure: PacketFailure) -> AppError {
    match failure {
        PacketFailure::Io(err) => AppError::io("packet_unreadable", err.to_string()),
        PacketFailure::Invalid { code, message } => AppError::usage(code, message),
    }
}

/// Verify content bodies against the manifest and the token against the
/// packet's snapshot fields. Pure validation before any lock.
pub fn verify_packet(
    services: &Services<'_>,
    packet: &FocusedReviewPacket,
) -> Result<(), AppError> {
    verify_packet_with_hasher(services.hasher, packet)
}

/// Shared integrity gate for acknowledgement and offline snapshot views.
pub fn verify_packet_with_hasher(
    hasher: &dyn crate::ports::FingerprintHasher,
    packet: &FocusedReviewPacket,
) -> Result<(), AppError> {
    let manifest = &packet.manifest;
    let content = &packet.content;
    let mismatch = |what: String| AppError::usage("packet_content_mismatch", what);
    if content.document.path != manifest.document.as_str() {
        return Err(mismatch(format!(
            "document content path {} does not match the manifest document",
            content.document.path
        )));
    }
    let check_body = |name: &str,
                      bytes: u64,
                      hash: memoria_domain::Hash64,
                      encoding: ContentEncoding,
                      body: &[u8]|
     -> Result<(), AppError> {
        if body.len() as u64 != bytes {
            return Err(mismatch(format!(
                "{name}: body has {} bytes but the manifest records {bytes}",
                body.len()
            )));
        }
        if hasher.hash(body) != hash {
            return Err(mismatch(format!(
                "{name}: body hash does not match the manifest"
            )));
        }
        if encoding == ContentEncoding::Utf8 && std::str::from_utf8(body).is_err() {
            return Err(mismatch(format!("{name}: utf8 body is not valid UTF-8")));
        }
        Ok(())
    };
    check_body(
        "document",
        manifest.document_bytes,
        manifest.document_hash,
        content.document.encoding,
        &content.document.body,
    )?;
    if std::str::from_utf8(&content.document.body).is_err() {
        return Err(mismatch("document content must be valid UTF-8".into()));
    }
    if content.files.len() != manifest.files().len() {
        return Err(mismatch(format!(
            "packet has {} file bodies but the manifest lists {}",
            content.files.len(),
            manifest.files().len()
        )));
    }
    for (entry, file) in content.files.iter().zip(manifest.files()) {
        if entry.path != file.path.as_str() {
            return Err(mismatch(format!(
                "file content {} does not match manifest entry {}",
                entry.path, file.path
            )));
        }
        if entry.bytes != file.bytes || entry.hash != file.hash {
            return Err(mismatch(format!(
                "{}: content identity differs from the manifest",
                entry.path
            )));
        }
        check_body(
            &entry.path,
            file.bytes,
            file.hash,
            entry.encoding,
            &entry.body,
        )?;
    }
    if content.imports.len() != manifest.imports().len() {
        return Err(mismatch(format!(
            "packet has {} import bodies but the manifest lists {}",
            content.imports.len(),
            manifest.imports().len()
        )));
    }
    for (entry, import) in content.imports.iter().zip(manifest.imports()) {
        let name = format!("{}#{}", import.document, import.export_id);
        if entry.document != import.document.as_str()
            || entry.export_id != import.export_id.as_str()
        {
            return Err(mismatch(format!(
                "import content {}#{} does not match manifest entry {name}",
                entry.document, entry.export_id
            )));
        }
        if entry.bytes != import.bytes || entry.hash != import.hash {
            return Err(mismatch(format!(
                "{name}: content identity differs from the manifest"
            )));
        }
        check_body(
            &name,
            import.bytes,
            import.hash,
            entry.encoding,
            &entry.body,
        )?;
        if std::str::from_utf8(&entry.body).is_err() {
            return Err(mismatch(format!(
                "{name}: import content must be valid UTF-8"
            )));
        }
    }
    // The full export carries the canonical descriptors for `C` and `B`, so
    // its token is recomputable from the file alone. This proves internal
    // consistency only; the live repository still decides validity.
    let inputs_digest = hasher.hash(&memoria_domain::canonical::encode_inputs(manifest));
    let baseline_digest = hasher.hash(&memoria_domain::canonical::encode_review_baseline(
        packet.binding.baseline.as_ref(),
    ));
    let context_digest = hasher.hash(&memoria_domain::canonical::encode_review_context(
        &packet.binding.context,
    ));
    let expected = compute_token_v3(
        hasher,
        &packet.document,
        packet.review_revision,
        inputs_digest,
        baseline_digest,
        context_digest,
        &packet.covered_invalidations,
    );
    if expected != packet.token {
        return Err(AppError::usage(
            "packet_token_mismatch",
            "the packet token does not match its own snapshot fields",
        ));
    }
    // The captured guidance text, project and section guides alike, must
    // produce the digest the token binds. The four canonical fields of each
    // entry are in the file, so the digest is recomputable from it alone.
    let guidance = &packet.context.guidance;
    if crate::guidance::digest_of(hasher, &guidance.entries) != guidance.digest
        || packet.binding.context.guidance != guidance.digest
        || packet.requirements.guidance_digest != guidance.digest.0
    {
        return Err(mismatch(
            "the packet's guidance text does not produce its recorded guidance digest".into(),
        ));
    }
    // The embedded requirements must describe the same snapshot the packet
    // does, so a full export and a small manifest cannot disagree.
    let requirements = &packet.requirements;
    if requirements.document != packet.document
        || requirements.review_revision != packet.review_revision
        || requirements.token != packet.token
        || requirements.covered_invalidations != packet.covered_invalidations
    {
        return Err(AppError::usage(
            "packet_content_mismatch",
            "the packet's requirements describe a different snapshot than the packet itself",
        ));
    }
    if requirements.snapshot.inputs_digest != inputs_digest
        || requirements.snapshot.baseline_digest != baseline_digest
        || requirements.snapshot.context_digest != context_digest
    {
        return Err(AppError::usage(
            "packet_content_mismatch",
            "the packet's requirements report digests that its own binding does not produce",
        ));
    }
    // A full export carries the complete inventory, so its own counts are
    // checkable without the project.
    if let Some(message) = counts_mismatch(requirements, manifest) {
        return Err(AppError::usage("packet_content_mismatch", message));
    }
    Ok(())
}

/// Compare an artifact's reported boundary counts with a complete manifest.
///
/// A small manifest cannot reconstruct an omitted inventory by itself, so the
/// comparison uses the complete manifest that is already available: the
/// packet's own for a full export, and the rebuilt live one at acknowledgement.
fn counts_mismatch(
    requirements: &crate::review::ReviewManifest,
    manifest: &memoria_domain::InputManifest,
) -> Option<String> {
    let expected = (
        manifest.files().len() as u64,
        manifest.imports().len() as u64,
        manifest.raw_input_bytes(),
    );
    let reported = (
        requirements.scope_files,
        requirements.imports,
        requirements.raw_input_bytes,
    );
    if reported == expected {
        return None;
    }
    Some(format!(
        "the artifact reports {} scope files, {} imports and {} raw input bytes, but the document's scope has {}, {} and {}",
        reported.0, reported.1, reported.2, expected.0, expected.1, expected.2
    ))
}

/// The review requirements of the current snapshot, when they carry `token`.
///
/// The token binds the complete inputs, context, and prior review, so an equal
/// token proves the snapshot is the reviewed one. The caller holds the write
/// lock, and it revalidates the token before the write.
///
/// A token names no input, so a refusal reports what the project can still
/// tell, in this order: the token already recorded a review, a provider needs
/// one first, or something changed. Each is a conflict, as for an artifact.
fn current_artifact(
    services: &Services<'_>,
    snapshot: &Snapshot,
    document: &memoria_domain::DocumentId,
    token: &str,
) -> Result<ReviewArtifact, AppError> {
    let Some(status) = snapshot.status_of(document) else {
        return Err(super::document_not_found(snapshot, document));
    };
    let requirements = super::requirements::build(services, snapshot, document)?;
    if requirements.token == token {
        return Ok(ReviewArtifact::Manifest(Box::new(requirements)));
    }
    let digest = validate_token_text(token).map_err(|m| AppError::usage("token_invalid", m))?;
    if let Some(last) = snapshot
        .state
        .reviews
        .get(document)
        .filter(|last| last.token_digest == digest)
    {
        let next = if status.pending() {
            format!(
                "It needs another review now: run `{}`",
                super::command("review", document)
            )
        } else {
            "It is current and needs no other review".to_string()
        };
        return Err(AppError::new(
            ExitClass::Conflict,
            Diagnostic::error(
                "revision_conflict",
                format!(
                    "that token already recorded revision {} of {document}. {next}",
                    last.revision
                ),
            )
            .at_path(document.as_str())
            .with_details(
                DetailMap::default()
                    .number("current_revision", last.revision)
                    .build(),
            ),
        ));
    }
    if status.waiting() {
        return Err(waits_for_provider(snapshot, document, status, ""));
    }
    let next = if !status.pending() {
        "It is current now and needs no review".to_string()
    } else if snapshot.outdated_imports_of(document).is_empty() {
        format!(
            "Run `{}` again, read what changed, and use the new token",
            super::command("review", document)
        )
    } else {
        format!(
            "Run `{}`, then `{}`, read what changed, and use the new token",
            super::command("render", document),
            super::command("review", document)
        )
    };
    Err(AppError::new(
        ExitClass::Conflict,
        Diagnostic::error(
            "snapshot_changed",
            format!(
                "{document} or something its review covers changed after that token was printed. {next}"
            ),
        )
        .at_path(document.as_str())
        .with_details(
            DetailMap::default()
                .text("reviewed_token", token)
                .text("current_token", requirements.token.clone())
                .build(),
        ),
    ))
}

/// The conflict of an acknowledgement whose document waits for a provider.
fn waits_for_provider(
    snapshot: &Snapshot,
    document: &memoria_domain::DocumentId,
    status: &memoria_domain::DocumentStatus,
    during: &str,
) -> AppError {
    let waiting: Vec<String> = status
        .waiting_on
        .iter()
        .map(|d| d.as_str().to_string())
        .collect();
    AppError::new(
        ExitClass::Conflict,
        Diagnostic::error(
            "dependencies_pending",
            format!(
                "{document} waits for: {}{during}. Next: `{}`",
                waiting.join(", "),
                super::wait_command(snapshot, document)
            ),
        )
        .at_path(document.as_str())
        .with_details(
            DetailMap::default()
                .with("waiting_on", Detail::texts(waiting))
                .build(),
        ),
    )
}

/// A document's bytes without the import bodies that `render` writes.
fn authored_text(
    services: &Services<'_>,
    document: &memoria_domain::DocumentId,
    bytes: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut from = 0;
    for import in &services.markdown.parse(document, bytes).imports {
        out.extend_from_slice(&bytes[from..import.body.start]);
        from = import.body.end;
    }
    out.extend_from_slice(&bytes[from..]);
    out
}

/// Whether the author changed the document since its last review.
///
/// The document's hash answers it, except when a rendered import changed: the
/// hash covers the imported text too. Then the reviewed text from Git answers.
/// `None` without it, and for a first review, so the reviewer's statement
/// counts.
fn derived_result(
    services: &Services<'_>,
    snapshot: &Snapshot,
    document: &memoria_domain::DocumentId,
    current: &memoria_domain::InputManifest,
) -> Option<ReviewResult> {
    let last = snapshot.state.reviews.get(document)?;
    if last.manifest.document_hash == current.document_hash {
        return Some(ReviewResult::NoUpdate);
    }
    let sources = |manifest: &memoria_domain::InputManifest| -> Vec<(String, String)> {
        manifest
            .imports()
            .iter()
            .map(|import| {
                (
                    import.document.as_str().to_string(),
                    import.export_id.as_str().to_string(),
                )
            })
            .collect()
    };
    if last.manifest.imports() == current.imports() || sources(&last.manifest) != sources(current) {
        return Some(ReviewResult::Updated);
    }
    let reviewed = super::history::History::new(services)
        .lookup(
            last.git.base_commit.as_deref(),
            document.as_str(),
            None,
            (last.manifest.document_bytes, last.manifest.document_hash),
        )
        .bytes?;
    let now = snapshot.document_bytes(document);
    Some(
        if authored_text(services, document, &reviewed) == authored_text(services, document, now) {
            ReviewResult::NoUpdate
        } else {
            ReviewResult::Updated
        },
    )
}

pub fn run(services: &Services<'_>, args: &AckArgs) -> Result<Outcome<AckReport>, AppError> {
    // 1. Argument validation without I/O.
    let document = parse_document(&args.document)?;
    if let Some(token) = &args.token {
        validate_token_text(token).map_err(|message| AppError::usage("token_invalid", message))?;
    }
    let reviewer = ReviewerName::parse(&args.reviewer)
        .map_err(|err| AppError::usage("reviewer_invalid", err.to_string()))?;
    let stated = args
        .result
        .as_deref()
        .map(|raw| {
            ReviewResult::parse(raw).ok_or_else(|| {
                AppError::usage(
                    "result_invalid",
                    "--result must be `updated` or `no-update`",
                )
            })
        })
        .transpose()?;
    let note = ReviewNote::parse(&args.note)
        .map_err(|err| AppError::usage("note_invalid", err.to_string()))?;

    // 2. Packet transport, decoding, and integrity before any lock.
    let saved = match (&args.packet, &args.token) {
        (Some(packet), _) => {
            let bytes = services.packet_input.read(packet).map_err(packet_error)?;
            Some(services.packets.decode(&bytes).map_err(packet_error)?)
        }
        (None, Some(_)) => None,
        (None, None) => {
            return Err(AppError::usage(
                "token_required",
                format!(
                    "give the token that `{}` printed with --token, or a saved artifact with --packet",
                    super::command("review", &document)
                ),
            ));
        }
    };
    if let Some(packet) = saved.as_ref().and_then(ReviewArtifact::full) {
        verify_packet(services, packet)?;
    }
    // Without `--token`, the token comes from the artifact, which the codec
    // has already decoded strictly and checked against its integrity digest.
    // The complete token is still recomputed from the repository below.
    let token_source = match &args.token {
        Some(token) => {
            if saved.as_ref().is_some_and(|saved| saved.token() != token) {
                return Err(AppError::usage(
                    "token_mismatch",
                    "--token does not equal the artifact token",
                ));
            }
            "argument"
        }
        None => "artifact",
    };
    if let Some(saved) = &saved {
        validate_token_text(saved.token())
            .map_err(|message| AppError::usage("token_invalid", message))?;
        if saved.document() != &document {
            return Err(AppError::usage(
                "packet_document_mismatch",
                format!(
                    "the artifact describes {} but the command names {document}",
                    saved.document()
                ),
            ));
        }
    }

    // 3. Lock, rebuild the snapshot, and compare. Without a saved artifact the
    // token selects the review: the current snapshot must produce it. The lock
    // comes first, so another writer delays this scan and never breaks it.
    let _guard = acquire_lock(services)?;
    let snapshot = snapshot::build(services)?;
    snapshot.require_valid()?;
    let artifact = match (saved, &args.token) {
        (Some(saved), _) => saved,
        (None, token) => current_artifact(
            services,
            &snapshot,
            &document,
            token.as_deref().unwrap_or_default(),
        )?,
    };
    // The artifact proved the document existed at capture; in an otherwise
    // valid project its disappearance is a snapshot conflict, reported with
    // the artifact baseline, never a request or project validation error.
    let Some(status) = snapshot.status_of(&document) else {
        return Err(match artifact.manifest() {
            Some(manifest) => snapshot_changed(
                &snapshot,
                artifact
                    .full()
                    .expect("a manifest belongs to a full export"),
                &memoria_domain::ManifestDiff::removed(manifest),
            ),
            None => AppError::conflict(
                "snapshot_changed",
                format!("{document} is no longer a tracked document; obtain a fresh review"),
            ),
        });
    };
    // Changed inputs are reported with their exact differences before any
    // readiness diagnostic, so a changed import is never hidden behind
    // `dependencies_pending`.
    let current_manifest = snapshot.manifests.get(&document).cloned().ok_or_else(|| {
        AppError::validation("document_not_found", format!("{document} has no manifest"))
    })?;
    if let Some(packet) = artifact.full() {
        let diff = packet.manifest.diff(&current_manifest);
        if !diff.is_empty() {
            return Err(snapshot_changed(&snapshot, packet, &diff));
        }
    }
    if artifact.full().is_none() {
        // A small artifact carries no reviewed manifest to diff, so the
        // reviewed input digest stands in for it. Reporting it here keeps a
        // changed input from hiding behind a readiness diagnostic.
        inputs_conflict(services, &snapshot, &document, &artifact)?;
    }
    // Guidance is review context, not freshness. A change after the artifact
    // was created invalidates the reviewed context without marking a current
    // document stale, so it is a conflict and never a state write.
    guidance_conflict(
        &snapshot,
        artifact.document(),
        artifact.requirements().guidance_digest,
    )?;
    if status.waiting() {
        return Err(waits_for_provider(&snapshot, &document, status, ""));
    }

    // The real gate for both representations: rebuild every bound component
    // from the repository and recompute the complete v3 token. A small
    // artifact never shrinks what is validated here.
    revalidate_token(services, &snapshot, &document, &artifact)?;
    // The token now proves the artifact describes this exact snapshot, so a
    // disagreement about the boundary counts is a malformed artifact rather
    // than a changed project. Checking it here keeps an ordinary stale
    // artifact reported as the conflict it is.
    if let Some(message) = counts_mismatch(artifact.requirements(), &current_manifest) {
        return Err(AppError::usage("packet_content_mismatch", message));
    }

    let coverage = super::history::History::new(services)
        .coverage(&current_manifest, snapshot.git.base_commit.as_deref());
    let mut reviewed_git = snapshot.git.clone();
    reviewed_git.base_commit = coverage.commit.clone();

    // 4. State transition under the lock with a fresh reload.
    let loaded = services.state.load().map_err(state_error)?;
    let (mut state, expected) = match loaded {
        Some(loaded) => (loaded.state, Some(loaded.bytes)),
        None => (memoria_domain::ReviewState::empty(), None),
    };
    state.validate().map_err(|err| {
        AppError::new(
            ExitClass::Io,
            Diagnostic::error("state_corrupt", err.to_string()).at_path(snapshot::STATE_PATH),
        )
    })?;
    let input_fingerprint = services
        .hasher
        .hash(&memoria_domain::canonical::encode_inputs(&current_manifest));
    let token_digest =
        validate_token_text(artifact.token()).map_err(|m| AppError::usage("token_invalid", m))?;
    // The record never contradicts the bytes. The reviewer's statement counts
    // only where they do not answer.
    let result = derived_result(services, &snapshot, &document, &current_manifest)
        .or(stated)
        .unwrap_or(ReviewResult::Updated);
    services.progress.note(&format!(
        "ack: {document} revision {} -> {} ({})",
        artifact.review_revision(),
        artifact.review_revision() + 1,
        result.as_str()
    ));
    let outcome = state
        .acknowledge(AckRequest {
            document: document.clone(),
            packet_revision: artifact.review_revision(),
            // A small manifest does not copy every unchanged input hash. The
            // recomputed token already proved the complete input manifest is
            // the reviewed one, so the current manifest is that manifest.
            packet_manifest: artifact
                .manifest()
                .cloned()
                .unwrap_or_else(|| current_manifest.clone()),
            current_manifest,
            covered: artifact.covered_invalidations().to_vec(),
            input_fingerprint,
            token_digest,
            guidance: memoria_domain::GuidanceDigest(artifact.requirements().guidance_digest),
            reviewed_at: services.clock.now(),
            reviewer: reviewer.clone(),
            result,
            note,
            git: reviewed_git,
            // Provisional: the final revalidated snapshot below supplies the
            // evidence that is saved.
            coverage: snapshot.scopes.handed_off_subtrees(&document),
        })
        .map_err(|err| match err {
            AckError::SnapshotChanged(diff) => match artifact.full() {
                Some(packet) => snapshot_changed(&snapshot, packet, &diff),
                None => AppError::conflict(
                    "snapshot_changed",
                    format!(
                        "the review inputs changed after the artifact was created; run `{again}` again and reconcile", again = super::command("review", &document)
                    ),
                ),
            },
            AckError::RevisionConflict { packet: p, current } => AppError::new(
                ExitClass::Conflict,
                Diagnostic::error("revision_conflict", format!("the artifact was created for document revision {p}, but the current revision is {current}; obtain a fresh review"))
                    .at_path(document.as_str())
                    .with_details(DetailMap::default().number("packet_revision", p).number("current_revision", current).build()),
            ),
            AckError::InvalidationNotActive { id } => AppError::conflict("invalidation_not_active", format!("invalidation {id} covered by the artifact is no longer active for {document}")),
            AckError::InvalidationReasonMismatch { id, .. } => AppError::conflict("invalidation_reason_mismatch", format!("invalidation {id} has a different stored reason than the artifact")),
            AckError::Counter(err) => AppError::io("state_corrupt", err.to_string()),
        })?;

    // 5. Final revalidation immediately before the durable write.
    let recheck = snapshot::build(services)?;
    recheck.require_valid()?;
    // Exact differences come first, exactly as in the initial phase: a
    // changed export is reported with its identity, sizes, hashes, and
    // packet-baseline text even when it also made a provider pending.
    match (artifact.full(), recheck.manifests.get(&document)) {
        (Some(packet), Some(manifest)) if manifest == &packet.manifest => {}
        (Some(packet), Some(manifest)) => {
            return Err(snapshot_changed(
                &recheck,
                packet,
                &packet.manifest.diff(manifest),
            ));
        }
        (Some(packet), None) => {
            return Err(snapshot_changed(
                &recheck,
                packet,
                &memoria_domain::ManifestDiff::removed(&packet.manifest),
            ));
        }
        // A disappearing README is a snapshot conflict for a small artifact
        // too, and it is reported before any context diagnostic.
        (None, None) => {
            return Err(AppError::new(
                ExitClass::Conflict,
                Diagnostic::error(
                    "snapshot_changed",
                    format!(
                        "{document} was removed during acknowledgement; run `memoria review` again"
                    ),
                )
                .at_path(document.as_str()),
            ));
        }
        (None, Some(_)) => {}
    }
    // Every bound component is rebuilt and compared once more immediately
    // before the compare-and-save, so a concurrent change cannot slip in
    // between the transition and the durable write.
    guidance_conflict(&recheck, &document, artifact.requirements().guidance_digest)?;
    if artifact.full().is_none() {
        inputs_conflict(services, &recheck, &document, &artifact)?;
    }
    if let Some(final_status) = recheck.status_of(&document)
        && final_status.waiting()
    {
        return Err(waits_for_provider(
            &recheck,
            &document,
            final_status,
            " (a dependency changed during acknowledgement)",
        ));
    }
    // The complete v3 token is recomputed once more immediately before the
    // durable write, after the precise readiness diagnostics above.
    revalidate_token(services, &recheck, &document, &artifact)?;
    // Coverage evidence comes from this final snapshot, whose recomputed
    // token just passed. The token binds the handoff list, so these are
    // exactly the handed-off folders the reviewer's scope excluded.
    if let Some(record) = state.reviews.get_mut(&document) {
        record.coverage = memoria_domain::CoverageEvidence::recorded(
            recheck.scopes.handed_off_subtrees(&document),
        );
    }
    services
        .state
        .save(&state, expected.as_deref())
        .map_err(state_error)?;
    let mut diagnostics = snapshot.non_error_diagnostics();
    diagnostics.push(coverage.diagnostic());
    // What is left, from the state just written. No file is read again.
    let statuses = recheck
        .graph
        .as_ref()
        .map(|graph| memoria_domain::schedule(graph, &state, &recheck.manifests))
        .unwrap_or_default();
    diagnostics.extend(super::untracked::warning(services, &recheck, [&document]));
    let coverage_stopped =
        (coverage.commit.is_none() && coverage.budget_ended).then_some(CoverageStopped {
            verified: coverage.verified,
            total: coverage.total,
            worktree_dirty: snapshot.git.worktree_dirty,
        });
    Ok(Outcome::new(
        AckReport {
            document: document.as_str().to_string(),
            revision: outcome.revision,
            result: result.as_str().to_string(),
            reviewer: reviewer.as_str().to_string(),
            cleared: outcome.cleared,
            still_pending: outcome.still_pending,
            token_source: token_source.to_string(),
            coverage_stopped,
            pending_documents: statuses.iter().filter(|status| status.pending()).count() as u64,
            next_action: super::plan::next_action(&recheck, &statuses),
        },
        diagnostics,
    ))
}

/// The result of `memoria ack <DOCUMENT> --cover`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverReport {
    pub document: String,
    pub commit: String,
    pub verified: usize,
    pub total: usize,
    /// The record already had a base commit, so nothing was written.
    pub already_covered: bool,
}

impl CoverReport {
    pub fn to_detail(&self) -> Detail {
        DetailMap::default()
            .text("document", self.document.clone())
            .text("base_commit", self.commit.clone())
            .number("verified_inputs", self.verified as u64)
            .number("total_inputs", self.total as u64)
            .bool("already_covered", self.already_covered)
            .build()
    }
}

/// `memoria ack <DOCUMENT> --cover`: finish the history check of the stored
/// review against HEAD and record HEAD as its base commit.
///
/// Only the base commit changes. The revision, reviewer, result, note,
/// time, and every other field of the record stay as acknowledged. The
/// check reads each reviewed input once at HEAD, in rounds of the ordinary
/// history budget, so a document of any size can finish. If any input
/// differs from HEAD, nothing is written.
pub fn cover(services: &Services<'_>, document: &str) -> Result<Outcome<CoverReport>, AppError> {
    let document = parse_document(document)?;
    let _guard = acquire_lock(services)?;
    let loaded = services.state.load().map_err(state_error)?;
    let Some(loaded) = loaded else {
        return Err(not_reviewed(&document));
    };
    let (mut state, expected) = (loaded.state, loaded.bytes);
    state.validate().map_err(|err| {
        AppError::new(
            ExitClass::Io,
            Diagnostic::error("state_corrupt", err.to_string()).at_path(snapshot::STATE_PATH),
        )
    })?;
    let Some(record) = state.reviews.get(&document) else {
        return Err(not_reviewed(&document));
    };
    let total = record.manifest.files().len() + record.manifest.imports().len() + 1;
    if let Some(commit) = &record.git.base_commit {
        return Ok(Outcome::new(
            CoverReport {
                document: document.as_str().to_string(),
                commit: commit.clone(),
                verified: total,
                total,
                already_covered: true,
            },
            vec![],
        ));
    }
    let head = services
        .git
        .head_commit()
        .map_err(|err| AppError::io("git_unavailable", err.to_string()))?
        .ok_or_else(|| {
            AppError::conflict(
                "coverage_incomplete",
                format!("the repository has no commit yet; commit the reviewed bytes, then run `{cover} --cover`", cover = super::command("ack", &document)),
            )
        })?;
    let result = super::history::cover_at(services, &record.manifest, &head);
    if !result.complete() {
        let cause = if result.failed {
            "Local Git evidence could not be read completely".to_string()
        } else if result.exhausted {
            "an input exceeds the history budget on its own".to_string()
        } else {
            format!(
                "{} of {} reviewed inputs differ from HEAD or are missing there: {}{}",
                result.differing_count,
                result.total,
                result.differing.join(", "),
                if result.differing_count > result.differing.len() {
                    ", ..."
                } else {
                    ""
                }
            )
        };
        return Err(AppError::new(
            ExitClass::Conflict,
            Diagnostic::error(
                "coverage_incomplete",
                format!(
                    "no base commit was recorded for {document}: {cause}. Commit the reviewed bytes, then run `{cover} --cover` again", cover = super::command("ack", &document)
                ),
            )
            .at_path(document.as_str())
            .with_details(
                DetailMap::default()
                    .text("commit", head.clone())
                    .number("verified_inputs", result.verified as u64)
                    .number("total_inputs", result.total as u64)
                    .number("differing_inputs", result.differing_count as u64)
                    .with("differing", Detail::texts(result.differing.clone()))
                    .bool("budget_exhausted", result.exhausted)
                    .bool("inspection_failed", result.failed)
                    .build(),
            ),
        ));
    }
    if let Some(record) = state.reviews.get_mut(&document) {
        record.git.base_commit = Some(head.clone());
    }
    state
        .validate()
        .map_err(|err| AppError::io("state_corrupt", err.to_string()))?;
    services
        .state
        .save(&state, Some(&expected))
        .map_err(state_error)?;
    Ok(Outcome::new(
        CoverReport {
            document: document.as_str().to_string(),
            commit: head,
            verified: result.verified,
            total: result.total,
            already_covered: false,
        },
        vec![],
    ))
}

fn not_reviewed(document: &memoria_domain::DocumentId) -> AppError {
    AppError::validation(
        "document_not_reviewed",
        format!("{document} has no acknowledged review to cover; acknowledge it first"),
    )
}

/// Refuse acknowledgement when the effective guidance changed after the
/// artifact was created. The reviewer obtains a fresh artifact and
/// reconciles; no review state changes and the document does not become
/// stale.
fn guidance_conflict(
    snapshot: &Snapshot,
    document: &memoria_domain::DocumentId,
    reviewed: memoria_domain::Hash64,
) -> Result<(), AppError> {
    let current = snapshot.guidance_of(document);
    if current.digest.0 == reviewed {
        return Ok(());
    }
    Err(AppError::new(
        ExitClass::Conflict,
        Diagnostic::error(
            "guidance_changed",
            format!(
                "project documentation guidance changed after the review artifact was created; run `{again}` again and reconcile", again = super::command("review", document)
            ),
        )
        .at_path(document.as_str())
        .with_details(
            DetailMap::default()
                .text("reviewed_digest", reviewed.to_hex())
                .text("current_digest", current.digest.to_hex())
                .build(),
        ),
    ))
}

/// Refuse a small artifact whose reviewed input digest no longer matches.
///
/// The exact per-input differences are only available when the artifact
/// carried the reviewed bytes. A manifest reports the category and points at
/// the commands that show the current state.
fn inputs_conflict(
    services: &Services<'_>,
    snapshot: &Snapshot,
    document: &memoria_domain::DocumentId,
    artifact: &ReviewArtifact,
) -> Result<(), AppError> {
    let current = snapshot
        .manifests
        .get(document)
        .map(|manifest| {
            services
                .hasher
                .hash(&memoria_domain::canonical::encode_inputs(manifest))
        })
        .unwrap_or(memoria_domain::Hash64(0));
    let reviewed = artifact.requirements().snapshot.inputs_digest;
    if reviewed == current {
        return Ok(());
    }
    Err(AppError::new(
        ExitClass::Conflict,
        Diagnostic::error(
            "snapshot_changed",
            format!(
                "the review inputs changed after the manifest was created; run `{again}` again and reconcile. `{explain}` shows the current differences", explain = super::command("explain", document), again = super::command("review", document)
            ),
        )
        .at_path(document.as_str())
        .with_details(
            DetailMap::default()
                .with("changed", Detail::texts(vec!["inputs".to_string()]))
                .text("artifact_kind", artifact.kind())
                .text("reviewed_inputs_digest", reviewed.to_hex())
                .text("current_inputs_digest", current.to_hex())
                .build(),
        ),
    ))
}

/// Rebuild every bound component and recompute the complete v3 token.
///
/// This is the acknowledgement gate for both representations. It never
/// validates only the suggested inputs, the suggested sections, or the
/// changed files: the complete input manifest and the complete review
/// context are recomputed from the repository.
fn revalidate_token(
    services: &Services<'_>,
    snapshot: &Snapshot,
    document: &memoria_domain::DocumentId,
    artifact: &ReviewArtifact,
) -> Result<(), AppError> {
    let bound = review_context::token_inputs(services.hasher, snapshot, document);
    // The artifact's own covered set enters the recomputation. A target
    // invalidation raised after the review stays pending instead of blocking
    // this acknowledgement; the state transition refuses a covered reason
    // that is no longer active or whose text changed.
    let covered = artifact.covered_invalidations();
    let revision = snapshot.state.document_revision(document);
    // A replayed artifact is a revision conflict, not an anonymous snapshot
    // change. Report the precise cause before the general one.
    if artifact.review_revision() != revision {
        return Err(AppError::new(
            ExitClass::Conflict,
            Diagnostic::error(
                "revision_conflict",
                format!(
                    "the artifact was created for document revision {}, but the current revision is {revision}; obtain a fresh review",
                    artifact.review_revision()
                ),
            )
            .at_path(document.as_str())
            .with_details(
                DetailMap::default()
                    .number("packet_revision", artifact.review_revision())
                    .number("current_revision", revision)
                    .build(),
            ),
        ));
    }
    let expected = compute_token_v3(
        services.hasher,
        document,
        revision,
        bound.inputs_digest,
        bound.baseline_digest,
        bound.context_digest,
        covered,
    );
    if expected == artifact.token() {
        return Ok(());
    }
    // Name the categories that moved, so the reviewer knows what to reread.
    let reviewed = &artifact.requirements().snapshot;
    let mut changed: Vec<String> = Vec::new();
    if reviewed.inputs_digest != bound.inputs_digest {
        changed.push("inputs".into());
    }
    if reviewed.context_digest != bound.context_digest {
        changed.push("context".into());
    }
    if reviewed.guidance_digest != bound.context.guidance.0 {
        changed.push("guidance".into());
    }
    if reviewed.baseline_digest != bound.baseline_digest {
        changed.push("baseline".into());
    }
    if changed.is_empty() {
        changed.push("token".into());
    }
    Err(AppError::new(
        ExitClass::Conflict,
        Diagnostic::error(
            "snapshot_changed",
            format!(
                "the review snapshot changed after the artifact was created ({changed}); run `{again}` again and reconcile",
                changed = changed.join(", "),
                again = super::command("review", document)
            ),
        )
        .at_path(document.as_str())
        .with_details(
            DetailMap::default()
                .with("changed", Detail::texts(changed))
                .text("artifact_kind", artifact.kind())
                .text("reviewed_token", artifact.token())
                .text("current_token", expected)
                .with(
                    "reviewed",
                    DetailMap::default()
                        .text("inputs_digest", reviewed.inputs_digest.to_hex())
                        .text("context_digest", reviewed.context_digest.to_hex())
                        .text("guidance_digest", reviewed.guidance_digest.to_hex())
                        .text("baseline_digest", reviewed.baseline_digest.to_hex())
                        .number("review_revision", artifact.review_revision())
                        .build(),
                )
                .with(
                    "current",
                    DetailMap::default()
                        .text("inputs_digest", bound.inputs_digest.to_hex())
                        .text("context_digest", bound.context_digest.to_hex())
                        .text("guidance_digest", bound.context.guidance.to_hex())
                        .text("baseline_digest", bound.baseline_digest.to_hex())
                        .number("review_revision", revision)
                        .build(),
                )
                .build(),
        ),
    ))
}

/// Explain every difference between the packet snapshot and the project.
fn snapshot_changed(
    snapshot: &Snapshot,
    packet: &FocusedReviewPacket,
    diff: &memoria_domain::ManifestDiff,
) -> AppError {
    let mut changes: Vec<Detail> = Vec::new();
    for change in diff_changes(diff) {
        let mut detail = change.to_detail();
        let text_diff = match change.kind {
            "document" => Some(diff_bytes(
                &packet.content.document.body,
                snapshot.document_bytes(&packet.document),
            )),
            "file" => match diff
                .files
                .iter()
                .find(|c| identity_of(c) == change.identity)
            {
                Some(InputChange::Changed { after, .. }) => packet
                    .content
                    .files
                    .iter()
                    .find(|f| f.path == change.identity)
                    .map(|f| diff_bytes(&f.body, snapshot.file_bytes(&after.path))),
                Some(InputChange::Removed(_)) => packet
                    .content
                    .files
                    .iter()
                    .find(|f| f.path == change.identity)
                    .map(|f| diff_bytes(&f.body, b"")),
                _ => None,
            },
            "import" => {
                // The packet carries the exact export bytes it was built from.
                let old = packet
                    .content
                    .imports
                    .iter()
                    .find(|i| format!("{}#{}", i.document, i.export_id) == change.identity)
                    .map(|i| i.body.as_slice());
                let current = diff
                    .imports
                    .iter()
                    .find_map(|c| match c {
                        InputChange::Changed { after, .. }
                            if format!("{}#{}", after.document, after.export_id)
                                == change.identity =>
                        {
                            snapshot.export_body(&after.document, &after.export_id)
                        }
                        _ => None,
                    })
                    .unwrap_or(&[]);
                old.map(|old| diff_bytes(old, current))
            }
            _ => None,
        };
        if let (Some(text), Detail::Map(map)) = (text_diff, &mut detail) {
            let value = match text {
                DiffText::Unified(text) => Detail::Text(text),
                DiffText::Identical => Detail::Text(String::new()),
                DiffText::Binary => Detail::Text("(binary content differs)".into()),
                DiffText::TooLarge => Detail::Text("(diff omitted: too many lines)".into()),
            };
            map.insert("diff".into(), value);
        }
        changes.push(detail);
    }
    let summary: Vec<String> = diff_changes(diff)
        .iter()
        .map(|c| match c.kind {
            "document" => format!("{} document text", c.change),
            _ => format!("{} {} {}", c.change, c.kind, c.identity),
        })
        .collect();
    AppError::new(
        ExitClass::Conflict,
        Diagnostic::error(
            "snapshot_changed",
            format!(
                "the review inputs changed after the packet was created: {}; obtain a fresh packet",
                summary.join("; ")
            ),
        )
        .at_path(packet.document.as_str())
        .with_details(
            DetailMap::default()
                .with("changes", Detail::List(changes))
                .build(),
        ),
    )
}

fn identity_of(change: &InputChange<memoria_domain::FileInput>) -> String {
    match change {
        InputChange::Added(f) | InputChange::Removed(f) => f.path.as_str().to_string(),
        InputChange::Changed { after, .. } => after.path.as_str().to_string(),
    }
}
