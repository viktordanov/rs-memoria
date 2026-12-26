//! Human-readable rendering of command results.

use std::fmt::Write as _;

use memoria_application::error::Detail;
use memoria_application::packet::{ContentEncoding, FocusedReviewPacket};
use memoria_application::ports::WorkflowOperation;
use memoria_application::usecases::ack::{AckReport, CoverReport};
use memoria_application::usecases::agent::AgentReport;
use memoria_application::usecases::check::CheckReport;
use memoria_application::usecases::command;
use memoria_application::usecases::graph::GraphReport;
use memoria_application::usecases::init::{InitReport, TrackedDocument};
use memoria_application::usecases::invalidate::InvalidateReport;
use memoria_application::usecases::lint::LintReport;
use memoria_application::usecases::plan::ReviewPlan;
use memoria_application::usecases::render::RenderReport;
use memoria_application::usecases::status::StatusReport;

pub fn human_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= KIB * KIB * KIB {
        format!("{:.1} GiB", b / (KIB * KIB * KIB))
    } else if b >= KIB * KIB {
        format!("{:.1} MiB", b / (KIB * KIB))
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn state_diff(report: &memoria_application::usecases::state_diff::StateDiffReport) -> String {
    let mut out = format!(
        "State comparison: {} -> {}\n",
        text_of(&report.before, "path"),
        text_of(&report.after, "path")
    );
    out.push_str(if !report.changes.is_empty() {
        "Logical state changed\n"
    } else if report.byte_equal {
        "Logical state unchanged; encoded bytes identical.\n"
    } else {
        "Logical state unchanged; encoded bytes differ.\n"
    });
    for change in &report.changes {
        let _ = writeln!(out, "\n{}", texts_of(change, "path").join(" -> "));
        for side in ["before", "after"] {
            let _ = writeln!(
                out,
                "  {side} (present: {}):",
                text_of(change, &format!("{side}_present"))
            );
            if let Some(value) = change.get(side) {
                super::human::detail(&mut out, value, 2);
            }
        }
    }
    out.push_str(
        "\nThis compares saved review records. It does not establish current freshness.\n",
    );
    out
}

pub fn state_merge(
    report: &memoria_application::usecases::state_merge::StateMergeReport,
) -> String {
    let mut out = format!(
        "memoria.lock merged. Reviews changed on one side: {}, on both sides: {}.\n",
        report.one_side.len(),
        report.both_sides.len()
    );
    out.push_str(
        "After the merge, run `memoria check` to find the documents that need a review.\n",
    );
    out
}

pub fn explain(report: &memoria_application::usecases::explain::ExplainReport) -> String {
    let mut out = format!(
        "Freshness: {} ({})\n",
        report.document,
        text_of(&report.state, "status")
    );
    super::human::detail(&mut out, &report.state, 0);
    out.push_str("\nChanges:\n");
    super::human::detail(&mut out, &Detail::List(report.changes.clone()), 1);
    out.push_str("\nPolicy (prior rules are not stored):\n");
    super::human::detail(&mut out, &report.policy, 1);
    out.push_str("\nGuidance (advisory context):\n");
    super::human::detail(&mut out, &report.guidance, 1);
    out.push_str("\nGit evidence:\n");
    super::human::detail(&mut out, &Detail::List(report.evidence.clone()), 1);
    let _ = writeln!(
        out,
        "\nRead guidance: {}",
        command("guidance", &report.document)
    );
    let _ = writeln!(
        out,
        "Review packet (when ready): {} --format json",
        command("review", &report.document)
    );
    out
}

fn text_of(detail: &Detail, key: &str) -> String {
    match detail.get(key) {
        Some(Detail::Text(s)) => s.clone(),
        Some(Detail::Number(n)) => n.to_string(),
        Some(Detail::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn texts_of(detail: &Detail, key: &str) -> Vec<String> {
    match detail.get(key) {
        Some(Detail::List(items)) => items
            .iter()
            .filter_map(|i| {
                if let Detail::Text(s) = i {
                    Some(s.clone())
                } else {
                    None
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Plan wording for a task's causes: "input changed: a.rs, b.rs".
fn plan_causes(detail: &Detail) -> String {
    let Some(Detail::List(items)) = detail.get("causes") else {
        return String::new();
    };
    items
        .iter()
        .map(|cause| match text_of(cause, "code").as_str() {
            "never_reviewed" => "never reviewed".to_string(),
            "document_changed" => "own text changed".to_string(),
            "input_changed" => {
                let identities: Vec<String> = match cause.get("changes") {
                    // A rule edit is no reason of its own: the sources that
                    // it added or removed are in the same list.
                    Some(Detail::List(changes)) => changes
                        .iter()
                        .filter(|change| text_of(change, "kind") != "policy")
                        .map(|change| text_of(change, "identity"))
                        .collect(),
                    _ => Vec::new(),
                };
                let mut shown: Vec<String> = identities.iter().take(3).cloned().collect();
                if identities.len() > 3 {
                    shown.push(format!("and {} more", identities.len() - 3));
                }
                format!("input changed: {}", shown.join(", "))
            }
            "explicit_invalidation" => format!(
                "semantic review [{}]: {}",
                text_of(cause, "id"),
                text_of(cause, "reason")
            ),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn causes_of(detail: &Detail) -> String {
    match detail.get("causes") {
        Some(Detail::List(items)) => items
            .iter()
            .map(|cause| {
                let code = text_of(cause, "code");
                if code == "explicit_invalidation" {
                    format!(
                        "{code}#{} ({})",
                        text_of(cause, "id"),
                        text_of(cause, "reason")
                    )
                } else {
                    code
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

/// The most document rows that the `init` preview prints.
const INIT_DOCUMENT_ROWS: usize = 40;

fn init_documents(out: &mut String, documents: &[TrackedDocument]) {
    if documents.is_empty() {
        return;
    }
    let _ = writeln!(
        out,
        "\nDocuments to track, with the number of files each one covers:"
    );
    for document in documents.iter().take(INIT_DOCUMENT_ROWS) {
        let _ = writeln!(
            out,
            "  {:>5}  {}{}",
            document.scope_files,
            document.path,
            if document.outside_rules { " *" } else { "" }
        );
    }
    if documents.len() > INIT_DOCUMENT_ROWS {
        let _ = writeln!(
            out,
            "  and {} more; `memoria init --format json` lists all of them",
            documents.len() - INIT_DOCUMENT_ROWS
        );
    }
    if documents.iter().any(|document| document.outside_rules) {
        let _ = writeln!(
            out,
            "  * your rules leave this path out, but every README.md is tracked"
        );
    }
}

pub fn init(report: &InitReport) -> String {
    let mut out = String::new();
    if report.applied {
        let _ = writeln!(out, "memoria init --apply");
    } else {
        let _ = writeln!(out, "memoria init preview. Nothing was written.");
    }
    // The strategy explanation comes before the file operations: the author
    // chooses the documentation model, not the tool.
    let _ = writeln!(out, "\nWhat Memoria does:");
    for line in &report.strategy {
        let _ = writeln!(out, "  - {line}");
    }
    let _ = writeln!(out, "\nDocumentation strategies other projects use:");
    for example in &report.examples {
        let _ = writeln!(out, "  - {}: {}", example.name, example.summary);
    }
    if let Some(documents) = &report.documents {
        init_documents(&mut out, documents);
    }
    let _ = writeln!(out, "\nCommitted files:");
    for file in &report.files {
        let _ = writeln!(out, "  {:<7} {}", file.action, file.path);
    }
    let _ = writeln!(
        out,
        "\nTo consider for `ignore` in memoria.toml, if no document explains them:\n  {}",
        report.ignore_candidates.join("  ")
    );
    let _ = writeln!(
        out,
        "\nFor AGENTS.md or CLAUDE.md, so that agents finish the reviews they cause:"
    );
    for line in &report.agent_instructions {
        let _ = writeln!(out, "  {line}");
    }
    let _ = writeln!(
        out,
        "\nRoot README.md  {}",
        if report.root_readme_present {
            "present"
        } else {
            "missing; write it before `memoria init --apply`"
        }
    );
    if report.applied {
        for path in &report.created {
            let _ = writeln!(out, "created   {path}");
        }
        for path in &report.existing {
            let _ = writeln!(out, "existing  {path}");
        }
    } else {
        let _ = writeln!(
            out,
            "\nRun `memoria init --apply` to create the missing files."
        );
    }
    let _ = writeln!(out, "Then run `{}`.", report.next_command);
    out
}

pub fn guidance(report: &memoria_application::usecases::guidance::GuidanceReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Guidance for {}", report.document);
    let _ = writeln!(out, "Digest          {}", report.digest);
    match report.changed_since_review {
        None => {
            let _ = writeln!(out, "Reviewed        never");
        }
        Some(changed) => {
            let _ = writeln!(
                out,
                "Reviewed        {} ({})",
                report.reviewed_digest.as_deref().unwrap_or("none"),
                if changed { "changed" } else { "unchanged" }
            );
        }
    }
    let sectioned = report.has_section_guides();
    let field = |entry: &Detail, key: &str| match entry.get(key) {
        Some(Detail::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let project_entry = |out: &mut String, entry: &Detail| {
        let scope = field(entry, "scope");
        let scope = if scope.is_empty() {
            "<root>".to_string()
        } else {
            scope
        };
        let _ = writeln!(
            out,
            "\n  [{} {} scope={scope}]\n{}",
            field(entry, "kind"),
            field(entry, "source"),
            field(entry, "text").trim_end()
        );
    };
    if report.entries.is_empty() {
        let _ = writeln!(
            out,
            "\nThis boundary has no guidance. Add entries under [documentation] in memoria.toml."
        );
    } else if !sectioned {
        let _ = writeln!(out, "\nEffective guidance, in applied order:");
        for entry in &report.entries {
            project_entry(&mut out, entry);
        }
    } else {
        // Two labelled layers: project guidance for the whole document, then
        // each section guide with the sections that name it.
        let (section, project): (Vec<&Detail>, Vec<&Detail>) = report
            .entries
            .iter()
            .partition(|entry| field(entry, "kind") == "section");
        let _ = writeln!(
            out,
            "\nProject guidance, in applied order. It applies to the whole document:"
        );
        if project.is_empty() {
            let _ = writeln!(
                out,
                "\n  none. Add entries under [documentation] in memoria.toml."
            );
        }
        for entry in project {
            project_entry(&mut out, entry);
        }
        let _ = writeln!(out, "\nSection guides:");
        for entry in section {
            let _ = writeln!(
                out,
                "\n  [section {}] {}\n{}",
                field(entry, "source"),
                guide_sections(entry),
                field(entry, "text").trim_end()
            );
        }
    }
    if !report.scopes.is_empty() {
        let _ = writeln!(out, "\nScopes that add guidance:");
        for scope in &report.scopes {
            let label = if scope.scope.is_empty() {
                "<root>"
            } else {
                scope.scope.as_str()
            };
            let _ = writeln!(
                out,
                "  {label} ({} entries, {}): {}",
                scope.entries, scope.source, scope.inspect_command
            );
        }
    }
    if !report.section_guides.is_empty() {
        let _ = writeln!(out, "\nRegistered section guides:");
        for guide in &report.section_guides {
            let _ = writeln!(
                out,
                "  {}: {} document{}, {} section{}",
                guide.source,
                guide.documents,
                if guide.documents == 1 { "" } else { "s" },
                guide.sections,
                if guide.sections == 1 { "" } else { "s" }
            );
        }
    }
    if sectioned {
        let _ = writeln!(out, "\n{}", memoria_application::guidance::CONFLICT_RULE);
    } else {
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "Guidance is review context. It never selects files and never decides freshness."
    );
    out
}

/// "commands (lines 6-9), checks (lines 12-15)" for one section guide entry.
fn guide_sections(entry: &Detail) -> String {
    let Some(Detail::List(sections)) = entry.get("sections") else {
        return String::new();
    };
    sections
        .iter()
        .map(|section| {
            let id = match section.get("id") {
                Some(Detail::Text(id)) if !id.is_empty() => id.clone(),
                _ => "?".to_string(),
            };
            let line = |index: usize| match section.get("lines") {
                Some(Detail::List(lines)) => match lines.get(index) {
                    Some(Detail::Number(n)) => *n,
                    _ => 0,
                },
                _ => 0,
            };
            format!("{id} (lines {}-{})", line(0), line(1))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// "Documents N: M READMEs, K opted-in documents; H handoffs; S sources
/// covered by more than one document".
fn document_counts(counts: &memoria_application::usecases::status::DocumentCounts) -> String {
    format!(
        "Documents       {}: {} README{}, {} opted-in document{}; {} handoff{}; {} source{} covered by more than one document",
        counts.documents,
        counts.readmes,
        if counts.readmes == 1 { "" } else { "s" },
        counts.opted_in,
        if counts.opted_in == 1 { "" } else { "s" },
        counts.handoffs,
        if counts.handoffs == 1 { "" } else { "s" },
        counts.overlapping_sources,
        if counts.overlapping_sources == 1 {
            ""
        } else {
            "s"
        },
    )
}

/// The guidance assessment: which reviewed documents saw a different
/// guidance text, and the decision the reader makes next.
pub fn guidance_assessment(
    report: &memoria_application::usecases::guidance::GuidanceAssessment,
) -> String {
    let mut out = String::new();
    if report.groups.is_empty() {
        out.push_str("No reviewed document has changed guidance.\n");
        return out;
    }
    let _ = writeln!(
        out,
        "Guidance changed since review for {} document{}.",
        report.changed_documents,
        if report.changed_documents == 1 {
            ""
        } else {
            "s"
        }
    );
    for (index, group) in report.groups.iter().enumerate() {
        let _ = writeln!(
            out,
            "\nChange {}: {} document{}, reviewed under guidance {}, now {}",
            index + 1,
            group.documents.len(),
            if group.documents.len() == 1 { "" } else { "s" },
            group.reviewed_digest,
            group.current_digest
        );
        for document in &group.documents {
            let _ = writeln!(out, "  {document}");
        }
        if group.sources.is_empty() {
            out.push_str("  Current guidance: none\n");
        } else {
            let _ = writeln!(
                out,
                "  Current guidance sources: {}",
                group.sources.join(", ")
            );
        }
    }
    let first = &report.groups[0].documents[0];
    let _ = writeln!(
        out,
        "\nDecide which documents this change affects. Memoria records nothing until you act.\n  1. Read the current guidance: {guidance}\n  2. Compare it with its history: git log -p -- memoria.toml and the guidance files above\n  3. For each affected document or folder: memoria invalidate doc:<DOCUMENT> --reason \"<what changed>\" (or subtree:<DIRECTORY>), then review it\nDocuments you leave alone stay listed here until their next review. Do not acknowledge them to clear this list.",
        guidance = command("guidance", first)
    );
    out
}

pub fn summary(report: &memoria_application::usecases::status::StatusSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", document_counts(&report.counts));
    let _ = writeln!(out, "Selected files  {}", report.selected_files);
    let _ = writeln!(
        out,
        "Input size      {}",
        human_bytes(report.selected_bytes)
    );
    let _ = writeln!(
        out,
        "Reviews         {} current, {} pending, {} never reviewed, {} waiting",
        report.current, report.pending, report.never_reviewed, report.waiting
    );
    let _ = writeln!(
        out,
        "Guidance        {} documents, {} changed since review, {} never reviewed",
        report.guidance.documents_with_guidance,
        report.guidance.changed_documents,
        report.guidance.unreviewed_documents
    );
    let _ = writeln!(
        out,
        "Coverage        {} uncovered, {} disconnected",
        report.unowned, report.disconnected
    );
    let _ = writeln!(
        out,
        "Invalidations   {} open, {} missing targets",
        report.open_invalidations, report.missing_invalidation_targets
    );
    let _ = writeln!(
        out,
        "Diagnostics     {} errors, {} warnings",
        report.error_diagnostics, report.warning_diagnostics
    );
    out
}

/// `file` is the `--file` argument. The caller knows that path, and Git passes
/// a random one for each side of a diff, so only the project view prints it.
pub fn state_inspect(
    report: &memoria_application::usecases::state_inspect::InspectReport,
    file: Option<&str>,
) -> String {
    let i = &report.inspected;
    let mut out = String::new();
    if file.is_none() {
        let _ = writeln!(out, "State file      {}", i.path);
    }
    let _ = writeln!(out, "Format          version {}", i.format_version);
    let _ = writeln!(out, "Codec           {}", i.codec);
    let _ = writeln!(out, "File bytes      {}", i.file_bytes);
    let _ = writeln!(out, "Payload bytes   {}", i.payload_bytes);
    let _ = writeln!(out, "Checksum        {}", i.checksum);
    let _ = writeln!(out, "Revision        {}", i.state.revision);
    let _ = writeln!(out, "Next id         {}", i.state.next_invalidation_id);
    let digests: std::collections::BTreeMap<&str, &str> = i
        .guidance
        .iter()
        .map(|(document, digest)| (document.as_str(), digest.as_str()))
        .collect();
    let _ = writeln!(out, "\nReviews ({}):", i.state.reviews.len());
    for (document, record) in &i.state.reviews {
        let _ = writeln!(
            out,
            "  {document}\n    revision {} by {} at {} ({})",
            record.revision,
            record.reviewer.as_str(),
            record.reviewed_at,
            record.result.as_str()
        );
        let _ = writeln!(
            out,
            "    files {}, imports {}, guidance {}",
            record.manifest.files().len(),
            record.manifest.imports().len(),
            digests
                .get(document.as_str())
                .copied()
                .unwrap_or("0000000000000000")
        );
        let _ = writeln!(
            out,
            "    commit {}{}",
            record.git.base_commit.as_deref().unwrap_or("none"),
            if record.git.worktree_dirty {
                " (dirty)"
            } else {
                ""
            }
        );
        let _ = writeln!(
            out,
            "    coverage evidence: {}",
            match record.coverage.folders() {
                None => "not recorded".to_string(),
                Some([]) => "none handed off".to_string(),
                Some(folders) => folders
                    .iter()
                    .map(|folder| format!("{folder}/"))
                    .collect::<Vec<_>>()
                    .join(", "),
            }
        );
        let _ = writeln!(out, "    note {}", record.note.as_str());
    }
    let _ = writeln!(
        out,
        "\nActive invalidations ({}):",
        i.state.invalidations.len()
    );
    for invalidation in &i.state.invalidations {
        let _ = writeln!(
            out,
            "  #{} {} at {}: {}",
            invalidation.id,
            invalidation.scope,
            invalidation.created_at,
            invalidation.reason.as_str()
        );
        let _ = writeln!(
            out,
            "    {} target(s), {} still pending",
            invalidation.targets.len(),
            invalidation.pending.len()
        );
    }
    let _ = writeln!(
        out,
        "\nInspection reads stored bytes only. Run `memoria status` for worktree freshness."
    );
    out
}

pub fn status(report: &StatusReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", document_counts(&report.counts));
    let _ = writeln!(out, "Selected files  {}", report.selected_files);
    let _ = writeln!(
        out,
        "Input size      {}",
        human_bytes(report.selected_bytes)
    );
    let _ = writeln!(
        out,
        "Reviews         {} current, {} pending, {} never reviewed, {} waiting",
        report.current, report.pending, report.never_reviewed, report.waiting
    );
    let pending_total: usize = report
        .invalidations
        .iter()
        .map(|i| i.pending_existing.len() + i.pending_missing.len())
        .sum();
    let _ = writeln!(
        out,
        "Invalidations   {} active, {} documents pending",
        report.invalidations.len(),
        pending_total
    );
    let _ = writeln!(
        out,
        "Navigation      {} document(s) not reachable from the root",
        report.disconnected.len()
    );
    let _ = writeln!(
        out,
        "Coverage        {} selected file(s) that no document covers",
        report.unowned.len()
    );
    if !report.boundaries.is_empty() {
        let _ = writeln!(
            out,
            "Boundaries      {} nested repository path(s) not entered",
            report.boundaries.len()
        );
    }
    if !report.exclusions.is_empty() {
        let parts: Vec<String> = report
            .exclusions
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let _ = writeln!(out, "Excluded        {}", parts.join(", "));
    }
    for inv in &report.invalidations {
        let _ = writeln!(
            out,
            "\ninvalidation #{} ({}) {:?}",
            inv.id, inv.scope, inv.reason
        );
        for doc in &inv.pending_existing {
            let _ = writeln!(out, "  pending  {doc}");
        }
        for doc in &inv.pending_missing {
            let _ = writeln!(out, "  missing  {doc}");
        }
    }
    if !report.documents.is_empty() {
        let _ = writeln!(out, "\nDocuments:");
        for doc in &report.documents {
            let mut line = format!(
                "  {:<16} {}",
                text_of(doc, "status"),
                text_of(doc, "document")
            );
            let waiting = texts_of(doc, "waiting_on");
            if !waiting.is_empty() {
                let _ = write!(line, "  waiting on {}", waiting.join(", "));
            }
            let causes = causes_of(doc);
            if !causes.is_empty() {
                let _ = write!(line, "  [{causes}]");
            }
            if text_of(doc, "render_required") == "true" {
                line.push_str("  (render required)");
            }
            if text_of(doc, "disconnected") == "true" {
                line.push_str("  (disconnected)");
            }
            let _ = writeln!(out, "{line}");
        }
    }
    for path in &report.unowned {
        let _ = writeln!(out, "uncovered  {path}");
    }
    if let Some(explanation) = &report.explanation {
        let _ = writeln!(out, "\nExplain {}", explanation.path);
        let _ = writeln!(out, "  outcome  {}", explanation.outcome);
        let _ = writeln!(out, "  reason   {}", explanation.reason);
        if !explanation.covered_by.is_empty() {
            let _ = writeln!(out, "  covered by {}", explanation.covered_by.join(", "));
        }
        for handoff in &explanation.handed_off {
            let _ = writeln!(
                out,
                "  handed off by {} ({} at {}:{}) to {}",
                handoff.by, handoff.via, handoff.by, handoff.line, handoff.to
            );
        }
        if let Some(facts) = &explanation.document {
            let _ = writeln!(
                out,
                "  kind     {}\n  scope    {} source(s)",
                facts.kind, facts.scope_files
            );
            for source in &facts.scope {
                let _ = writeln!(out, "             {source}");
            }
            for handoff in &facts.handoffs {
                let _ = writeln!(
                    out,
                    "  hands off {}/ to {} ({}, line {})",
                    handoff.subtree, handoff.to, handoff.via, handoff.line
                );
            }
            for handoff in &facts.handed_off_by {
                let _ = writeln!(
                    out,
                    "  handed its folder by {} ({}, line {})",
                    handoff.by, handoff.via, handoff.line
                );
            }
            if facts.section_state != "absent" {
                let _ = writeln!(out, "  sections {}", facts.section_state);
            }
            for section in &facts.sections {
                let _ = writeln!(
                    out,
                    "  section  {}: {} -> {} source(s)",
                    section.id,
                    section.files.join(" "),
                    section.sources.len()
                );
                for source in &section.sources {
                    let _ = writeln!(out, "             {source}");
                }
                if !section.unmatched.is_empty() {
                    let _ = writeln!(
                        out,
                        "             no match: {}",
                        section.unmatched.join(" ")
                    );
                }
            }
        }
        for section in &explanation.sections {
            let _ = writeln!(
                out,
                "  section  {}#{} via {}",
                section.document,
                section.id,
                section.via.join(" ")
            );
        }
        for step in &explanation.steps {
            let _ = writeln!(out, "  rule     {step}");
        }
    }
    out
}

pub fn lint(report: &LintReport) -> String {
    format!(
        "Documents {} ({} README(s)): {} error(s), {} warning(s), {} hint(s)\n",
        report.documents, report.readmes, report.errors, report.warnings, report.hints
    )
}

pub fn plan(report: &ReviewPlan) -> String {
    let mut out = String::new();
    if report.tasks.is_empty() {
        let _ = writeln!(out, "No document needs review.");
    } else {
        let _ = writeln!(
            out,
            "Review plan: {} pending document{} (dependency order)",
            report.tasks.len(),
            if report.tasks.len() == 1 { "" } else { "s" }
        );
        for task in &report.tasks {
            let kind = if text_of(task, "document_kind") == "opted_in" {
                "opted-in document"
            } else {
                "README"
            };
            let mut line = format!(
                "{:>3}. {}  {kind}",
                text_of(task, "order"),
                text_of(task, "document")
            );
            let causes = plan_causes(task);
            if !causes.is_empty() {
                let _ = write!(line, " · {causes}");
            }
            let waiting = texts_of(task, "waiting_on");
            if waiting.is_empty() {
                line.push_str(" · ready");
            } else {
                let _ = write!(line, " · waiting on {}", waiting.join(", "));
            }
            let co = texts_of(task, "co_covering");
            if !co.is_empty() {
                let _ = write!(line, " · also covered by {}", co.join(", "));
            }
            if text_of(task, "render_required") == "true" {
                line.push_str("  (run `memoria render` first)");
            }
            if text_of(task, "guidance_changed") == "true" {
                line.push_str(" · guidance changed since its review");
            }
            let _ = writeln!(out, "{line}");
        }
    }
    for waiting in &report.waiting_current {
        let _ = writeln!(
            out,
            "     current  {}  waiting on {}",
            text_of(waiting, "document"),
            texts_of(waiting, "waiting_on").join(", ")
        );
    }
    if report.guidance_changed_documents > 0 {
        let _ = writeln!(
            out,
            "Guidance changed since review for {} document{}. Assess it: {}",
            report.guidance_changed_documents,
            if report.guidance_changed_documents == 1 {
                ""
            } else {
                "s"
            },
            memoria_application::usecases::plan::GUIDANCE_ASSESSMENT_COMMAND
        );
    }
    match &report.next_action {
        Some((kind, next)) => {
            let _ = writeln!(out, "Next: {}", command(kind, next));
        }
        None if !report.tasks.is_empty() => {
            let _ = writeln!(
                out,
                "Next: review or render the pending dependencies first."
            );
        }
        None => {}
    }
    out
}

pub fn packet(packet: &FocusedReviewPacket) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Focused review: {}", packet.document);
    let _ = writeln!(out, "Token           {}", packet.token);
    let _ = writeln!(out, "Revision        {}", packet.review_revision);
    let _ = writeln!(
        out,
        "Input size      {} in {} record(s)",
        human_bytes(packet.raw_input_bytes),
        packet.record_count
    );
    let _ = writeln!(out, "Owned files     {}", packet.manifest.files().len());
    let _ = writeln!(out, "Imports         {}", packet.manifest.imports().len());
    let _ = writeln!(
        out,
        "Consumers       {}",
        if packet.context.consumers.is_empty() {
            "none".to_string()
        } else {
            packet.context.consumers.join(", ")
        }
    );
    let _ = writeln!(
        out,
        "Git             base {} ({})",
        packet.context.git.base_commit.as_deref().unwrap_or("none"),
        if packet.context.git.worktree_dirty {
            "dirty worktree"
        } else {
            "clean worktree"
        }
    );
    let _ = writeln!(
        out,
        "\nThis human view is for reading. Use `--format json` output with `memoria ack --packet`."
    );
    if !packet.covered_invalidations.is_empty() {
        let _ = writeln!(out, "\nSemantic review reasons:");
        for (id, reason) in &packet.covered_invalidations {
            let _ = writeln!(out, "  #{id}: {reason}");
        }
    }
    // Effective guidance comes before the owned evidence: read the project's
    // documentation goals before you judge this boundary.
    let guidance = &packet.context.guidance;
    let _ = writeln!(
        out,
        "\nProject documentation guidance (digest {}):",
        guidance.digest
    );
    if guidance.entries.is_empty() {
        let _ = writeln!(out, "  none declared for this boundary");
    } else {
        for entry in &guidance.entries {
            if entry.kind.as_str() == "section" {
                let sections: Vec<String> = entry
                    .sections
                    .iter()
                    .map(|s| format!("{} (lines {}-{})", s.id, s.first_line, s.last_line))
                    .collect();
                let _ = writeln!(
                    out,
                    "  [section {}] {}\n{}",
                    entry.source,
                    sections.join(", "),
                    entry.text.trim_end()
                );
                continue;
            }
            let scope = if entry.scope.is_root() {
                "<root>".to_string()
            } else {
                entry.scope.as_str().to_string()
            };
            let _ = writeln!(
                out,
                "  [{} {} scope={scope}]\n{}",
                entry.kind,
                entry.source,
                entry.text.trim_end()
            );
        }
    }
    match &packet.context.previous_review {
        Some(record) => {
            let _ = writeln!(
                out,
                "\nPrevious review: revision {} by {} at {} ({}): {}",
                record.revision,
                record.reviewer.as_str(),
                record.reviewed_at,
                record.result.as_str(),
                record.note.as_str()
            );
        }
        None => {
            let _ = writeln!(out, "\nPrevious review: none");
        }
    }
    if !packet.context.changes.is_empty() {
        let _ = writeln!(out, "\nChanged inputs:");
        for change in &packet.context.changes {
            let _ = writeln!(
                out,
                "  {} {} {}",
                change.change, change.kind, change.identity
            );
        }
    }
    for diff in &packet.context.diffs {
        let _ = writeln!(
            out,
            "\nDiff {} [{}]{}",
            diff.identity,
            diff.status,
            diff.reason
                .as_ref()
                .map(|r| format!(": {r}"))
                .unwrap_or_default()
        );
        if let Some(text) = &diff.text {
            out.push_str(text);
        }
    }
    let _ = writeln!(
        out,
        "\n==== DOCUMENT {} ({} bytes) ====",
        packet.content.document.path, packet.content.document.bytes
    );
    out.push_str(&String::from_utf8_lossy(&packet.content.document.body));
    for file in &packet.content.files {
        let _ = writeln!(
            out,
            "\n==== FILE {} ({} bytes, {}) ====",
            file.path,
            file.bytes,
            file.encoding.as_str()
        );
        match file.encoding {
            ContentEncoding::Utf8 => out.push_str(&String::from_utf8_lossy(&file.body)),
            ContentEncoding::Base64 => {
                let _ = writeln!(out, "(binary content omitted from the human view)");
            }
        }
    }
    for import in &packet.content.imports {
        let _ = writeln!(
            out,
            "\n==== IMPORT {}#{} ({} bytes) ====",
            import.document, import.export_id, import.bytes
        );
        out.push_str(&String::from_utf8_lossy(&import.body));
    }
    out
}

pub fn render(report: &RenderReport) -> String {
    let mut out = String::new();
    let changed: Vec<_> = report.changed().collect();
    if changed.is_empty() {
        let _ = writeln!(
            out,
            "All import blocks are current ({} document(s) checked).",
            report.documents.len()
        );
        return out;
    }
    for document in changed {
        let verb = if report.dry_run {
            "would update"
        } else if document.applied {
            "updated"
        } else {
            "not applied"
        };
        let _ = writeln!(out, "{verb}  {}", document.document);
        for patch in &document.patches {
            let _ = writeln!(
                out,
                "    line {}: {}#{} ({} -> {} bytes)",
                patch.line, patch.provider, patch.export_id, patch.before_bytes, patch.after_bytes
            );
        }
    }
    out
}

/// `verbose` adds how to finish a history check that ran out of budget. The
/// next review searches the same history again, so this is rarely needed.
pub fn ack(report: &AckReport, verbose: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Recorded {} revision {} ({}) by {}",
        report.document, report.revision, report.result, report.reviewer
    );
    if !report.cleared.is_empty() {
        let ids: Vec<String> = report.cleared.iter().map(|id| format!("#{id}")).collect();
        let _ = writeln!(out, "Cleared invalidations: {}", ids.join(", "));
    }
    for (id, reason) in &report.still_pending {
        let _ = writeln!(out, "Still pending: #{id} {reason:?}");
    }
    if let Some(stopped) = report.coverage_stopped.as_ref().filter(|_| verbose) {
        let _ = writeln!(
            out,
            "History check stopped at its limit: {} of {} inputs verified, so no base commit was recorded.",
            stopped.verified, stopped.total
        );
        if stopped.worktree_dirty {
            let _ = writeln!(
                out,
                "To finish it, commit the reviewed bytes, then run: {} --cover",
                command("ack", &report.document)
            );
        } else {
            let _ = writeln!(
                out,
                "To finish it: {} --cover",
                command("ack", &report.document)
            );
        }
    }
    match (report.pending_documents, &report.next_action) {
        (0, _) => {
            let _ = writeln!(
                out,
                "No document needs review. Commit memoria.lock with your change."
            );
        }
        (left, Some((kind, document))) => {
            let _ = writeln!(
                out,
                "{left} {} left. Next: {}",
                if left == 1 { "document" } else { "documents" },
                command(kind, document)
            );
        }
        (left, None) => {
            let _ = writeln!(
                out,
                "{left} {} left. Next: memoria review",
                if left == 1 { "document" } else { "documents" }
            );
        }
    }
    out
}

pub fn cover(report: &CoverReport) -> String {
    let short = &report.commit[..report.commit.len().min(12)];
    if report.already_covered {
        format!(
            "{} already has base commit {short}. Nothing changed.\n",
            report.document
        )
    } else {
        format!(
            "Recorded base commit {short} for {}: all {} reviewed inputs match it. The review itself is unchanged.\n",
            report.document, report.total
        )
    }
}

pub fn invalidate(report: &InvalidateReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Invalidation #{} ({}) recorded: {:?}",
        report.id, report.scope, report.reason
    );
    for target in &report.targets {
        let _ = writeln!(out, "  pending  {target}");
    }
    out
}

pub fn check(report: &CheckReport) -> String {
    let older = older_reviews(&report.to_detail());
    let mut out = match &older {
        None => format!(
            "OK: {} document(s) current, imports rendered, no coverage or structure errors.\n",
            report.documents
        ),
        Some(older) => format!("OK: your change leaves nothing to review.\n{older}"),
    };
    if report.lock_committed == Some(false) {
        let _ = writeln!(
            out,
            "memoria.lock is not committed. Commit it with your change, or CI does not see these reviews."
        );
    }
    out
}

/// One line for each pending document: why, and what it waits for.
fn pending_lines(out: &mut String, pending: &[Detail]) {
    for document in pending {
        let _ = write!(
            out,
            "  {} · {}",
            text_of(document, "document"),
            plan_causes(document)
        );
        let waiting = texts_of(document, "waiting_on");
        match waiting.as_slice() {
            [] => {}
            [one] => {
                let _ = write!(out, " · waiting on {one}");
            }
            many => {
                let _ = write!(out, " · waiting on {} documents", many.len());
            }
        }
        out.push('\n');
    }
}

/// What `check --base` found but does not count, or `None` without any.
fn older_reviews(data: &Detail) -> Option<String> {
    let pending = match data.get("older_pending") {
        Some(Detail::List(pending)) => pending.as_slice(),
        _ => &[],
    };
    let imports = texts_of(data, "older_outdated_imports");
    let mut out = String::new();
    if !pending.is_empty() {
        let _ = writeln!(
            out,
            "Older, not from your change: {}",
            match pending.len() {
                1 => "1 document needs review".to_string(),
                many => format!("{many} documents need review"),
            }
        );
        pending_lines(&mut out, pending);
    }
    if !imports.is_empty() {
        let _ = writeln!(out, "Older, not from your change: outdated imports");
        for import in imports {
            let _ = writeln!(out, "  {import}");
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The failing `check`: one line for each document, then the next command.
///
/// `data` is the report the failure carries. `None` means the failure happened
/// before there was a report, so the diagnostics alone explain it.
pub fn check_failed(data: &Detail) -> Option<String> {
    let Some(Detail::List(pending)) = data.get("pending") else {
        return None;
    };
    let outdated = texts_of(data, "outdated_imports").len() as u64;
    let structural = match data.get("structural_errors") {
        Some(Detail::Number(count)) => *count,
        _ => 0,
    };
    let count = |count: u64, one: &str, many: &str| {
        (count > 0).then(|| format!("{count} {}", if count == 1 { one } else { many }))
    };
    let reasons: Vec<String> = [
        count(
            pending.len() as u64,
            "document needs review",
            "documents need review",
        ),
        count(outdated, "outdated import", "outdated imports"),
        count(structural, "structural error", "structural errors"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut out = format!("FAILED: {}\n", reasons.join(", "));
    pending_lines(&mut out, pending);
    if let Some(older) = older_reviews(data) {
        out.push_str(&older);
    }
    if !pending.is_empty() && structural == 0 {
        let with_base = data.get("base").is_some_and(|base| *base != Detail::Null);
        let _ = writeln!(
            out,
            "{}",
            if with_base {
                "Review these before you push or hand over."
            } else {
                "Review what your change affected before you push or hand over. To see only those documents, name the branch you started from: memoria check --base main"
            }
        );
    }
    if structural > 0 {
        let _ = writeln!(
            out,
            "Next: fix the structural {}, then run memoria check again.",
            if structural == 1 { "error" } else { "errors" }
        );
    } else if let Some(next) = data
        .get("next_action")
        .filter(|next| **next != Detail::Null)
    {
        let _ = writeln!(
            out,
            "Next: {}",
            command(&text_of(next, "kind"), text_of(next, "document"))
        );
    } else if outdated > 0 {
        let _ = writeln!(out, "Next: memoria render");
    }
    Some(out)
}

pub fn graph(report: &GraphReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Nodes:");
    for node in &report.nodes {
        let mut line = format!(
            "  {:<16} {} ({} file(s))",
            text_of(node, "status"),
            text_of(node, "document"),
            text_of(node, "scope_files")
        );
        if text_of(node, "waiting") == "true" {
            let _ = write!(
                line,
                "  waiting on {}",
                texts_of(node, "waiting_on").join(", ")
            );
        }
        if text_of(node, "disconnected") == "true" {
            line.push_str("  (disconnected)");
        }
        let _ = writeln!(out, "{line}");
    }
    let _ = writeln!(out, "Edges:");
    for edge in &report.edges {
        let kind = text_of(edge, "kind");
        let extra = if kind == "import" {
            format!("#{}", text_of(edge, "export_id"))
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "  {:<7} {} -> {}{extra}",
            kind,
            text_of(edge, "from"),
            text_of(edge, "to")
        );
    }
    out
}

pub fn agent(report: &AgentReport) -> String {
    let mut out = String::new();
    let plan = &report.plan;
    let verb = match (report.dry_run, plan.no_change, report.applied) {
        (true, _, _) => "dry run",
        (_, true, _) => "no change",
        (_, _, true) => "applied",
        _ => "planned",
    };
    let _ = writeln!(
        out,
        "{verb}: {} target={} destination={}",
        plan_operation(plan),
        plan.target.as_str(),
        plan.destination
    );
    let _ = writeln!(out, "  scope      {}", plan.scope.as_str());
    let _ = writeln!(out, "  state      {}", plan.state);
    let _ = writeln!(
        out,
        "  version    installed {} / embedded {}",
        plan.package_version.as_deref().unwrap_or("none"),
        plan.embedded_version
    );
    let _ = writeln!(out, "  existing   {}", plan.existing);
    for path in &plan.modified_paths {
        let _ = writeln!(out, "  modified   {path}");
    }
    for path in &plan.unknown_paths {
        let _ = writeln!(out, "  unknown    {path}");
    }
    for artifact in &plan.retained_artifacts {
        let _ = writeln!(
            out,
            "  retained   {} ({}, removable_by_uninstall={})",
            artifact.path, artifact.reason, artifact.removable_by_uninstall
        );
    }
    for package in &plan.overlapping {
        let _ = writeln!(
            out,
            "  overlap    {} {} ({}): {}",
            package.scope, package.destination, package.state, package.note
        );
    }
    if plan.recovery_needed {
        let _ = writeln!(
            out,
            "  recovery   an interrupted transaction will be recovered first"
        );
    }
    for path in &plan.writes {
        let _ = writeln!(out, "  write      {path}");
    }
    for path in &plan.replaced {
        let _ = writeln!(out, "  replace    {path}");
    }
    for path in &plan.removals {
        let _ = writeln!(out, "  remove     {path}");
    }
    if let Some(backup) = &plan.backup {
        let _ = writeln!(out, "  backup     {backup}");
    }
    out
}

fn plan_operation(plan: &memoria_application::ports::SkillPlan) -> &'static str {
    plan.operation.as_str()
}

/// The managed consumer GitHub workflow plan or result.
pub fn github_workflow(
    report: &memoria_application::usecases::github_workflow::WorkflowReport,
) -> String {
    let mut out = String::new();
    let plan = &report.plan;
    let verb = match (report.applied, report.dry_run, plan.no_change) {
        (true, _, _) => "applied",
        (_, _, true) => "no change",
        (_, true, _) => "dry run",
        _ => "preview",
    };
    let _ = writeln!(
        out,
        "{verb}: integrations github {} {}",
        report.operation.as_str(),
        plan.path
    );
    let _ = writeln!(out, "  state      {}", plan.state);
    let _ = writeln!(out, "  record     {}", plan.record_path);
    let _ = writeln!(
        out,
        "  memoria    installed {} / desired {}",
        plan.installed_version.as_deref().unwrap_or("none"),
        plan.desired_version
    );
    let _ = writeln!(
        out,
        "  action ref installed {} / desired {}",
        plan.installed_action_ref.as_deref().unwrap_or("none"),
        plan.desired_action_ref
    );
    let _ = writeln!(
        out,
        "  runner     installed {} / desired {}",
        plan.installed_runner.as_deref().unwrap_or("none"),
        plan.desired_runner
    );
    let _ = writeln!(
        out,
        "  template   installed {} / desired {}",
        plan.installed_template
            .map_or("none".to_string(), |template| template.to_string()),
        plan.desired_template
    );
    for path in &plan.writes {
        let _ = writeln!(out, "  write      {path}");
    }
    for path in &plan.removals {
        let _ = writeln!(out, "  remove     {path}");
    }
    for artifact in &plan.retained_artifacts {
        let _ = writeln!(
            out,
            "  retained   {} ({}, removable_by_uninstall={})",
            artifact.path, artifact.reason, artifact.removable_by_uninstall
        );
    }
    for name in &plan.siblings {
        let _ = writeln!(out, "  sibling    .github/workflows/{name}");
    }
    for note in &plan.notes {
        let _ = writeln!(out, "  note       {note}");
    }
    if plan.recovery_needed {
        let _ = writeln!(
            out,
            "  recovery   an interrupted transaction must be resolved before a change"
        );
    }
    if let Some(rendered) = &plan.rendered
        && !report.applied
    {
        let _ = writeln!(out, "\nproposed {}:\n", plan.path);
        for line in rendered.lines() {
            let _ = writeln!(out, "  {line}");
        }
    }
    if let Some(command) = &report.apply_command {
        let _ = writeln!(out, "\nRun `{command}` to perform this change.");
    }
    if report.operation == WorkflowOperation::Install && !plan.writes.is_empty() {
        let _ = writeln!(
            out,
            "\nThe job reports pending documents. It blocks a merge only when the repository settings on GitHub make `memoria` a required status check."
        );
    }
    out
}
