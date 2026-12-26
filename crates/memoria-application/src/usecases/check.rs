//! `memoria check`: read-only CI validation.
//!
//! With a base commit, only the documents that the change since then touched
//! can fail it. The older ones are listed, so nobody forgets them.

use crate::error::{AppError, Detail, DetailMap, Diagnostic, ExitClass, Outcome};
use crate::ports::Services;
use crate::snapshot;

use memoria_domain::DocumentStatus;

use super::since::Change;
use super::{cause_detail, status_label};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckReport {
    pub documents: u64,
    pub readmes: u64,
    /// The documents that fail this check.
    pub pending: Vec<Detail>,
    pub outdated_imports: Vec<String>,
    /// The commit that `--base` led to, with what the caller named.
    pub base: Option<(String, String)>,
    /// Pending documents that the change since the base did not touch. They
    /// do not fail the check. Empty without a base.
    pub older_pending: Vec<Detail>,
    /// Outdated imports that the change did not cause.
    pub older_outdated_imports: Vec<String>,
    pub structural_errors: u64,
    /// Advisory only. Changed guidance never fails `check`.
    pub guidance: super::status::GuidanceCounts,
    /// The next executable step, as the review plan names it. `None` when a
    /// structural error stops every step.
    pub next_action: Option<(String, String)>,
    /// `false` when `memoria.lock` differs from HEAD, so a push without it
    /// fails in CI. `None` when the comparison is not possible.
    pub lock_committed: Option<bool>,
}

impl CheckReport {
    pub fn to_detail(&self) -> Detail {
        DetailMap::default()
            .number("documents", self.documents)
            .number("readmes", self.readmes)
            .with("pending", Detail::List(self.pending.clone()))
            .with(
                "outdated_imports",
                Detail::texts(self.outdated_imports.clone()),
            )
            .with(
                "base",
                self.base
                    .as_ref()
                    .map_or(Detail::Null, |(reference, commit)| {
                        DetailMap::default()
                            .text("reference", reference.clone())
                            .text("commit", commit.clone())
                            .build()
                    }),
            )
            .with("older_pending", Detail::List(self.older_pending.clone()))
            .with(
                "older_outdated_imports",
                Detail::texts(self.older_outdated_imports.clone()),
            )
            .number("structural_errors", self.structural_errors)
            .with("guidance", self.guidance.to_detail())
            .with(
                "next_action",
                super::plan::next_action_detail(self.next_action.as_ref()),
            )
            .with(
                "lock_committed",
                self.lock_committed.map_or(Detail::Null, Detail::Bool),
            )
            .bool(
                "ok",
                self.pending.is_empty()
                    && self.outdated_imports.is_empty()
                    && self.structural_errors == 0,
            )
            .build()
    }
}

/// Whether the lock this check read is the one HEAD holds. Reporting only: a
/// failed comparison never changes the result.
fn lock_committed(services: &Services<'_>, snapshot: &snapshot::Snapshot) -> Option<bool> {
    let current = &snapshot.collected.state.as_ref()?.bytes;
    let head = snapshot.git.base_commit.as_deref()?;
    let committed = services.git.read_blob(head, snapshot::STATE_PATH).ok()?;
    Some(committed.as_ref() == Some(current))
}

fn pending_detail(status: &DocumentStatus) -> Detail {
    DetailMap::default()
        .text("document", status.document.as_str())
        .text("status", status_label(status))
        .with(
            "causes",
            Detail::list(status.causes.iter().map(cause_detail)),
        )
        .with(
            "waiting_on",
            Detail::texts(status.waiting_on.iter().map(|d| d.as_str().to_string())),
        )
        .build()
}

/// The documents to review before `failing` can pass, in dependency order:
/// `failing` and every document that one of them waits for.
fn required(snapshot: &snapshot::Snapshot, failing: &[&DocumentStatus]) -> Vec<DocumentStatus> {
    let mut wanted = std::collections::BTreeSet::new();
    let mut open: Vec<_> = failing.iter().map(|status| &status.document).collect();
    while let Some(document) = open.pop() {
        if wanted.insert(document)
            && let Some(status) = snapshot.status_of(document)
        {
            open.extend(&status.waiting_on);
        }
    }
    let kept = |status: &&DocumentStatus| wanted.contains(&status.document);
    snapshot.statuses.iter().filter(kept).cloned().collect()
}

