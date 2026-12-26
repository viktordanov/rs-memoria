//! Project documentation guidance: visible, advisory, and bound into the
//! reviewed context without deciding byte-based freshness.

use crate::common;

use std::fs;

use common::*;
use memoria_infrastructure::json::Json;

/// The effective guidance digest of one document, from the read-only command.
fn digest(project: &Project, document: &str) -> String {
    let (code, value) = project.json(&["guidance", document]);
    assert_eq!(code, 0, "guidance {document}: {value:?}");
    get_str(&value, &["data", "digest"]).to_string()
}

fn entries(value: &Json) -> Vec<(String, String, String)> {
    let Json::Array(items) = get(value, &["data", "entries"]) else {
        panic!("entries is not an array")
    };
    items
        .iter()
        .map(|entry| {
            (
                get_str(entry, &["kind"]).to_string(),
                get_str(entry, &["source"]).to_string(),
                get_str(entry, &["text"]).to_string(),
            )
        })
        .collect()
}

#[test]
fn init_preview_teaches_strategy_and_writes_nothing() {
    let project = Project::empty_repo();
    project.write("README.md", "# Root\n\nAuthored first.\n");
    project.commit_all("seed");
    let before = project.tree_snapshot();
    let index_before = project.git(&["ls-files", "--stage"]).stdout;
    for format in ["json", "human"] {
        let output = project.run(&["init", "--format", format]);
        assert_eq!(output.status.code(), Some(0), "{format}");
        let text = stdout(&output);
        assert!(
            text.contains("You choose") || text.contains("you choose"),
            "{format}: the author chooses the documentation model"
        );
        assert!(text.contains("memoria.toml"), "{format}");
        assert!(text.contains("memoria.lock"), "{format}");
        assert!(
            text.contains("architecture modules")
                && text.contains("business concepts")
                && text.contains("operational workflows"),
            "{format}: three strategies, none chosen"
        );
        assert!(text.contains("memoria review"), "{format}: next command");
    }
    let (_, preview) = project.json(&["init"]);
    assert!(!get_bool(&preview, &["data", "applied"]));
    assert!(get_bool(&preview, &["data", "root_readme_present"]));
    assert_eq!(project.tree_snapshot(), before, "the preview wrote nothing");
    assert_eq!(project.git(&["ls-files", "--stage"]).stdout, index_before);
}

/// The preview answers "what would this track?" before anything is written.
/// With rules in place it also marks each README that they do not remove.
#[test]
fn init_preview_lists_each_document_with_the_files_it_covers() {
    let project = Project::empty_repo();
    project.write(
        "README.md",
        "# Shop\n\nSee the [API](api/README.md) and the [demo](exp/demo/README.md).\n",
    );
    project.write("api/README.md", "# API\n");
    project.write("exp/demo/README.md", "# Demo\n");
    project.write("notes.md", "# Notes\n");
    for path in [
        "main.rs",
        "api/server.rs",
        "api/routes.rs",
        "exp/demo/run.rs",
    ] {
        project.write(path, "x\n");
    }
    let rows = |project: &Project| -> Vec<(String, u64, bool)> {
        let (code, value) = project.json(&["init"]);
        assert_eq!(code, 0, "{value:?}");
        let Json::Array(items) = get(&value, &["data", "documents"]) else {
            panic!("no documents: {value:?}")
        };
        items
            .iter()
            .map(|item| {
                (
                    get_str(item, &["path"]).to_string(),
                    get_u64(item, &["scope_files"]),
                    get_bool(item, &["outside_rules"]),
                )
            })
            .collect()
    };
    let row = |path: &str, files: u64, outside: bool| (path.to_string(), files, outside);
    assert_eq!(
        rows(&project),
        [
            row("README.md", 2, false),
            row("api/README.md", 2, false),
            row("exp/demo/README.md", 1, false),
        ]
    );
    let text = stdout(&project.run(&["init"]));
    assert!(text.contains("      2  api/README.md\n"), "{text}");
    assert!(!text.contains("your rules"), "{text}");
    assert!(!project.exists("memoria.toml"), "the preview wrote nothing");

    project.write(
        "memoria.toml",
        "version = 3\nignore = [\"**\"]\ninclude = [\"api/**\"]\n",
    );
    assert_eq!(
        rows(&project),
        [
            row("README.md", 0, false),
            row("api/README.md", 2, false),
            row("exp/demo/README.md", 0, true),
        ]
    );
    let text = stdout(&project.run(&["init"]));
    assert!(text.contains("      0  exp/demo/README.md *\n"), "{text}");
    assert!(
        text.contains("  * your rules leave this path out, but every README.md is tracked\n"),
        "{text}"
    );
}

