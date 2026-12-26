//! `memoria state merge-driver`: merge the three lock versions of a Git merge.
//!
//! Git runs this while the worktree is incomplete, so it reads no project,
//! no configuration, and no source file. It cannot establish freshness.
//! `check` does that on the merged files.

use memoria_domain::ReviewState;

use crate::error::{AppError, Detail, DetailMap, Diagnostic, ExitClass, Outcome};
use crate::ports::{MergeFiles, StateFailure};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateMergeReport {
    /// Documents whose review changed on one side only.
    pub one_side: Vec<String>,
    /// Documents whose review changed on both sides. One review was kept.
    pub both_sides: Vec<String>,
}

impl StateMergeReport {
    pub fn to_detail(&self) -> Detail {
        DetailMap::default()
            .text("kind", "state_merge")
            .with("one_side", Detail::texts(self.one_side.clone()))
            .with("both_sides", Detail::texts(self.both_sides.clone()))
            .build()
    }
}

/// Every refusal uses exit status 1, because Git reads 1 as an ordinary
/// conflict. The stable code still names the cause.
fn refuse(code: &str, message: String) -> AppError {
    AppError::new(
        ExitClass::Validation,
        Diagnostic::error(
            code,
            format!("{message}. Both versions are unchanged, and Git reports a conflict"),
        ),
    )
}

fn failure(role: &str, failure: &StateFailure) -> AppError {
    refuse(failure.code(), format!("{role}: {}", failure.message()))
}

/// Merge `theirs` into `ours`, and replace `ours` only after a complete merge.
pub fn run_files(
    files: &dyn MergeFiles,
    base: &str,
    ours: &str,
    theirs: &str,
) -> Result<Outcome<StateMergeReport>, AppError> {
    let read = |role: &str, path: &str| files.read(path).map_err(|e| failure(role, &e));
    let side = |role: &str, path: &str| {
        read(role, path)?
            .ok_or_else(|| refuse("state_corrupt", format!("{role}: {path} is an empty file")))
    };
    let ancestor = read("the common ancestor", base)?.unwrap_or_else(ReviewState::empty);
    let left = side("our version", ours)?;
    let right = side("their version", theirs)?;
    let merged = ReviewState::merge(&ancestor, &left, &right)
        .map_err(|e| refuse("state_merge_refused", e.to_string()))?;
    files
        .replace(ours, &merged.state)
        .map_err(|e| failure("the merged state", &e))?;
    let names = |documents: Vec<memoria_domain::DocumentId>| {
        documents.iter().map(|d| d.as_str().to_string()).collect()
    };
    Ok(Outcome::new(
        StateMergeReport {
            one_side: names(merged.one_side),
            both_sides: names(merged.both_sides),
        },
        vec![],
    ))
}