/// `base` is a commit or a branch. The change then runs from the last commit
/// that HEAD shares with it to the files in the worktree.
pub fn run(services: &Services<'_>, base: Option<&str>) -> Result<Outcome<CheckReport>, AppError> {
    let snapshot = snapshot::build(services)?;
    let change = base
        .map(|reference| Change::since(services, &snapshot, reference))
        .transpose()?;
    let mut diagnostics: Vec<Diagnostic> = snapshot.diagnostics.clone();
    let (failing, older): (Vec<&DocumentStatus>, Vec<&DocumentStatus>) = snapshot
        .statuses
        .iter()
        .filter(|status| status.pending())
        .partition(|status| change.as_ref().is_none_or(|change| change.touches(status)));
    for status in &failing {
        let reasons: Vec<&str> = status.causes.iter().map(|c| c.code()).collect();
        diagnostics.push(
            Diagnostic::error(
                "review_pending",
                format!("document needs review ({})", reasons.join(", ")),
            )
            .at_path(status.document.as_str())
            // The human view shows them from `data.pending`. JSON keeps
            // them here too, because scripts read this place.
            .with_details(
                DetailMap::default()
                    .with(
                        "causes",
                        Detail::list(status.causes.iter().map(cause_detail)),
                    )
                    .build(),
            ),
        );
    }
    let (outdated, older_outdated): (Vec<_>, Vec<_>) =
        snapshot.outdated_imports.iter().partition(|import| {
            change
                .as_ref()
                .is_none_or(|change| change.touches_import(import))
        });
    let import_label =
        |o: &&snapshot::OutdatedImport| format!("{}: {}#{}", o.document, o.provider, o.export_id);
    for warning in diagnostics
        .iter_mut()
        .filter(|d| d.code == "imports_outdated")
        .filter(|d| {
            outdated.iter().any(|o| {
                d.path.as_deref() == Some(o.document.as_str())
                    && d.line == Some(o.location.line)
                    && d.column == Some(o.location.column)
            })
        })
    {
        warning.severity = crate::error::Severity::Error;
    }
    let structural_errors = snapshot.structural_errors().len() as u64;
    // Changed guidance is advisory context. It is reported as a hint and
    // never turns a byte-current document into a failure.
    let guidance = super::status::guidance_counts(&snapshot);
    if guidance.changed_documents > 0 {
        diagnostics.push(
            Diagnostic::hint(
                "guidance_changed",
                format!(
                    "{} reviewed document(s) show guidance that changed since their review; byte-based freshness is separate. Run `memoria guidance <DOCUMENT>`, then `memoria invalidate` the scope the change affects.",
                    guidance.changed_documents
                ),
            )
            .with_details(
                DetailMap::default()
                    .number("changed_documents", guidance.changed_documents)
                    .build(),
            ),
        );
    }
    diagnostics.extend(super::untracked::warning(
        services,
        &snapshot,
        snapshot.manifests.keys(),
    ));
    let report = CheckReport {
        documents: snapshot.collected.documents.len() as u64,
        readmes: super::status::DocumentCounts::of(&snapshot).readmes,
        pending: failing.iter().copied().map(pending_detail).collect(),
        outdated_imports: outdated.iter().map(import_label).collect(),
        base: change
            .as_ref()
            .map(|change| (change.reference.clone(), change.commit.clone())),
        older_pending: older.iter().copied().map(pending_detail).collect(),
        older_outdated_imports: older_outdated.iter().map(import_label).collect(),
        structural_errors,
        guidance,
        // No review or render runs in a project with a structural error.
        next_action: (structural_errors == 0)
            .then(|| super::plan::next_action(&snapshot, &required(&snapshot, &failing)))
            .flatten(),
        lock_committed: lock_committed(services, &snapshot),
    };
    if diagnostics.iter().any(|d| d.is_error()) {
        return Err(
            AppError::many(ExitClass::Validation, diagnostics).with_data(report.to_detail())
        );
    }
    Ok(Outcome::new(report, diagnostics))
}
