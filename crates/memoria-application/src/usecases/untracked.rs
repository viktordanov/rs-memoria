//! Review inputs that Git does not track.
//!
//! An untracked file that no rule ignores is an input, so that a review never
//! misses a file somebody forgot to add. A clean checkout does not have that
//! file. The same review is then pending in CI although it is current here,
//! and nothing else in the output explains why. This warning names the files
//! and the ways out. It changes no input, no token, and no exit status.

use std::collections::BTreeSet;

use memoria_domain::{DocumentId, ProjectPath};

use crate::error::{Detail, DetailMap, Diagnostic};
use crate::ports::Services;
use crate::snapshot::Snapshot;

/// Most paths one warning lists. `details.count` is always complete.
const MAX_LISTED: usize = 10;

/// The warning for the untracked inputs of `documents`, or `None` when Git
/// tracks all of them.
///
/// The answer is advice about files that were already read, so a failed Git
/// listing yields no warning instead of failing the command. `ack` asks after
/// it has stored the review.
pub fn warning<'a>(
    services: &Services<'_>,
    snapshot: &Snapshot,
    documents: impl IntoIterator<Item = &'a DocumentId>,
) -> Option<Diagnostic> {
    let untracked: BTreeSet<Vec<u8>> = services
        .git
        .untracked_paths()
        .unwrap_or_default()
        .into_iter()
        .collect();
    if untracked.is_empty() {
        return None;
    }
    let mut inputs: BTreeSet<&ProjectPath> = BTreeSet::new();
    for document in documents {
        let Some(manifest) = snapshot.manifests.get(document) else {
            continue;
        };
        inputs.insert(manifest.document.path());
        inputs.extend(manifest.files().iter().map(|file| &file.path));
        inputs.extend(
            manifest
                .imports()
                .iter()
                .map(|import| import.document.path()),
        );
    }
    let found: Vec<&str> = inputs
        .into_iter()
        .map(ProjectPath::as_str)
        .filter(|path| untracked.contains(path.as_bytes()))
        .collect();
    let message = match found.len() {
        0 => return None,
        1 => "1 input is untracked in Git; a clean checkout will not see it. Add it with `git add`, or exclude it with a rule in `.gitignore` or `memoria.toml`. For a file that only you have, use `.git/info/exclude`.".to_string(),
        count => format!(
            "{count} inputs are untracked in Git; a clean checkout will not see them. Add them with `git add`, or exclude them with a rule in `.gitignore` or `memoria.toml`. For files that only you have, use `.git/info/exclude`."
        ),
    };
    Some(
        Diagnostic::warning("inputs_untracked", message).with_details(
            DetailMap::default()
                .number("count", found.len() as u64)
                .with(
                    "paths",
                    Detail::texts(found.iter().take(MAX_LISTED).map(|path| path.to_string())),
                )
                .build(),
        ),
    )
}
