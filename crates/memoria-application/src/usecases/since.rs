//! Which pending documents belong to the change since a commit.
//!
//! A pending document is older when the change touched none of what its review
//! binds: its text, its sources, the export texts that it imports, its review
//! record, and the requests for a review. Every doubt counts as touched, so
//! an older document can fail a check but a touched one never passes it.

use std::collections::BTreeSet;

use memoria_domain::{
    DocumentId, DocumentStatus, ExportId, InputChange, PendingCause, ProjectPath, ReviewState,
};

use crate::error::AppError;
use crate::ports::Services;
use crate::snapshot::{self, OutdatedImport, ROOT_CONFIG_PATH, SIDECAR_FILE_NAME, Snapshot};

/// The change between the point where this branch started and the files now.
pub struct Change<'a> {
    services: &'a Services<'a>,
    snapshot: &'a Snapshot,
    /// What the caller named, such as `origin/main`.
    pub reference: String,
    /// The last commit that HEAD shares with it.
    pub commit: String,
    paths: BTreeSet<ProjectPath>,
    /// `None` when that commit has no readable `memoria.lock`.
    state: Option<ReviewState>,
}

impl<'a> Change<'a> {
    pub fn since(
        services: &'a Services<'a>,
        snapshot: &'a Snapshot,
        reference: &str,
    ) -> Result<Change<'a>, AppError> {
        let git = |e: crate::ports::AdapterError| AppError::io("git_unavailable", e.to_string());
        let Some(tip) = services.git.resolve_commit(reference).map_err(git)? else {
            return Err(AppError::usage(
                "base_not_found",
                format!(
                    "Git does not know the commit {reference:?}. Name a branch or a commit that this clone has, such as origin/main, or fetch it first."
                ),
            ));
        };
        let Some(commit) = services.git.merge_base(&tip).map_err(git)? else {
            return Err(AppError::usage(
                "base_unrelated",
                format!(
                    "HEAD and {reference:?} share no commit in this clone. A shallow clone leaves the older commits out: fetch the full history, for example with `fetch-depth: 0` in GitHub Actions."
                ),
            ));
        };
        let mut raw = services.git.paths_changed_since(&commit).map_err(git)?;
        raw.extend(services.git.untracked_paths().map_err(git)?);
        let paths = raw
            .into_iter()
            .filter_map(|bytes| ProjectPath::parse(&String::from_utf8(bytes).ok()?).ok())
            .collect();
        let state = services
            .git
            .read_blob(&commit, snapshot::STATE_PATH)
            .map_err(git)?
            .and_then(|bytes| services.state.decode(&bytes).ok());
        Ok(Change {
            services,
            snapshot,
            reference: reference.to_string(),
            commit,
            paths,
            state,
        })
    }

    /// Whether the change made `status` pending, or touched what its review
    /// binds.
    pub fn touches(&self, status: &DocumentStatus) -> bool {
        let document = &status.document;
        let now = &self.snapshot.state;
        let Some(before) = &self.state else {
            return true;
        };
        let record = now.reviews.get(document);
        if self.paths.contains(document.path())
            || record != before.reviews.get(document)
            || now.active_invalidations_for(document) != before.active_invalidations_for(document)
        {
            return true;
        }
        let manifests = || {
            self.snapshot
                .manifests
                .get(document)
                .into_iter()
                .chain(record.map(|record| &record.manifest))
        };
        manifests()
            .flat_map(|manifest| manifest.files())
            .any(|file| self.paths.contains(&file.path))
            || manifests()
                .flat_map(|manifest| manifest.imports())
                .any(|import| self.export_changed(&import.document, &import.export_id))
            || self.scope_changed(status)
    }

    /// Whether the change made an imported text outdated.
    pub fn touches_import(&self, import: &OutdatedImport) -> bool {
        self.paths.contains(import.document.path())
            || self.export_changed(&import.provider, &import.export_id)
    }

    /// Whether the change edited the text of one export. An edit elsewhere in
    /// the provider reaches no consumer.
    fn export_changed(&self, provider: &DocumentId, id: &ExportId) -> bool {
        if !self.paths.contains(provider.path()) {
            return false;
        }
        let Ok(Some(bytes)) = self.services.git.read_blob(&self.commit, provider.as_str()) else {
            return true;
        };
        let parsed = self.services.markdown.parse(provider, &bytes);
        let before = parsed
            .exports
            .iter()
            .find(|export| &export.id == id)
            .and_then(|export| bytes.get(export.body.start..export.body.end));
        before.is_none() || before != self.snapshot.export_body(provider, id)
    }

    /// Whether the change could have moved an unchanged file into the scope
    /// of the document or out of it, or could have made the document itself
    /// one that needs a review: with a selection rule that applies to the
    /// file, or with a document between the two.
    fn scope_changed(&self, status: &DocumentStatus) -> bool {
        let own = status.document.directory();
        let mut moved = BTreeSet::new();
        for cause in &status.causes {
            match cause {
                PendingCause::NeverReviewed => {
                    moved.insert(status.document.path());
                }
                PendingCause::InputChanged(diff) => {
                    moved.extend(diff.files.iter().filter_map(|change| match change {
                        InputChange::Added(file) | InputChange::Removed(file) => Some(&file.path),
                        InputChange::Changed { .. } => None,
                    }));
                }
                PendingCause::DocumentChanged { .. }
                | PendingCause::ExplicitInvalidation { .. } => {}
            }
        }
        self.paths.iter().any(|path| {
            let directory = path.directory();
            if !moved.iter().any(|moved| moved.is_within(&directory)) {
                return false;
            }
            match path.file_name() {
                ".gitignore" | SIDECAR_FILE_NAME | ROOT_CONFIG_PATH => self.rules_changed(path),
                _ => path.is_markdown() && path.is_within(&own),
            }
        })
    }

    /// Whether a rule file selects other files than before. Writing
    /// instructions in the same file select nothing.
    fn rules_changed(&self, path: &ProjectPath) -> bool {
        let git = self.services.git;
        let Ok(before) = git.read_blob(&self.commit, path.as_str()) else {
            return true;
        };
        let now = self.services.files.read(path.as_str()).ok();
        let before = self.selection_rules(path, before.as_deref().unwrap_or_default());
        before.is_none() || before != self.selection_rules(path, now.as_deref().unwrap_or_default())
    }

    /// Every rule in the file that selects or reserves files. `None` when the
    /// file is not valid.
    fn selection_rules(&self, path: &ProjectPath, bytes: &[u8]) -> Option<Vec<Vec<Vec<u8>>>> {
        let config = self.services.config;
        let lists = match path.file_name() {
            ".gitignore" => return Some(vec![crate::gitignore::effective_patterns(bytes)]),
            SIDECAR_FILE_NAME => {
                let rules = config.parse_sidecar(bytes).ok()?;
                vec![rules.ignore, rules.include, rules.guidance_files]
            }
            _ => {
                let rules = config.parse_root(bytes).ok()?;
                vec![
                    rules.ignore,
                    rules.include,
                    rules.guidance_files,
                    rules.section_guidance_files,
                ]
            }
        };
        let raw = |list: Vec<String>| list.into_iter().map(String::into_bytes).collect();
        Some(lists.into_iter().map(raw).collect())
    }
}