/// The workflow guide shows how to track one guide and nothing else. Its
/// files and its output come from this run.
#[test]
fn the_one_guide_example_matches_a_real_run() {
    let page = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/workflow.md"),
    )
    .unwrap();
    let project = Project::empty_repo();
    for path in ["README.md", "memoria.toml"] {
        project.write(path, format!("{}\n", cookbook_block(&page, "file", path)));
    }
    project.write(
        "src/auth/README.md",
        "# Sign-in\n\nA session ends after 30 minutes. The [page](../web/page.rs) shows the time.\n",
    );
    project.write("src/auth/session.rs", "pub const MINUTES: u32 = 30;\n");
    project.write("src/web/page.rs", "pub fn page() {}\n");
    let config = project.read_string("memoria.toml");
    let (code, init) = project.json(&["init", "--apply"]);
    assert_eq!(code, 0, "{init:?}");
    assert_eq!(project.read_string("memoria.toml"), config);
    assert_eq!(project.pending(), vec!["README.md", "src/auth/README.md"]);
    project.canonical_loop();
    assert_eq!(project.json(&["check"]).0, 0);
    project.commit_all("one guide");

    project.append("src/web/page.rs", "pub fn other() {}\n");
    assert_eq!(project.json(&["check"]).0, 0, "the rest is left out");
    let (_, lint) = project.json(&["lint"]);
    assert!(
        diagnostic_codes(&lint).contains(&"named_file_uncovered".to_string()),
        "{lint:?}"
    );

    project.write("src/auth/session.rs", "pub const MINUTES: u32 = 15;\n");
    assert_eq!(
        cookbook_block(&page, "output", "one-guide-plan"),
        cookbook_run(&project, &["review"])
    );

    // Every README is a document, also outside the rules.
    project.write("src/web/README.md", "# Web\n");
    assert_eq!(
        project.pending(),
        vec!["src/auth/README.md", "src/web/README.md"]
    );
    assert_eq!(project.covered_by("src/web/page.rs"), "");
}

/// `init` proposes; the author decides. The patterns stay a comment in the
/// generated file until somebody removes the `#`, and then they work.
#[test]
fn init_proposes_exclusions_and_agent_instructions_without_applying_them() {
    let project = Project::empty_repo();
    project.write("README.md", "# Shop\n");
    project.write("CHANGELOG.md", "# Changes\n");
    project.write("docs/flow.png", "image\n");
    let block = "\n  Review the documents your change makes pending as part of that change, before you push or hand over.\n  Leave documents that were already pending, and say so.\n";
    for arguments in [vec!["init"], vec!["init", "--apply"]] {
        let text = stdout(&project.run(&arguments));
        assert!(text.contains(block), "{arguments:?}: {text}");
        assert!(
            text.contains("\n  **/CHANGELOG.md  **/*.png  **/*.gif\n"),
            "{arguments:?}: {text}"
        );
    }
    assert!(!project.exists("AGENTS.md"), "init writes no instructions");
    let covered = |path: &str| project.covered_by(path);
    assert_eq!(covered("CHANGELOG.md"), "README.md");
    assert_eq!(covered("docs/flow.png"), "README.md");

    let config = project.read_string("memoria.toml");
    project.write(
        "memoria.toml",
        config
            .replace("\nignore = []\n", "\n")
            .replace("\n# ignore = [", "\nignore = ["),
    );
    for path in ["CHANGELOG.md", "docs/flow.png"] {
        let (code, value) = project.json(&["status", "--explain", path]);
        assert_eq!(code, 0, "{value:?}");
        assert_eq!(
            get_str(&value, &["data", "explanation", "outcome"]),
            "excluded",
            "{path}"
        );
    }
}

/// A project that Memoria cannot list still gets the rest of the preview.
#[test]
fn init_preview_warns_when_git_cannot_list_the_files() {
    let project = Project::empty_repo();
    project.write("README.md", "# Shop\n");
    project.git(&["config", "core.sparseCheckout", "true"]);
    let (code, value) = project.json(&["init"]);
    assert_eq!(code, 0, "{value:?}");
    assert_eq!(get(&value, &["data", "documents"]), &Json::Null);
    assert_eq!(diagnostic_codes(&value), ["git_unsupported"]);
}

#[test]
fn init_apply_requires_authored_root_and_preserves_existing_files() {
    let project = Project::empty_repo();
    project.write("notes.md", "# Notes\n");
    project.commit_all("seed");
    let before = project.tree_snapshot();
    let (code, refused) = project.json(&["init", "--apply"]);
    assert_eq!(code, 1, "{refused:?}");
    assert_eq!(diagnostic_codes(&refused), vec!["root_readme_missing"]);
    assert_eq!(project.tree_snapshot(), before, "apply wrote nothing");
    // With an authored root README, apply creates only the two files.
    project.write("README.md", "# Root\n\nAuthored by the project.\n");
    let (code, applied) = project.json(&["init", "--apply"]);
    assert_eq!(code, 0, "{applied:?}");
    assert_eq!(
        strings(get(&applied, &["data", "created"])),
        vec!["memoria.toml", "memoria.lock"]
    );
    assert_eq!(
        project.read_string("README.md"),
        "# Root\n\nAuthored by the project.\n",
        "apply never writes README prose"
    );
    assert!(!project.exists("README.memoria.toml"), "no sidecar");
    assert!(!project.exists("docs"), "no hierarchy");
    // The generated configuration is generic, with empty guidance.
    let config = project.read_string("memoria.toml");
    assert!(config.contains("version = 3"), "{config}");
    assert!(config.contains("guidance = []"), "{config}");
    assert!(config.contains("guidance_files = []"), "{config}");
    assert!(
        !config.contains("simple-english") && !config.contains("i-have-adhd"),
        "the template imposes no project's writing skills"
    );
    // An existing valid installation produces no changes.
    let after = project.tree_snapshot();
    let (code, again) = project.json(&["init", "--apply"]);
    assert_eq!(code, 0, "{again:?}");
    assert!(strings(get(&again, &["data", "created"])).is_empty());
    assert_eq!(project.tree_snapshot(), after);
}

