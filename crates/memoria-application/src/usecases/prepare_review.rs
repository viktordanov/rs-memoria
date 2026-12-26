//! `memoria review <DOCUMENT>`: the review requirements, and on request the
//! complete offline export of the same snapshot.
//!
//! The default artifact states what must be read. `--full` adds the bytes.
//! Both carry the same token, because both describe one stable snapshot.

use memoria_domain::{DocumentId, InputChange};

use super::evidence::diff_entry;
use crate::error::{AppError, Detail, DetailMap, Diagnostic, ExitClass, Outcome};
use crate::packet::{
    ChangeEntry, ContentEncoding, DEFAULT_RAW_INPUT_LIMIT, DiffEntry, ExportEntry, FileContent,
    FocusedReviewPacket, ImportContent, MAX_DECODED_BYTES, MAX_RAW_INPUT_LIMIT, PacketBinding,
    PacketContent, PacketContext, manifest_detail,
};
use crate::ports::Services;
use crate::review::ReviewManifest;
use crate::review_context;
use crate::snapshot::{self, Snapshot};

use super::{diff_changes, parse_document};

/// One prepared review. The small representation is always built; the full
/// export is added only when the caller asked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prepared {
    /// The default small manifest: requirements, never bodies.
    Manifest(Box<ReviewManifest>),
    /// The explicit full offline export.
    Full(Box<FocusedReviewPacket>),
}

impl Prepared {
    pub fn document(&self) -> &DocumentId {
        match self {
            Prepared::Manifest(manifest) => &manifest.document,
            Prepared::Full(packet) => &packet.document,
        }
    }

    pub fn token(&self) -> &str {
        match self {
            Prepared::Manifest(manifest) => &manifest.token,
            Prepared::Full(packet) => &packet.token,
        }
    }

    /// The review requirements both representations state.
    pub fn requirements(&self) -> &ReviewManifest {
        match self {
            Prepared::Manifest(manifest) => manifest,
            Prepared::Full(packet) => &packet.requirements,
        }
    }
}

/// Validate `--max-bytes`.
pub fn resolve_limit(max_bytes: Option<u64>) -> Result<u64, AppError> {
    match max_bytes {
        None => Ok(DEFAULT_RAW_INPUT_LIMIT),
        Some(0) => Err(AppError::usage(
            "max_bytes_invalid",
            "--max-bytes must be greater than zero",
        )),
        Some(value) if value > MAX_RAW_INPUT_LIMIT => Err(AppError::usage(
            "max_bytes_invalid",
            format!("--max-bytes cannot exceed the hard cap of {MAX_RAW_INPUT_LIMIT} bytes"),
        )),
        Some(value) => Ok(value),
    }
}

