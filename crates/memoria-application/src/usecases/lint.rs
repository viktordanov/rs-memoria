//! `memoria lint`: structure, configuration, markers, and link hints.

use std::collections::BTreeMap;

use memoria_domain::{DirPath, DocumentId, Exclusion, ProjectPath, RuleKind};

use crate::error::{AppError, Detail, DetailMap, Diagnostic, ExitClass, Outcome, Severity};
use crate::ports::Services;
use crate::snapshot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintReport {
    pub documents: u64,
    pub readmes: u64,
    pub errors: u64,
    pub warnings: u64,
    pub hints: u64,
}

impl LintReport {
    pub fn to_detail(&self) -> Detail {
        DetailMap::default()
            .number("documents", self.documents)
            .number("readmes", self.readmes)
            .number("errors", self.errors)
            .number("warnings", self.warnings)
            .number("hints", self.hints)
            .build()
    }
}

/// A hint for each section token that matches nothing. Only `lint` reports
/// it, so routine commands do not repeat it. `status --explain` shows the
/// same tokens for one document.
fn unmatched_section_hints(snapshot: &snapshot::Snapshot) -> Vec<Diagnostic> {
    let mut hints = Vec::new();
    for (document, map) in &snapshot.sections {
        for section in map.sections() {
            for token in &section.unmatched {
                let message = if token.starts_with('!') {
                    format!(
                        "section {:?}: `{token}` removes no source that the section includes",
                        section.id.as_str()
                    )
                } else {
                    format!(
                        "section {:?}: `{token}` matches no source in this document's scope",
                        section.id.as_str()
                    )
                };
                let mut hint = Diagnostic::hint("section_pattern_empty", message)
                    .at_path(document.as_str())
                    .with_details(
                        DetailMap::default()
                            .text("section", section.id.as_str())
                            .text("token", token.as_str())
                            .build(),
                    );
                if let Some(line) = section.first_line.checked_sub(1) {
                    hint = hint.at(line, 1);
                }
                hints.push(hint);
            }
        }
    }
    hints
}

/// Whether an ignore pattern excludes everything, such as `**` or `**/*`.
///
/// Such a pattern is the default of an allow list, not a decision about one
/// file. A pattern that names a folder or a file, such as `gen/**`, is a
/// decision that the author made, so lint does not question it, wherever it
/// stands in the list.
fn is_catch_all(pattern: &str) -> bool {
    pattern
        .split('/')
        .all(|component| component == "**" || component == "*")
}

/// The files that one document names in a code span or a link, with the
/// first line that names each one. A name counts only when it holds a `/`
/// and a Git-listed file has that path, from the document's folder or from
/// the project root.
fn named_files(
    services: &Services<'_>,
    snapshot: &snapshot::Snapshot,
    document: &DocumentId,
) -> BTreeMap<ProjectPath, usize> {
    let listed = |path: &ProjectPath| snapshot.collected.decisions.contains_key(path);
    let mut named: BTreeMap<ProjectPath, usize> = BTreeMap::new();
    let mut add = |path: ProjectPath, line: usize| {
        named
            .entry(path)
            .and_modify(|first| *first = (*first).min(line))
            .or_insert(line);
    };
    let bytes = snapshot.document_bytes(document);
    let line_at = |offset: usize| 1 + bytes[..offset].iter().filter(|b| **b == b'\n').count();
    // The body of an import belongs to its provider, which gets the hint. A
    // link there is never a project path, so only code spans need the check.
    let imported: Vec<std::ops::Range<usize>> = services
        .markdown
        .parse(document, bytes)
        .imports
        .iter()
        .map(|import| line_at(import.body.start)..line_at(import.body.end))
        .collect();
    let own = |line: usize| !imported.iter().any(|body| body.contains(&line));
    for (text, line) in services.markdown.code_spans(bytes) {
        if !own(line) || !text.contains('/') {
            continue;
        }
        let path = [document.directory(), DirPath::root()]
            .iter()
            .filter_map(|base| ProjectPath::resolve_relative(base, &text).ok())
            .find(listed);
        if let Some(path) = path {
            add(path, line);
        }
    }
    for reference in snapshot.references.get(document).into_iter().flatten() {
        if listed(&reference.target) {
            add(reference.target.clone(), reference.location.line);
        }
    }
    named
}

/// A hint for each document that names files which an allow list leaves out.
///
/// The document explains those files, but no change to them reaches any
/// document, so `check` stays green while the text goes stale.
fn uncovered_name_hints(services: &Services<'_>, snapshot: &snapshot::Snapshot) -> Vec<Diagnostic> {
    let mut hints = Vec::new();
    for document in &snapshot.collected.documents {
        let uncovered: Vec<(ProjectPath, usize)> = named_files(services, snapshot, document)
            .into_iter()
            .filter(|(path, _)| {
                let decision = &snapshot.collected.decisions[path];
                // Every pattern that leaves the file out counts, in any order:
                // one that names it is the author's decision.
                matches!(decision.exclusion, Some(Exclusion::Rule { .. }))
                    && decision
                        .steps
                        .iter()
                        .filter(|step| step.kind == RuleKind::Ignore)
                        .all(|step| is_catch_all(&step.pattern))
            })
            .collect();
        let Some(line) = uncovered.iter().map(|(_, line)| *line).min() else {
            continue;
        };
        let count = match uncovered.len() {
            1 => "1 file".to_string(),
            many => format!("{many} files"),
        };
        hints.push(
            Diagnostic::hint(
                "named_file_uncovered",
                format!(
                    "this document names {count} that no document covers, so a change there makes nothing pending; if the text explains one of them, add it to `include`"
                ),
            )
            .at_path(document.as_str())
            .at(line, 1)
            .with_details(
                DetailMap::default()
                    .with(
                        "files",
                        Detail::texts(uncovered.iter().map(|(path, _)| path.as_str().to_string())),
                    )
                    .build(),
            ),
        );
    }
    hints
}

pub fn run(services: &Services<'_>) -> Result<Outcome<LintReport>, AppError> {
    let mut snapshot = snapshot::build(services)?;
    let mut hints = unmatched_section_hints(&snapshot);
    hints.extend(uncovered_name_hints(services, &snapshot));
    snapshot.diagnostics.extend(hints);
    let count = |severity: Severity| {
        snapshot
            .diagnostics
            .iter()
            .filter(|d| d.severity == severity)
            .count() as u64
    };
    let report = LintReport {
        documents: snapshot.collected.documents.len() as u64,
        readmes: super::status::DocumentCounts::of(&snapshot).readmes,
        errors: count(Severity::Error),
        warnings: count(Severity::Warning),
        hints: count(Severity::Hint),
    };
    if report.errors > 0 {
        return Err(
            AppError::many(ExitClass::Validation, snapshot.diagnostics.clone())
                .with_data(report.to_detail()),
        );
    }
    Ok(Outcome::new(report, snapshot.diagnostics.clone()))
}

#[cfg(test)]
mod tests {
    use super::is_catch_all;

    #[test]
    fn only_a_pattern_without_a_name_is_a_catch_all() {
        for pattern in ["**", "*", "**/*", "**/**"] {
            assert!(is_catch_all(pattern), "{pattern}");
        }
        for pattern in ["gen/**", "**/*_test.go", "*.md", "docs/openapi.json"] {
            assert!(!is_catch_all(pattern), "{pattern}");
        }
    }
}