#[test]
fn legacy_guidance_keys_have_actionable_errors() {
    let project = Project::seed();
    project.baseline();
    for (label, config) in [
        (
            "old version",
            "version = 1\n[documentation]\nguidance = []\n",
        ),
        (
            "instructions",
            "version = 3\n[documentation]\ninstructions = [\"Old key.\"]\n",
        ),
        (
            "instruction_files",
            "version = 3\n[documentation]\ninstruction_files = [\"x.md\"]\n",
        ),
        (
            "mixed",
            "version = 3\n[documentation]\nguidance = [\"New.\"]\ninstructions = [\"Old.\"]\n",
        ),
    ] {
        project.write("memoria.toml", config);
        let (code, value) = project.json(&["status"]);
        assert_eq!(code, 1, "{label}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["configuration_invalid"],
            "{label}"
        );
        let message = memoria_infrastructure::json::to_compact(&value);
        assert!(
            message.contains("documentation.guidance") || message.contains("version 2"),
            "{label}: the error names the replacement: {message}"
        );
        assert!(
            message.contains("docs/releases/0.2.0.md"),
            "{label}: the error names the cutover: {message}"
        );
    }
}

#[test]
fn effective_guidance_preserves_scope_order_and_exact_text() {
    let project = Project::seed();
    project.write(
        "memoria.toml",
        "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\"]\n\n[documentation]\nguidance = [\"Root one.\", \"Root two: keep '#' literal.\"]\nguidance_files = [\".agents/writing.md\", \"docs/extra.md\"]\n",
    );
    project.write("docs/extra.md", "Root file text with caf\u{e9}.\n");
    project.write(
        "src/retrieval/README.memoria.toml",
        "include = [\"fixtures/**\"]\n[documentation]\nguidance = [\"Local one.\"]\nguidance_files = [\"local.md\"]\n",
    );
    project.write("src/retrieval/local.md", "Local file text.\n");
    project.baseline();
    let (code, value) = project.json(&["guidance", "src/retrieval/README.md"]);
    assert_eq!(code, 0, "{value:?}");
    let observed = entries(&value);
    // Root scope first, inline before file, authored order preserved.
    assert_eq!(
        observed,
        vec![
            ("inline".into(), "memoria.toml".into(), "Root one.".into()),
            (
                "inline".into(),
                "memoria.toml".into(),
                "Root two: keep '#' literal.".into()
            ),
            (
                "file".into(),
                ".agents/writing.md".into(),
                "# Writing rules\n\nExplain each part before its details. Prefer plain words.\n"
                    .into()
            ),
            (
                "file".into(),
                "docs/extra.md".into(),
                "Root file text with caf\u{e9}.\n".into()
            ),
            (
                "inline".into(),
                "src/retrieval/README.memoria.toml".into(),
                "Local one.".into()
            ),
            (
                "file".into(),
                "src/retrieval/local.md".into(),
                "Local file text.\n".into()
            ),
        ]
    );
    // A boundary outside the sidecar scope sees only the root entries.
    let (_, root) = project.json(&["guidance", "src/corpus/README.md"]);
    assert_eq!(entries(&root).len(), 4);
    // The scope list names every contributing scope and its command.
    let Json::Array(scopes) = get(&value, &["data", "scopes"]) else {
        panic!()
    };
    assert_eq!(scopes.len(), 2);
    assert!(
        scopes
            .iter()
            .any(|s| get_str(s, &["inspect_command"]) == "memoria guidance README.md")
    );
}