/// Reasons a document cannot receive a packet right now.
pub fn readiness_error(snapshot: &Snapshot, document: &DocumentId) -> Result<(), AppError> {
    let Some(status) = snapshot.status_of(document) else {
        return Err(super::document_not_found(snapshot, document));
    };
    if status.waiting() {
        let waiting: Vec<String> = status
            .waiting_on
            .iter()
            .map(|d| d.as_str().to_string())
            .collect();
        return Err(AppError::new(
            ExitClass::Validation,
            Diagnostic::error(
                "dependencies_pending",
                format!(
                    "{document} waits for: {}. Next: `{}`",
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
        ));
    }
    if !status.pending() {
        return Err(AppError::validation(
            "review_not_pending",
            format!("{document} is current and needs no review"),
        ));
    }
    let outdated = snapshot.outdated_imports_of(document);
    if !outdated.is_empty() {
        let list: Vec<String> = outdated
            .iter()
            .map(|o| format!("{}#{}", o.provider, o.export_id))
            .collect();
        return Err(AppError::new(
            ExitClass::Validation,
            Diagnostic::error(
                "imports_outdated",
                format!(
                    "{document} has outdated imports; run `{}` first",
                    super::command("render", document)
                ),
            )
            .at_path(document.as_str())
            .with_details(
                DetailMap::default()
                    .with("imports", Detail::texts(list))
                    .build(),
            ),
        ));
    }
    Ok(())
}

pub fn run(
    services: &Services<'_>,
    raw_document: &str,
    max_bytes: Option<u64>,
    full: bool,
) -> Result<Outcome<Prepared>, AppError> {
    run_with_display(services, raw_document, max_bytes, full, false).map(|(outcome, _)| outcome)
}

/// What the human review view shows beside the artifact.
///
/// It comes from the same snapshot that produced the artifact, so the hunks
/// a reviewer reads match the token. It never enters the artifact, whose
/// schema is closed.
#[derive(Debug, Clone, Default)]
pub struct ReviewDisplay {
    /// Change evidence. An evidence limit leaves it empty instead of failing
    /// the review.
    pub evidence: Vec<Detail>,
    /// The warning for inputs that Git does not track.
    pub untracked: Option<Diagnostic>,
}

/// [`run`], plus the context for the human review view when `display` is
/// set.
pub fn run_with_display(
    services: &Services<'_>,
    raw_document: &str,
    max_bytes: Option<u64>,
    full: bool,
    display: bool,
) -> Result<(Outcome<Prepared>, ReviewDisplay), AppError> {
    let document = parse_document(raw_document)?;
    let limit = resolve_limit(max_bytes)?;
    let snapshot = snapshot::build(services)?;
    snapshot.require_valid()?;
    readiness_error(&snapshot, &document)?;
    // The raw-input budget applies to both representations: a manifest does
    // not remove input-collection limits or imply constant-memory building.
    let manifest = snapshot.manifests.get(&document).cloned().ok_or_else(|| {
        AppError::validation("document_not_found", format!("{document} has no manifest"))
    })?;
    let raw_input_bytes = manifest.raw_input_bytes();
    if raw_input_bytes > limit {
        return Err(refusal(
            services,
            &snapshot,
            &document,
            limit,
            format!(
                "raw review inputs are {raw_input_bytes} bytes, above the limit of {limit} bytes; pass --max-bytes up to {MAX_RAW_INPUT_LIMIT} or reduce the owner's inputs"
            ),
        )?);
    }
    let requirements = super::requirements::build(services, &snapshot, &document)?;
    let prepared = if full {
        Prepared::Full(Box::new(build_packet(
            services,
            &snapshot,
            &document,
            limit,
            requirements,
        )?))
    } else {
        Prepared::Manifest(Box::new(requirements))
    };
    let display = if display {
        ReviewDisplay {
            evidence: super::explain::change_evidence(services, &snapshot, &document)
                .map(|found| found.evidence)
                .unwrap_or_default(),
            untracked: super::untracked::warning(services, &snapshot, [&document]),
        }
    } else {
        ReviewDisplay::default()
    };
    Ok((
        Outcome::new(prepared, snapshot.non_error_diagnostics()),
        display,
    ))
}

/// A bounded size refusal: counts, no token, and no partial manifest.
fn refusal(
    services: &Services<'_>,
    snapshot: &Snapshot,
    document: &DocumentId,
    limit: u64,
    message: String,
) -> Result<AppError, AppError> {
    let manifest = snapshot.manifests.get(document).cloned().ok_or_else(|| {
        AppError::validation("document_not_found", format!("{document} has no manifest"))
    })?;
    Ok(refuse_with(services, document, &manifest, limit, message))
}

/// Every refusal is bounded before it exists: the full manifest is attached
/// only when the complete refusal envelope (data plus the diagnostic) fits
/// every hard limit; otherwise the refusal carries bounded counts and the
/// diagnostic alone. A refusal never carries a token.
fn refuse_with(
    services: &Services<'_>,
    document: &DocumentId,
    manifest: &memoria_domain::InputManifest,
    limit: u64,
    message: String,
) -> AppError {
    let raw_input_bytes = manifest.raw_input_bytes();
    {
        let counts = DetailMap::default()
            .number("raw_input_bytes", raw_input_bytes)
            .number("limit", limit)
            .number("files", manifest.files().len() as u64)
            .number("imports", manifest.imports().len() as u64)
            .number("record_count", manifest.record_count());
        let diagnostic = Diagnostic::error("packet_too_large", message)
            .at_path(document.as_str())
            .with_details(counts.clone().build());
        let size = DetailMap::default()
            .number("raw_input_bytes", raw_input_bytes)
            .number("record_count", manifest.record_count())
            .number("limit", limit)
            .build();
        let full = DetailMap::default()
            .text("kind", "packet_refused")
            .text("document", document.as_str())
            .with("manifest", manifest_detail(manifest))
            .with("size", size.clone())
            .build();
        let envelope = services.packets.envelope_size(
            "review",
            false,
            &full,
            std::slice::from_ref(&diagnostic),
        );
        let data = if envelope.within_hard_limits() {
            full
        } else {
            DetailMap::default()
                .text("kind", "packet_refused")
                .text("document", document.as_str())
                .bool("manifest_omitted", true)
                .with(
                    "manifest_summary",
                    counts
                        .text("policy_hash", manifest.policy_hash.to_hex())
                        .number("document_bytes", manifest.document_bytes)
                        .text("document_hash", manifest.document_hash.to_hex())
                        .number("envelope_records", envelope.records)
                        .number("envelope_bytes", envelope.serialized_bytes)
                        .build(),
                )
                .with("size", size)
                .build()
        };
        AppError::new(ExitClass::Validation, diagnostic).with_data(data)
    }
}

/// Assemble the full offline export for a ready document.
pub fn build_packet(
    services: &Services<'_>,
    snapshot: &Snapshot,
    document: &DocumentId,
    limit: u64,
    requirements: ReviewManifest,
) -> Result<FocusedReviewPacket, AppError> {
    let hasher = services.hasher;
    let manifest = snapshot.manifests.get(document).cloned().ok_or_else(|| {
        AppError::validation("document_not_found", format!("{document} has no manifest"))
    })?;
    let graph = snapshot.graph.as_ref().expect("valid snapshot has a graph");
    let raw_input_bytes = manifest.raw_input_bytes();
    let refuse = |message: String| -> AppError {
        refuse_with(services, document, &manifest, limit, message)
    };

    let readme_bytes = snapshot.document_bytes(document);
    let file_content = |path: &str, bytes: &[u8]| FileContent {
        path: path.to_string(),
        bytes: bytes.len() as u64,
        hash: hasher.hash(bytes),
        encoding: ContentEncoding::for_bytes(bytes),
        body: bytes.to_vec(),
    };
    let readme = file_content(document.as_str(), readme_bytes);
    let files: Vec<FileContent> = manifest
        .files()
        .iter()
        .map(|f| file_content(f.path.as_str(), snapshot.file_bytes(&f.path)))
        .collect();
    let imports: Vec<ImportContent> = manifest
        .imports()
        .iter()
        .map(|i| {
            let body = snapshot
                .export_body(&i.document, &i.export_id)
                .unwrap_or(&[]);
            ImportContent {
                document: i.document.as_str().to_string(),
                export_id: i.export_id.as_str().to_string(),
                bytes: body.len() as u64,
                hash: hasher.hash(body),
                encoding: ContentEncoding::for_bytes(body),
                body: body.to_vec(),
            }
        })
        .collect();

    let previous = snapshot.state.reviews.get(document).cloned();
    // Effective guidance comes before the owned evidence. Its complete text
    // belongs to the packet byte budget: an oversized entry produces an
    // explicit limit error and never disappears through silent truncation.
    let guidance = snapshot.guidance_of(document);
    let exports: Vec<ExportEntry> = snapshot.documents[document]
        .exports
        .iter()
        .map(|export| {
            let body = snapshot.export_body(document, &export.id).unwrap_or(&[]);
            ExportEntry {
                id: export.id.as_str().to_string(),
                bytes: body.len() as u64,
                hash: hasher.hash(body),
                consumers: graph
                    .consumers_of_export(document, &export.id)
                    .iter()
                    .map(|d| d.as_str().to_string())
                    .collect(),
            }
        })
        .collect();
    let consumers: Vec<String> = graph
        .consumers_of(document)
        .iter()
        .map(|d| d.as_str().to_string())
        .collect();

    let mut history = super::history::History::new(services);
    let mut changes = Vec::new();
    let mut diffs = Vec::new();
    let mut decoded_budget: u64 = readme.bytes
        + files.iter().map(|f| f.bytes).sum::<u64>()
        + imports.iter().map(|i| i.bytes).sum::<u64>()
        + crate::guidance::text_bytes(&guidance.entries);
    if let Some(record) = &previous {
        let diff = record.manifest.diff(&manifest);
        for change in diff_changes(&diff) {
            changes.push(ChangeEntry {
                kind: change.kind.to_string(),
                change: change.change.to_string(),
                identity: change.identity.clone(),
                before_bytes: change.before.map(|b| b.0),
                before_hash: change.before.map(|b| b.1),
                after_bytes: change.after.map(|a| a.0),
                after_hash: change.after.map(|a| a.1),
            });
        }
        if let Some(((prev_len, prev_hash), _)) = diff.document {
            diffs.push(diff_entry(
                record,
                "document",
                document.as_str(),
                Some((prev_len, prev_hash)),
                Some(readme_bytes),
                &mut decoded_budget,
                &mut history,
            ));
        }
        for change in &diff.files {
            match change {
                InputChange::Added(f) => diffs.push(DiffEntry {
                    identity: f.path.as_str().into(),
                    status: "added".into(),
                    reason: None,
                    old_encoding: None,
                    old_body: None,
                    text: None,
                }),
                InputChange::Removed(f) => diffs.push(diff_entry(
                    record,
                    f.path.as_str(),
                    f.path.as_str(),
                    Some((f.bytes, f.hash)),
                    None,
                    &mut decoded_budget,
                    &mut history,
                )),
                InputChange::Changed { before, after } => diffs.push(diff_entry(
                    record,
                    after.path.as_str(),
                    after.path.as_str(),
                    Some((before.bytes, before.hash)),
                    Some(snapshot.file_bytes(&after.path)),
                    &mut decoded_budget,
                    &mut history,
                )),
            }
        }
        for change in &diff.imports {
            if let InputChange::Changed { after, .. } | InputChange::Removed(after) = change {
                let base = history.lookup(
                    record.git.base_commit.as_deref(),
                    after.document.as_str(),
                    Some(after.export_id.as_str()),
                    match change {
                        InputChange::Changed { before, .. } => (before.bytes, before.hash),
                        InputChange::Removed(before) => (before.bytes, before.hash),
                        InputChange::Added(_) => unreachable!(),
                    },
                );
                let text = base.bytes.as_ref().and_then(|old| {
                    match crate::diff::diff_bytes(
                        old,
                        snapshot
                            .export_body(&after.document, &after.export_id)
                            .unwrap_or(&[]),
                    ) {
                        crate::diff::DiffText::Unified(text) => Some(text),
                        crate::diff::DiffText::Identical => Some(String::new()),
                        _ => None,
                    }
                });
                decoded_budget += base.bytes.as_ref().map_or(0, |b| b.len() as u64);
                diffs.push(DiffEntry {
                    identity: format!("{}#{}", after.document, after.export_id),
                    status: if text.is_some() {
                        "available"
                    } else {
                        "unavailable"
                    }
                    .into(),
                    reason: base.reason,
                    old_encoding: base.bytes.as_ref().map(|_| ContentEncoding::Utf8),
                    old_body: base.bytes,
                    text,
                });
            }
        }
    }

    let covered: Vec<(u64, String)> = snapshot
        .state
        .active_invalidations_for(document)
        .iter()
        .map(|inv| (inv.id, inv.reason.as_str().to_string()))
        .collect();
    let review_revision = snapshot.state.document_revision(document);
    // The same stable snapshot produces the same token in both
    // representations: the full export reuses the manifest's token and its
    // canonical binding rather than recomputing a second one.
    let token = requirements.token.clone();
    let binding = PacketBinding {
        context: review_context::build(hasher, snapshot, document),
        baseline: previous.clone(),
    };

    // Records are array elements across the whole envelope. The data subtree
    // is counted here; the codec adds the diagnostics array and publishes the
    // complete count in `size.record_count`.
    let provisional = FocusedReviewPacket {
        document: document.clone(),
        review_revision,
        manifest: manifest.clone(),
        covered_invalidations: covered.clone(),
        token: token.clone(),
        packet_digest: String::new(),
        content: PacketContent {
            document: readme.clone(),
            files: files.clone(),
            imports: imports.clone(),
        },
        context: PacketContext {
            previous_review: previous.clone(),
            git: snapshot.git.clone(),
            guidance: guidance.clone(),
            exports: exports.clone(),
            consumers: consumers.clone(),
            changes: changes.clone(),
            diffs: diffs.clone(),
        },
        raw_input_bytes,
        record_count: 0,
        requirements: requirements.clone(),
        binding: binding.clone(),
    };
    let record_count = provisional.to_detail().list_elements();
    let cap = crate::packet::max_records();
    if record_count > cap {
        return Err(refuse(format!(
            "the packet would contain {record_count} records, above the hard cap of {cap}"
        )));
    }
    // Generated diff text is decoded content too; count it exactly as the
    // decoder does before emitting a token.
    decoded_budget += diffs
        .iter()
        .map(|d| d.text.as_ref().map(|t| t.len() as u64).unwrap_or(0))
        .sum::<u64>();
    if decoded_budget > MAX_DECODED_BYTES {
        return Err(refuse(format!(
            "decoded packet content would be {decoded_budget} bytes, above the hard cap of {MAX_DECODED_BYTES}"
        )));
    }

    Ok(FocusedReviewPacket {
        document: document.clone(),
        review_revision,
        manifest,
        covered_invalidations: covered,
        token,
        packet_digest: String::new(),
        content: PacketContent {
            document: readme,
            files,
            imports,
        },
        context: PacketContext {
            previous_review: previous,
            git: snapshot.git.clone(),
            guidance,
            exports,
            consumers,
            changes,
            diffs,
        },
        raw_input_bytes,
        record_count,
        requirements,
        binding,
    })
}