#[test]
fn guidance_is_visible_for_current_and_pending_documents() {
    let project = Project::seed();
    project.baseline();
    // The document is current; `guidance` still works and changes nothing.
    let state = project.state();
    let current = digest(&project, "src/corpus/README.md");
    assert_eq!(current.len(), 16);
    assert_eq!(project.state(), state, "guidance is read-only");
    // A focused review of a current document is still refused.
    let output = project.run(&["review", "src/corpus/README.md", "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        diagnostic_codes(&parse_json(&output.stdout)),
        vec!["review_not_pending"]
    );
    // Status publishes presence and the per-document summary.
    let (_, status) = project.json(&["status"]);
    assert_eq!(
        get(&status, &["data", "guidance", "documents_with_guidance"]),
        &Json::Number(6)
    );
    let doc = project.doc_status("src/corpus/README.md");
    assert!(get_bool(&doc, &["guidance", "present"]));
    assert_eq!(get_str(&doc, &["guidance", "current_digest"]), current);
    // The review plan names the guidance command for each due boundary.
    project.append("src/corpus/types.rs", "// pending\n");
    let plan = project.plan();
    assert!(
        get_str(&plan, &["data", "guidance_first"]).contains("memoria guidance"),
        "the plan tells the reviewer to read guidance first"
    );
    let Json::Array(tasks) = get(&plan, &["data", "tasks"]) else {
        panic!()
    };
    assert!(
        tasks.iter().any(|t| {
            get_str(t, &["guidance_command"]) == "memoria guidance src/corpus/README.md"
        })
    );
    // The default manifest, the full export, and the guidance command all
    // report the same effective digest.
    let (packet, _) = project.review_packet("src/corpus/README.md");
    let value = parse_json(&fs::read(&packet).unwrap());
    assert_eq!(get_str(&value, &["data", "guidance", "digest"]), current);
    let (full, _) = project.review_full("src/corpus/README.md");
    let full = parse_json(&fs::read(&full).unwrap());
    assert_eq!(
        get_str(&full, &["data", "context", "guidance", "digest"]),
        current
    );
    let brief = project.run(&["review", "src/corpus/README.md"]);
    assert!(stdout(&brief).contains("Guidance:"));
    let human = project.run(&["review", "src/corpus/README.md", "--full"]);
    assert!(
        stdout(&human).contains("Project documentation guidance"),
        "the human packet shows guidance before the owned evidence"
    );
    assert!(stdout(&human).contains("Use short sentences."));
}

#[test]
fn guidance_edits_are_advisory_until_explicit_invalidation() {
    let project = Project::seed();
    project.baseline();
    let state = project.state();
    let before = digest(&project, "README.md");
    project.write(
        "memoria.toml",
        project
            .read_string("memoria.toml")
            .replace("\"Use short sentences.\",", "\"Use shorter sentences.\","),
    );
    let after = digest(&project, "README.md");
    assert_ne!(before, after, "the digest tracks the wording");
    // No policy change, no input change, no pending review.
    assert_eq!(
        project.cause_codes("README.md"),
        Vec::<String>::new(),
        "changed guidance never makes a document stale"
    );
    let (code, check) = project.json(&["check"]);
    assert_eq!(code, 0, "check still passes: {check:?}");
    assert_eq!(
        get(&check, &["data", "guidance", "changed_documents"]),
        &Json::Number(6),
        "the advisory count is visible"
    );
    // On request the advisory travels as a hint beside the existing warnings,
    // and `check` still exits 0.
    let (code, check) = project.verbose_json(&["check"]);
    assert_eq!(code, 0);
    assert!(
        diagnostic_codes(&check).contains(&"guidance_changed".to_string()),
        "{:?}",
        diagnostic_codes(&check)
    );
    let Json::Array(diagnostics) = get(&check, &["diagnostics"]) else {
        panic!()
    };
    let advisory = diagnostics
        .iter()
        .find(|d| get_str(d, &["code"]) == "guidance_changed")
        .expect("the advisory diagnostic");
    assert_eq!(get_str(advisory, &["severity"]), "hint");
    assert!(
        diagnostics
            .iter()
            .all(|d| get_str(d, &["severity"]) != "error"),
        "changed guidance never becomes an error"
    );
    let (_, status) = project.json(&["status"]);
    assert_eq!(
        get(&status, &["data", "guidance", "changed_documents"]),
        &Json::Number(6)
    );
    let doc = project.doc_status("README.md");
    assert!(get_bool(&doc, &["guidance", "changed_since_review"]));
    assert_eq!(project.state(), state, "no state was written");
}

#[test]
fn explicit_guidance_invalidation_records_the_reviewed_digest() {
    let project = Project::seed();
    project.baseline();
    project.write(
        "memoria.toml",
        project.read_string("memoria.toml").replace(
            "\"Use short sentences.\",",
            "\"Explain the workflow first.\",",
        ),
    );
    let current = digest(&project, "src/execution/README.md");
    let (code, _) = project.json(&[
        "invalidate",
        "subtree:src/execution",
        "--reason",
        "The workflow explanation has new requirements",
    ]);
    assert_eq!(code, 0);
    project.ack_ok("src/execution/README.md");
    let state = project.inspect_state();
    assert_eq!(
        get_str(
            &state,
            &["reviews", "src/execution/README.md", "guidance_digest"]
        ),
        current,
        "the review stores the guidance its reviewer saw"
    );
    let doc = project.doc_status("src/execution/README.md");
    assert!(!get_bool(&doc, &["guidance", "changed_since_review"]));
    // The covered invalidation is cleared for that document.
    let (_, status) = project.json(&["status"]);
    let Json::Array(open) = get(&status, &["data", "invalidations"]) else {
        panic!()
    };
    assert!(open.iter().all(|i| {
        !strings(get(i, &["pending_existing"])).contains(&"src/execution/README.md".to_string())
    }));
}

#[test]
fn guidance_change_during_ack_is_a_context_conflict() {
    let project = Project::seed();
    project.baseline();
    project.append("src/execution/runner.rs", "// pending\n");
    let (packet, token) = project.review_packet("src/execution/README.md");
    let state = project.state();
    // Guidance changes after the packet was created.
    project.write(
        "memoria.toml",
        project.read_string("memoria.toml").replace(
            "\"Use short sentences.\",",
            "\"Use very short sentences.\",",
        ),
    );
    let (code, value) = project.ack_json(
        "src/execution/README.md",
        &packet,
        &token,
        "no-update",
        NOTE,
    );
    assert_eq!(
        code,
        3,
        "{}",
        memoria_infrastructure::json::to_compact(&value)
    );
    assert_eq!(diagnostic_codes(&value), vec!["guidance_changed"]);
    assert_eq!(project.state(), state, "no review state changed");
    // The document is still pending for its byte change, not for guidance.
    assert_eq!(
        project.cause_codes("src/execution/README.md"),
        vec!["input_changed"]
    );
    // A fresh packet acknowledges.
    let (packet, token) = project.review_packet("src/execution/README.md");
    let output = project.ack(
        "src/execution/README.md",
        &packet,
        &token,
        "no-update",
        NOTE,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

#[test]
fn guidance_limits_and_unsafe_paths_fail_without_omission() {
    let project = Project::seed();
    project.baseline();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("rules.md"), "outside\n").unwrap();
    for (label, entry, code) in [
        ("missing", "\"no-such-file.md\"", "guidance_file_missing"),
        ("escape", "\"../outside.md\"", "guidance_file_invalid"),
        ("state", "\"memoria.lock\"", "guidance_file_invalid"),
        ("configuration", "\"memoria.toml\"", "guidance_file_invalid"),
        ("readme", "\"README.md\"", "guidance_file_invalid"),
        ("git", "\".git/config\"", "guidance_file_invalid"),
    ] {
        project.write(
            "memoria.toml",
            format!(
                "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\"]\n[documentation]\nguidance_files = [{entry}]\n"
            ),
        );
        let (exit, lint) = project.json(&["lint"]);
        assert_eq!(exit, 1, "{label}: {lint:?}");
        assert!(
            diagnostic_codes(&lint).contains(&code.to_string()),
            "{label}: {:?}",
            diagnostic_codes(&lint)
        );
    }
    // A symlinked guidance file is rejected, not followed.
    project.write(
        "memoria.toml",
        "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\"]\n[documentation]\nguidance_files = [\"linked.md\"]\n",
    );
    std::os::unix::fs::symlink(
        outside.path().join("rules.md"),
        project.root.join("linked.md"),
    )
    .unwrap();
    let (exit, lint) = project.json(&["lint"]);
    assert_eq!(exit, 1);
    assert!(diagnostic_codes(&lint).contains(&"guidance_file_invalid".to_string()));
    // Oversized guidance produces an explicit limit error, never silence.
    fs::remove_file(project.root.join("linked.md")).unwrap();
    project.write("huge.md", "x".repeat(33 * 1024 * 1024));
    project.write(
        "memoria.toml",
        "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\", \"huge.md\"]\n[documentation]\nguidance_files = [\"huge.md\"]\n",
    );
    project.append("src/execution/runner.rs", "// pending\n");
    // A full export transports every guidance byte, so the decoded budget
    // refuses it, and the refusal carries counts rather than the text.
    let output = project.run(&[
        "review",
        "src/execution/README.md",
        "--full",
        "--format",
        "json",
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert_eq!(
        diagnostic_codes(&parse_json(&output.stdout)),
        vec!["packet_too_large"],
        "the full export budget counts every guidance byte"
    );
    assert!(
        !stdout(&output).contains("xxxxxxxxxx"),
        "the refusal never carries the guidance text"
    );
    // The default manifest transports no guidance prose at all, so it still
    // states the requirements and names the oversized source to read.
    let output = project.run(&["review", "src/execution/README.md", "--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    let value = parse_json(&output.stdout);
    assert!(
        !stdout(&output).contains("xxxxxxxxxx"),
        "a manifest never carries authored guidance text"
    );
    let Json::Array(references) = get(&value, &["data", "guidance", "references"]) else {
        panic!()
    };
    assert!(
        references
            .iter()
            .any(|entry| get_str(entry, &["source"]) == "huge.md"),
        "{references:?}"
    );
}

#[test]
fn guidance_role_changes_preserve_real_selection_diffs() {
    let project = Project::seed();
    project.write("src/corpus/notes.md", "Notes about the corpus.\n");
    project.baseline();
    let before = digest(&project, "src/corpus/README.md");
    // Designating a previously selected file as guidance is a real manifest
    // change for its owner.
    project.write(
        "memoria.toml",
        "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\"]\n[documentation]\nguidance = [\"Use short sentences.\"]\nguidance_files = [\".agents/writing.md\", \"src/corpus/notes.md\"]\n",
    );
    assert_eq!(
        project.cause_codes("src/corpus/README.md"),
        vec!["input_changed"],
        "the file left the owner's selected inputs"
    );
    assert_ne!(before, digest(&project, "src/corpus/README.md"));
    let (packet, _) = project.review_packet("src/corpus/README.md");
    let value = parse_json(&fs::read(&packet).unwrap());
    let Json::Array(changes) = get(&value, &["data", "changes"]) else {
        panic!()
    };
    assert!(
        changes
            .iter()
            .any(|c| get_str(c, &["identity"]) == "src/corpus/notes.md"
                && get_str(c, &["change"]) == "removed"),
        "{changes:?}"
    );
    // Editing an already-designated guidance file is advisory only.
    project.ack_ok("src/corpus/README.md");
    let state = project.state();
    project.write("src/corpus/notes.md", "Different notes about the corpus.\n");
    assert_eq!(
        project.cause_codes("src/corpus/README.md"),
        Vec::<String>::new(),
        "guidance text edits never stale a document"
    );
    assert_eq!(project.json(&["check"]).0, 0);
    assert_eq!(project.state(), state);
}

#[test]
fn guidance_never_hides_a_missing_or_invalid_guidance_file() {
    // A guidance file that contributes no entry must never look like
    // "this boundary has no guidance". The dedicated command reports the
    // same error that `status` reports, for a present document too.
    for (label, entry, code) in [
        ("missing", "\"missing.md\"", "guidance_file_missing"),
        ("escape", "\"../outside.md\"", "guidance_file_invalid"),
        ("readme", "\"README.md\"", "guidance_file_invalid"),
    ] {
        let project = Project::seed();
        project.baseline();
        project.write(
            "memoria.toml",
            format!(
                "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\"]\n[documentation]\nguidance = [\"Root rule.\"]\nguidance_files = [{entry}]\n"
            ),
        );
        // `status` already reports it.
        let (status_code, status) = project.json(&["status"]);
        assert_eq!(status_code, 1, "{label}: {status:?}");
        assert!(
            diagnostic_codes(&status).contains(&code.to_string()),
            "{label}: {:?}",
            diagnostic_codes(&status)
        );
        // The dedicated command must agree, with and without a path.
        for args in [vec!["guidance"], vec!["guidance", "README.md"]] {
            let (exit, value) = project.json(&args);
            assert_eq!(exit, 1, "{label} {args:?}: {value:?}");
            assert!(
                diagnostic_codes(&value).contains(&code.to_string()),
                "{label} {args:?}: {:?}",
                diagnostic_codes(&value)
            );
            assert!(
                !get_bool(&value, &["ok"]),
                "{label} {args:?}: a hidden error must not report success"
            );
        }
    }
    // A symlinked guidance file is refused rather than followed.
    let project = Project::seed();
    project.baseline();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("rules.md"), "outside\n").unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("rules.md"),
        project.root.join("linked.md"),
    )
    .unwrap();
    project.write(
        "memoria.toml",
        "version = 3\nignore = [\"**/generated/**\", \"**/fixtures/**\"]\n[documentation]\nguidance_files = [\"linked.md\"]\n",
    );
    let (exit, value) = project.json(&["guidance", "README.md"]);
    assert_eq!(exit, 1, "{value:?}");
    assert!(diagnostic_codes(&value).contains(&"guidance_file_invalid".to_string()));
    // A valid project still reports guidance with exit 0.
    let clean = Project::seed();
    clean.baseline();
    let (exit, value) = clean.json(&["guidance", "README.md"]);
    assert_eq!(exit, 0, "{value:?}");
    assert!(get_bool(&value, &["ok"]));
    assert!(!strings(get(&value, &["data", "sources"])).is_empty());
}

/// The `(kind, source)` pairs of a document's effective guidance.
fn layers(project: &Project, document: &str) -> Vec<(String, String)> {
    let (code, value) = project.json(&["guidance", document]);
    assert_eq!(code, 0, "guidance {document}: {value:?}");
    entries(&value)
        .into_iter()
        .map(|(kind, source, _)| (kind, source))
        .collect()
}

/// The documents of every group in `guidance --changed`.
fn changed_documents(project: &Project) -> Vec<String> {
    let (code, value) = project.json(&["guidance", "--changed"]);
    assert_eq!(code, 0, "{value:?}");
    let Json::Array(groups) = get(&value, &["data", "groups"]) else {
        panic!("groups is not an array")
    };
    let mut documents: Vec<String> = groups
        .iter()
        .flat_map(|group| strings(get(group, &["documents"])))
        .collect();
    documents.sort();
    documents
}

#[test]
fn section_guides_follow_project_guidance_sorted_by_path() {
    let project = Project::agent_instructions();
    assert_eq!(
        layers(&project, "AGENTS.md"),
        vec![
            ("inline".to_string(), "memoria.toml".to_string()),
            (
                "section".to_string(),
                "docs/templates/agent-commands.md".to_string()
            ),
            (
                "section".to_string(),
                "docs/templates/agent-rules.md".to_string()
            ),
        ]
    );
    // A document that names no guide keeps only its project guidance.
    for document in ["README.md", "src/README.md"] {
        assert_eq!(
            layers(&project, document),
            vec![("inline".to_string(), "memoria.toml".to_string())],
            "{document}"
        );
    }
    // Section entries carry the root scope, the exact text, and the sections
    // that name them; project entries carry no `sections`.
    let (_, value) = project.json(&["guidance", "AGENTS.md"]);
    let Json::Array(items) = get(&value, &["data", "entries"]) else {
        panic!()
    };
    assert!(!has_key(&items[0], "sections"));
    assert_eq!(get_str(&items[1], &["scope"]), "");
    assert_eq!(
        get_str(&items[1], &["text"]),
        project.read_string("docs/templates/agent-commands.md")
    );
    let Json::Array(sections) = get(&items[1], &["sections"]) else {
        panic!()
    };
    assert_eq!(sections.len(), 1);
    assert_eq!(get_str(&sections[0], &["id"]), "commands");
    assert_eq!(get_str(&sections[0], &["heading"]), "Commands");
    assert_eq!(numbers(get(&sections[0], &["lines"])), vec![7, 10]);
}

#[test]
fn a_document_without_section_guides_keeps_its_digest() {
    // The digest of a document that names no guide is the 0.8 digest: the
    // registration alone changes nothing.
    let project = Project::agent_instructions();
    let before = digest(&project, "README.md");
    let src_before = digest(&project, "src/README.md");
    let config = project.read_string("memoria.toml");
    let unregistered = config.replace(
        "section_guidance_files = [\n    \"docs/templates/agent-commands.md\",\n    \"docs/templates/agent-rules.md\",\n]\n",
        "",
    );
    assert_ne!(unregistered, config);
    project.write("memoria.toml", unregistered);
    // Remove the references too, so the project is a 0.8 project again.
    for file in ["AGENTS.md", "CLAUDE.md"] {
        let text = project
            .read_string(file)
            .replace(" guidance=\"docs/templates/agent-commands.md\"", "")
            .replace(
                "<!-- memoria:section id=\"boundaries\" guidance=\"docs/templates/agent-rules.md\" -->\n",
                "",
            )
            .replace("## Boundaries", "Boundaries:")
            .replacen("<!-- /memoria:section -->\n", "", 2)
            + "<!-- /memoria:section -->\n";
        project.write(file, text);
    }
    assert_eq!(digest(&project, "README.md"), before);
    assert_eq!(digest(&project, "src/README.md"), src_before);
}

#[test]
fn a_guide_edit_is_advisory_for_its_consumers_only() {
    let project = Project::agent_instructions();
    project.append(
        "docs/templates/agent-commands.md",
        "Name the tool that each command needs.\n",
    );
    assert_eq!(changed_documents(&project), vec!["AGENTS.md", "CLAUDE.md"]);
    assert!(project.pending().is_empty(), "nothing becomes pending");
    let (code, value) = project.json(&["check"]);
    assert_eq!(code, 0, "{value:?}");
    // The group's sources name the guide.
    let (_, value) = project.json(&["guidance", "--changed"]);
    let Json::Array(groups) = get(&value, &["data", "groups"]) else {
        panic!()
    };
    assert!(
        strings(get(&groups[0], &["sources"]))
            .contains(&"docs/templates/agent-commands.md".to_string())
    );
    // A project guidance edit, by contrast, reaches every document.
    project.write(
        "memoria.toml",
        project
            .read_string("memoria.toml")
            .replace("Use short sentences", "Use very short sentences"),
    );
    assert_eq!(
        changed_documents(&project),
        vec!["AGENTS.md", "CLAUDE.md", "README.md", "src/README.md"]
    );
}

#[test]
fn swapping_the_bytes_of_two_guides_changes_the_digest() {
    let project = Project::agent_instructions();
    let before = digest(&project, "AGENTS.md");
    let commands = project.read_string("docs/templates/agent-commands.md");
    let rules = project.read_string("docs/templates/agent-rules.md");
    project.write("docs/templates/agent-commands.md", &rules);
    project.write("docs/templates/agent-rules.md", &commands);
    assert_ne!(digest(&project, "AGENTS.md"), before);
    assert_eq!(changed_documents(&project), vec!["AGENTS.md", "CLAUDE.md"]);
}

#[test]
fn guidance_views_label_the_layers_and_state_the_authority_rule() {
    let project = Project::agent_instructions();
    let output = project.run(&["guidance", "AGENTS.md"]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(
        text.contains("\nProject guidance, in applied order. It applies to the whole document:\n"),
        "{text}"
    );
    assert!(text.contains("\nSection guides:\n"), "{text}");
    assert!(
        text.contains("  [section docs/templates/agent-commands.md] commands (lines 7-10)\n"),
        "{text}"
    );
    assert!(
        text.contains("  [section docs/templates/agent-rules.md] boundaries (lines 14-17)\n"),
        "{text}"
    );
    let rule = "Project guidance applies to the whole document. A section guide adds to it for the sections that name it. If they conflict, follow project guidance and report the conflict.";
    assert_eq!(text.matches(rule).count(), 1, "{text}");
    // A document without guides keeps the 0.8 view and no authority rule.
    let text = stdout(&project.run(&["guidance", "src/README.md"]));
    assert!(
        text.contains("\nEffective guidance, in applied order:\n"),
        "{text}"
    );
    assert!(!text.contains(rule), "{text}");
    assert!(!text.contains("Section guides"), "{text}");
    // The rule appears in guidance views only, never in a review.
    project.append("justfile", "\nlint:\n    cargo clippy\n");
    let text = stdout(&project.run(&["review", "AGENTS.md"]));
    assert!(!text.contains(rule), "{text}");
}

#[test]
fn guidance_without_a_document_summarizes_every_registered_guide() {
    let project = Project::agent_instructions();
    let (code, value) = project.json(&["guidance"]);
    assert_eq!(code, 0, "{value:?}");
    let Json::Array(guides) = get(&value, &["data", "section_guides"]) else {
        panic!("section_guides is not an array")
    };
    let summary: Vec<(String, u64, u64)> = guides
        .iter()
        .map(|g| {
            (
                get_str(g, &["source"]).to_string(),
                get_u64(g, &["documents"]),
                get_u64(g, &["sections"]),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("docs/templates/agent-commands.md".to_string(), 2, 2),
            ("docs/templates/agent-rules.md".to_string(), 2, 2),
        ]
    );
    let text = stdout(&project.run(&["guidance"]));
    assert!(
        text.contains("  docs/templates/agent-commands.md: 2 documents, 2 sections\n"),
        "{text}"
    );
    // A named document has no summary.
    let (_, value) = project.json(&["guidance", "README.md"]);
    assert!(!has_key(get(&value, &["data"]), "section_guides"));
    // A project without registrations has no summary key at all.
    let plain = Project::seed();
    let (_, value) = plain.json(&["guidance"]);
    assert!(!has_key(get(&value, &["data"]), "section_guides"));
}

#[test]
fn registering_a_guide_makes_no_document_pending() {
    let project = Project::agent_instructions();
    project.write(
        "docs/templates/release-notes.md",
        "# Release notes\n\nKeep it short.\n",
    );
    project.commit_all("an ordinary source");
    // The new file is a source of every root document.
    let pending = project.pending();
    assert_eq!(pending, vec!["AGENTS.md", "CLAUDE.md", "README.md"]);
    project.canonical_loop();
    project.commit_all("reviewed");
    // Registering the former source makes only its covering documents
    // pending: a source left their scope. No policy change occurs.
    project.write(
        "memoria.toml",
        project.read_string("memoria.toml").replace(
            "    \"docs/templates/agent-rules.md\",\n",
            "    \"docs/templates/agent-rules.md\",\n    \"docs/templates/release-notes.md\",\n",
        ),
    );
    assert_eq!(
        project.pending(),
        vec!["AGENTS.md", "CLAUDE.md", "README.md"]
    );
    for document in ["AGENTS.md", "README.md"] {
        let fallbacks = project.fallbacks(document);
        assert!(
            fallbacks.contains(&(
                "path_set_changed".to_string(),
                "docs/templates/release-notes.md".to_string()
            )),
            "{document}: {fallbacks:?}"
        );
        assert!(
            !fallbacks.iter().any(|(code, _)| code == "policy_changed"),
            "{document}: {fallbacks:?}"
        );
    }
    assert!(project.pending().iter().all(|d| d != "src/README.md"));
    project.canonical_loop();
    // A registration for a brand-new file makes nothing pending.
    project.write("docs/templates/new-guide.md", "# New guide\n");
    project.write(
        "memoria.toml",
        project.read_string("memoria.toml").replace(
            "    \"docs/templates/release-notes.md\",\n",
            "    \"docs/templates/release-notes.md\",\n    \"docs/templates/new-guide.md\",\n",
        ),
    );
    assert!(project.pending().is_empty(), "{:?}", project.pending());
    // It is unused, which only lint reports.
    assert_eq!(project.lint_diagnostics("section_guidance_unused").len(), 2);
}

#[test]
fn the_agent_instructions_cookbook_matches_a_real_run() {
    let cookbook = fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/cookbooks/agent-instructions/README.md"),
    )
    .unwrap_or_default();
    let print = std::env::var_os("MEMORIA_PRINT_COOKBOOK").is_some();
    let mut captured: Vec<(&str, String)> = Vec::new();
    let project = Project::agent_instructions();

    // The files the cookbook shows are the fixture files.
    for path in [
        "memoria.toml",
        "AGENTS.md",
        "docs/templates/agent-commands.md",
        "docs/templates/agent-rules.md",
        "justfile",
    ] {
        if !print {
            assert_eq!(
                format!("{}\n", cookbook_block(&cookbook, "file", path)),
                project.read_string(path),
                "{path}"
            );
        }
    }

    // Scenario 1: a command changes.
    project.write(
        "justfile",
        project
            .read_string("justfile")
            .replace("    cargo test", "    cargo nextest run"),
    );
    captured.push(("plan", cookbook_run(&project, &["review"])));
    assert_eq!(
        project.pending(),
        vec!["AGENTS.md", "CLAUDE.md", "README.md"]
    );
    captured.push((
        "review-agents",
        cookbook_run(&project, &["review", "AGENTS.md"]),
    ));
    captured.push((
        "guidance-agents",
        cookbook_run(&project, &["guidance", "AGENTS.md"]),
    ));
    let edit = |file: &str| {
        project.write(
            file,
            project.read_string(file).replace(
                "It runs `cargo test`, and it succeeds when every test passes.",
                "It runs `cargo nextest run`, and it succeeds when every test passes. It needs `cargo-nextest`.",
            ),
        );
    };
    edit("AGENTS.md");
    let note =
        "The test command is now cargo nextest run, and the section names the cargo-nextest tool.";
    let (review, ack) = cookbook_review_and_ack(&project, "AGENTS.md", note);
    captured.push(("final-agents", review));
    captured.push(("ack-agents", ack));
    edit("CLAUDE.md");
    let (review, ack) = cookbook_review_and_ack(&project, "CLAUDE.md", note);
    captured.push(("final-claude", review));
    captured.push(("ack-claude", ack));
    // README.md mentions no command, so its prose stays correct.
    project.ack_ok("README.md");
    assert!(project.pending().is_empty());
    project.commit_all("nextest");

    // Scenario 2: only a guide changes.
    project.append(
        "docs/templates/agent-commands.md",
        "Name the tool that a command needs when the project does not install it.\n",
    );
    captured.push((
        "changed-guide",
        cookbook_run(&project, &["guidance", "--changed"]),
    ));
    captured.push(("plan-after-guide", cookbook_run(&project, &["review"])));
    assert!(project.pending().is_empty());
    let config = project.read_string("memoria.toml");
    project.write(
        "memoria.toml",
        config.replace(
            "Use short sentences,",
            "Use short sentences and plain words,",
        ),
    );
    captured.push((
        "changed-global",
        cookbook_run(&project, &["guidance", "--changed"]),
    ));
    project.write("memoria.toml", &config);
    captured.push((
        "invalidate-agents",
        cookbook_run(
            &project,
            &[
                "invalidate",
                "doc:AGENTS.md",
                "--reason",
                "The command guide now asks for the tool that a command needs.",
            ],
        ),
    ));
    assert_eq!(project.pending(), vec!["AGENTS.md"]);
    project.ack_ok("AGENTS.md");
    project.commit_all("guide");

    // Scenario 3: a guide path that is not registered.
    let agents = project.read_string("AGENTS.md");
    project.write(
        "AGENTS.md",
        agents.replace(
            "docs/templates/agent-rules.md",
            "docs/templates/agent-rule.md",
        ),
    );
    captured.push(("broken", cookbook_run(&project, &["lint"])));
    project.write("AGENTS.md", &agents);
    captured.push(("fixed", cookbook_run(&project, &["lint"])));

    for (key, text) in &captured {
        if print {
            println!("<<<{key}\n{text}\n>>>");
        } else {
            assert_eq!(&cookbook_block(&cookbook, "output", key), text, "{key}");
        }
    }
}
