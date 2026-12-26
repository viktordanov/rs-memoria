//! Default human output carries results, failures, and the next action.
//!
//! Advisory hints and progress notes print only on request, in human output
//! and in JSON. Each case checks stdout and stderr together.

use crate::common;

use common::*;
use memoria_infrastructure::json::Json;

/// Root links `a/` (a normal link with no import: a `missing_import_hint`)
/// and an ordinary Markdown file in `notes/` (a `handoff_not_applied` hint).
/// `a/` has its own README with a source file.
fn hinted() -> Project {
    let project = Project::empty_repo();
    project.write(
        "README.md",
        "# Root\n\nSee [A](a/README.md) and [the notes](notes/plan.md).\n",
    );
    project.write("notes/plan.md", "# Plan\n\nOrdinary notes.\n");
    project.write("a/README.md", "# A\n\nA owns its source.\n");
    project.write("a/lib.rs", "fn a() {}\n");
    project.commit_all("fixture");
    project.baseline();
    project.commit_all("baseline");
    project
}

fn hint_codes(value: &Json) -> Vec<String> {
    match get(value, &["diagnostics"]) {
        Json::Array(items) => items
            .iter()
            .filter(|d| get_str(d, &["severity"]) == "hint")
            .map(|d| get_str(d, &["code"]).to_string())
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn routine_commands_print_no_hints_by_default() {
    let project = hinted();
    for args in [
        vec!["review"],
        vec!["status"],
        vec!["status", "--summary"],
        vec!["check"],
        vec!["graph"],
        vec!["guidance"],
        vec!["render", "--dry-run"],
    ] {
        let output = project.run(&args);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert_eq!(stderr(&output), "", "{args:?}");
        assert!(!stdout(&output).is_empty(), "{args:?}");
        // The machine output follows the same rule.
        let (_, value) = project.json(&args);
        assert_eq!(hint_codes(&value), Vec::<String>::new(), "{args:?}");
        let (_, value) = project.verbose_json(&args);
        let hints = hint_codes(&value);
        assert!(
            hints.contains(&"missing_import_hint".to_string()),
            "{args:?}"
        );
        assert!(
            hints.contains(&"handoff_not_applied".to_string()),
            "{args:?}"
        );
    }
}

#[test]
fn verbose_restores_hints_in_human_output() {
    let project = hinted();
    let output = project.run(&["review", "--verbose"]);
    let err = stderr(&output);
    assert!(err.contains("hint [missing_import_hint]"), "{err}");
    assert!(err.contains("hint [handoff_not_applied]"), "{err}");
}

#[test]
fn lint_reports_hints_because_that_is_its_purpose() {
    let project = hinted();
    let output = project.run(&["lint"]);
    assert_eq!(output.status.code(), Some(0));
    let err = stderr(&output);
    assert!(err.contains("hint [missing_import_hint]"), "{err}");
    assert!(err.contains("hint [handoff_not_applied]"), "{err}");
}

#[test]
fn document_reviews_and_explanations_print_no_link_advice() {
    let project = hinted();
    // A current explanation: the root's own links carry optional advice.
    let current = project.run(&["explain", "README.md"]);
    assert_eq!(current.status.code(), Some(0));
    assert_eq!(stderr(&current), "");
    assert!(stdout(&current).contains("no review needed"));
    // A pending review for a reason unrelated to the links.
    project.run(&[
        "invalidate",
        "doc:README.md",
        "--reason",
        "Review the root after a decision.",
    ]);
    let pending = project.run(&["review", "README.md"]);
    assert_eq!(pending.status.code(), Some(0), "{}", stderr(&pending));
    assert_eq!(stderr(&pending), "");
    assert!(stdout(&pending).starts_with("Review README.md"));
    // The advice stays available on request.
    for args in [
        vec!["explain", "README.md", "--verbose"],
        vec!["review", "README.md", "--verbose"],
        vec!["lint"],
    ] {
        let err = stderr(&project.run(&args));
        assert!(
            err.contains("hint [missing_import_hint]"),
            "{args:?}: {err}"
        );
        assert!(
            err.contains("hint [handoff_not_applied]"),
            "{args:?}: {err}"
        );
    }
    for args in [vec!["explain", "README.md"], vec!["review", "README.md"]] {
        let (_, value) = project.verbose_json(&args);
        let hints = hint_codes(&value);
        assert!(
            hints.contains(&"missing_import_hint".to_string()),
            "{args:?}"
        );
        assert!(
            hints.contains(&"handoff_not_applied".to_string()),
            "{args:?}"
        );
    }
}

/// `c/README.md` imports `b/README.md#summary`. Both are reviewed and current.
fn provider_consumer() -> Project {
    let project = Project::empty_repo();
    project.write(
        "README.md",
        "# Root\n\nSee [B](b/README.md) and [C](c/README.md).\n",
    );
    project.write(
        "b/README.md",
        "# B\n\n<!-- memoria:export id=\"summary\" -->\nB summary one.\n<!-- /memoria:export -->\n",
    );
    project.write(
        "c/README.md",
        "# C\n\n<!-- memoria:import src=\"../b/README.md#summary\" -->\n<!-- /memoria:import -->\n",
    );
    project.commit_all("fixture");
    project.baseline();
    project.commit_all("baseline");
    project
}

/// The render-first next step of `explain c/README.md`.
const RENDER_NEXT: &str = "Next: memoria render c/README.md. Then run memoria explain c/README.md again, because the render can leave it current.";

#[test]
fn explain_names_render_before_review_for_an_outdated_import() {
    let project = provider_consumer();
    let text = project.read_string("b/README.md").replace("one", "two");
    project.write("b/README.md", text);

    // The consumer waits for its provider first.
    let waiting = project.run(&["explain", "c/README.md"]);
    assert_eq!(waiting.status.code(), Some(0));
    assert!(
        stdout(&waiting).contains("Next: review b/README.md first"),
        "{}",
        stdout(&waiting)
    );
    let (code, refused) = project.json(&["review", "c/README.md"]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&refused), vec!["dependencies_pending"]);

    // After the provider's acknowledgement, the import must be rendered.
    project.ack_ok("b/README.md");
    let outdated = project.run(&["explain", "c/README.md"]);
    assert_eq!(outdated.status.code(), Some(0));
    let view = stdout(&outdated);
    assert!(view.contains(RENDER_NEXT), "{view}");
    assert!(!view.contains("memoria review"), "{view}");
    assert!(stderr(&outdated).contains("warning [imports_outdated]"));
    let (code, refused) = project.json(&["review", "c/README.md"]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&refused), vec!["imports_outdated"]);
    let (_, plan) = project.json(&["review"]);
    assert_eq!(get_str(&plan, &["data", "next_action", "kind"]), "render");

    // After render, the review proceeds and the explanation says so.
    assert_eq!(
        project.run(&["render", "c/README.md"]).status.code(),
        Some(0)
    );
    let ready = stdout(&project.run(&["explain", "c/README.md"]));
    assert!(
        ready.contains("Next: memoria review c/README.md\n"),
        "{ready}"
    );
    project.ack_ok("c/README.md");
    let (code, _) = project.json(&["check"]);
    assert_eq!(code, 0);
}

#[test]
fn mutations_print_progress_only_on_request() {
    let project = hinted();
    let quiet = project.run(&[
        "invalidate",
        "doc:a/README.md",
        "--reason",
        "Check the quiet mutation output.",
    ]);
    assert_eq!(quiet.status.code(), Some(0));
    assert_eq!(stderr(&quiet), "");
    assert!(stdout(&quiet).contains("pending  a/README.md"));
    let (packet, _) = project.review_packet("a/README.md");
    let verbose = project.run(&[
        "ack",
        "a/README.md",
        "--packet",
        packet.to_str().unwrap(),
        "--reviewer",
        "fixture",
        "--result",
        "no-update",
        "--note",
        "The folder text still matches its source.",
        "--verbose",
    ]);
    assert_eq!(verbose.status.code(), Some(0));
    assert!(stderr(&verbose).contains("memoria: ack: a/README.md"));
    assert!(stdout(&verbose).starts_with("Recorded a/README.md"));
}

#[test]
fn failures_stay_visible_without_verbose() {
    let project = hinted();
    project.append("a/lib.rs", "// change\n");
    let output = project.run(&["check"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
    let out = stdout(&output);
    assert!(out.starts_with("FAILED: "), "{out}");
    assert!(
        out.contains("a/README.md · input changed: a/lib.rs"),
        "{out}"
    );
}

#[test]
fn a_failing_check_names_each_document_once_and_ends_with_the_next_command() {
    let project = provider_consumer();
    project.write("b/lib.rs", "// new source\n");
    project.write("c/lib.rs", "// new source\n");
    let output = project.run(&["check"]);
    assert_eq!(output.status.code(), Some(1));
    let shown = format!("{}{}", stderr(&output), stdout(&output));
    let pending = project.pending();
    assert!(pending.len() >= 2, "{pending:?}");
    for document in &pending {
        let line = format!("  {document} · ");
        assert_eq!(shown.matches(&line).count(), 1, "{document}: {shown}");
    }
    assert!(!shown.contains("before_hash"), "{shown}");
    let (kind, document) = project.next_action().unwrap();
    assert_eq!(
        shown.lines().last().unwrap(),
        format!("Next: memoria {kind} {document}")
    );
    let (_, value) = project.json(&["check"]);
    assert_eq!(
        get_str(&value, &["data", "next_action", "document"]),
        document
    );
}

#[test]
fn a_passing_check_says_when_the_lock_is_not_committed() {
    let project = hinted();
    let line = "memoria.lock is not committed";
    assert!(!stdout(&project.run(&["check"])).contains(line));
    project.append("a/lib.rs", "// change\n");
    project.commit_all("a change without its review");
    project.ack_ok("a/README.md");
    let output = project.run(&["check"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains(line), "{}", stdout(&output));
    project.commit_all("the review");
    assert!(!stdout(&project.run(&["check"])).contains(line));
}

#[test]
fn the_review_view_shows_bounded_hunks_and_details_shows_them_whole() {
    let project = hinted();
    let lines: String = (0..120).map(|i| format!("// line {i}\n")).collect();
    project.append("a/lib.rs", &lines);
    let view = stdout(&project.run(&["review", "a/README.md"]));
    assert!(view.contains("@@"), "{view}");
    assert!(view.contains("+// line 0"), "{view}");
    assert!(!view.contains("+// line 119"), "{view}");
    assert!(view.contains("more hunk lines"), "{view}");
    assert!(view.contains("Complete hunks: memoria review a/README.md --details"));
    let details = stdout(&project.run(&["review", "a/README.md", "--details"]));
    assert!(details.contains("+// line 119"), "{details}");
    assert!(!details.contains("more hunk lines"), "{details}");
}

#[test]
fn explain_never_suggests_a_review_for_a_current_document() {
    let project = hinted();
    let view = stdout(&project.run(&["explain", "a/README.md"]));
    assert!(
        view.starts_with("Freshness: a/README.md — current\n"),
        "{view}"
    );
    assert!(view.contains("no review needed"), "{view}");
    assert!(!view.contains("memoria review"), "{view}");
    project.append("a/lib.rs", "// change\n");
    let view = stdout(&project.run(&["explain", "a/README.md"]));
    assert!(view.contains("+// change"), "{view}");
    assert!(view.contains("Next: memoria review a/README.md"), "{view}");
}

#[test]
fn a_guidance_change_is_one_assessment_item() {
    let project = hinted();
    let empty = project.run(&["guidance", "--changed"]);
    assert_eq!(empty.status.code(), Some(0));
    assert_eq!(
        stdout(&empty),
        "No reviewed document has changed guidance.\n"
    );
    let (_, plan) = project.json(&["review"]);
    assert_eq!(get(&plan, &["data", "guidance_assessment"]), &Json::Null);

    let config = project
        .read_string("memoria.toml")
        .replace("guidance = []", "guidance = [\"Write for operators.\"]");
    project.write("memoria.toml", config);
    let before = project.state();

    let (code, plan) = project.json(&["review"]);
    assert_eq!(code, 0);
    assert_eq!(
        get_u64(&plan, &["data", "guidance_assessment", "changed_documents"]),
        2
    );
    let human = project.run(&["review"]);
    assert!(stdout(&human).contains(
        "Guidance changed since review for 2 documents. Assess it: memoria guidance --changed"
    ));

    let (code, assessment) = project.json(&["guidance", "--changed"]);
    assert_eq!(code, 0);
    assert_eq!(
        get_str(&assessment, &["data", "kind"]),
        "guidance_assessment"
    );
    let Json::Array(groups) = get(&assessment, &["data", "groups"]) else {
        panic!()
    };
    assert_eq!(groups.len(), 1);
    assert_eq!(
        strings(get(&groups[0], &["documents"])),
        vec!["README.md", "a/README.md"]
    );
    let view = stdout(&project.run(&["guidance", "--changed"]));
    assert!(view.contains("memoria invalidate doc:<DOCUMENT>"), "{view}");
    assert!(view.contains("Do not acknowledge them"), "{view}");

    // check passes, counts the change in JSON, and prints no hint by default.
    let (code, check) = project.json(&["check"]);
    assert_eq!(code, 0);
    assert_eq!(
        get_u64(&check, &["data", "guidance", "changed_documents"]),
        2
    );
    let (_, check) = project.verbose_json(&["check"]);
    assert!(hint_codes(&check).contains(&"guidance_changed".to_string()));
    assert_eq!(stderr(&project.run(&["check"])), "");

    // The assessment wrote nothing and no document became pending.
    assert_eq!(project.state(), before);
    assert_eq!(
        get_str(&project.doc_status("a/README.md"), &["status"]),
        "current"
    );

    let usage = project.run(&["guidance", "README.md", "--changed"]);
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn a_render_that_restores_a_reviewed_import_leaves_the_consumer_current() {
    let project = provider_consumer();
    let original = project.read_string("b/README.md");
    // The provider changes its export, is acknowledged, and the consumer renders.
    project.write("b/README.md", original.replace("one", "two"));
    project.ack_ok("b/README.md");
    assert_eq!(
        project.run(&["render", "c/README.md"]).status.code(),
        Some(0)
    );
    // The provider restores its earlier export and is acknowledged again.
    project.write("b/README.md", original.clone());
    project.ack_ok("b/README.md");

    // The consumer's import is outdated: render first, no predicted review.
    let before = project.run(&["explain", "c/README.md"]);
    assert_eq!(before.status.code(), Some(0));
    let view = stdout(&before);
    assert!(view.contains(RENDER_NEXT), "{view}");
    assert!(!view.contains("memoria review"), "{view}");
    assert!(stderr(&before).contains("warning [imports_outdated]"));
    let (_, plan) = project.json(&["review"]);
    assert_eq!(get_str(&plan, &["data", "next_action", "kind"]), "render");

    // The render restores the reviewed bytes, so nothing remains to review.
    assert_eq!(
        project.run(&["render", "c/README.md"]).status.code(),
        Some(0)
    );
    let after = project.run(&["explain", "c/README.md"]);
    assert_eq!(after.status.code(), Some(0));
    assert_eq!(stderr(&after), "");
    let view = stdout(&after);
    assert!(
        view.starts_with("Freshness: c/README.md — current\n"),
        "{view}"
    );
    assert!(view.contains("no review needed"), "{view}");
    let (code, plan) = project.json(&["review"]);
    assert_eq!(code, 0);
    assert_eq!(get(&plan, &["data", "next_action"]), &Json::Null);
    assert_eq!(get(&plan, &["data", "tasks"]), &Json::Array(vec![]));
    // The current document is still refused for review, and check passes.
    let (code, refused) = project.json(&["review", "c/README.md"]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&refused), vec!["review_not_pending"]);
    let (code, _) = project.json(&["check"]);
    assert_eq!(code, 0);
}

#[test]
fn section_guides_add_one_suffix_and_change_only_the_guidance_line() {
    let project = Project::agent_instructions();
    // CLAUDE.md maps the same commands section without its guide.
    project.write(
        "CLAUDE.md",
        project
            .read_string("CLAUDE.md")
            .replace(" guidance=\"docs/templates/agent-commands.md\"", ""),
    );
    project.canonical_loop();
    project.commit_all("CLAUDE.md maps commands without a guide");
    project.append("justfile", "\nlint:\n    cargo clippy\n");

    let agents = stdout(&project.run(&["review", "AGENTS.md"]));
    assert!(
        agents.contains(
            "  Suggested section commands \"Commands\" lines 7-10: Cargo.toml, justfile · guide: docs/templates/agent-commands.md\n"
        ),
        "{agents}"
    );
    assert!(
        agents.contains(
            "  Guidance: memoria guidance AGENTS.md (project guidance and 2 section guides)\n"
        ),
        "{agents}"
    );
    // Without a guide on the suggested section, the suggestion line is the
    // 0.8 line. The document still names one guide-only section.
    let claude = stdout(&project.run(&["review", "CLAUDE.md"]));
    assert!(
        claude.contains(
            "  Suggested section commands \"Commands\" lines 7-10: Cargo.toml, justfile\n"
        ),
        "{claude}"
    );
    assert!(
        claude.contains(
            "  Guidance: memoria guidance CLAUDE.md (project guidance and 1 section guide)\n"
        ),
        "{claude}"
    );
    // A document without guides prints exactly the 0.8 guidance line.
    let readme = stdout(&project.run(&["review", "README.md"]));
    assert!(
        readme.contains("  Guidance: memoria guidance README.md\n"),
        "{readme}"
    );
    assert!(!readme.contains("section guide"), "{readme}");
    assert!(!readme.contains("· guide:"), "{readme}");
    // No new line in status, check, or the plan.
    for args in [vec!["status"], vec!["status", "--summary"], vec!["review"]] {
        let text = stdout(&project.run(&args));
        assert!(!text.contains("section guide"), "{args:?}: {text}");
        assert!(!text.contains("guide:"), "{args:?}: {text}");
    }
}

#[test]
fn details_name_at_most_ten_section_guides() {
    let project = Project::agent_instructions();
    let mut registered = String::new();
    let mut sections = String::new();
    for index in 0..12 {
        let path = format!("docs/templates/g{index:02}.md");
        project.write(&path, format!("# Guide {index}\n"));
        registered.push_str(&format!("    \"{path}\",\n"));
        sections.push_str(&format!(
            "\n<!-- memoria:section id=\"g{index}\" guidance=\"{path}\" -->\n## Guide {index}\n\nText.\n<!-- /memoria:section -->\n"
        ));
    }
    project.write(
        "memoria.toml",
        project.read_string("memoria.toml").replace(
            "    \"docs/templates/agent-rules.md\",\n",
            &format!("    \"docs/templates/agent-rules.md\",\n{registered}"),
        ),
    );
    project.append("AGENTS.md", &sections);
    let text = stdout(&project.run(&["review", "AGENTS.md", "--details"]));
    assert!(
        text.contains("(project guidance and 14 section guides)"),
        "{text}"
    );
    let line = text
        .lines()
        .find(|line| line.starts_with("  Section guides    "))
        .expect("details name the section guides");
    assert!(line.ends_with(", +4 more"), "{line}");
    assert_eq!(line.matches(".md").count(), 10, "{line}");
}

#[test]
fn an_unused_section_guide_is_a_hint_for_lint_and_verbose_only() {
    let project = Project::agent_instructions();
    project.write("docs/templates/unused.md", "# Unused\n");
    project.write(
        "memoria.toml",
        project.read_string("memoria.toml").replace(
            "    \"docs/templates/agent-rules.md\",\n",
            "    \"docs/templates/agent-rules.md\",\n    \"docs/templates/unused.md\",\n",
        ),
    );
    for args in [
        vec!["status"],
        vec!["check"],
        vec!["review"],
        vec!["guidance"],
    ] {
        let output = project.run(&args);
        let shown = format!("{}{}", stdout(&output), stderr(&output));
        assert!(!shown.contains("section_guidance_unused"), "{args:?}");
        let (_, value) = project.verbose_json(&args);
        assert!(
            hint_codes(&value).contains(&"section_guidance_unused".to_string()),
            "{args:?}"
        );
    }
    for args in [vec!["lint"], vec!["status", "--verbose"]] {
        let output = project.run(&args);
        let shown = format!("{}{}", stdout(&output), stderr(&output));
        assert!(
            shown.contains("section_guidance_unused"),
            "{args:?}: {shown}"
        );
    }
}

#[test]
fn json_leaves_hints_out_and_counts_them() {
    let project = hinted();
    for args in [vec!["review"], vec!["status", "--summary"], vec!["check"]] {
        let (_, value) = project.json(&args);
        assert_eq!(hint_codes(&value), Vec::<String>::new(), "{args:?}");
        assert!(get_u64(&value, &["hints_omitted"]) > 0, "{args:?}");
        let mut verbose = args.clone();
        verbose.push("--verbose");
        let (_, value) = project.json(&verbose);
        assert!(hint_codes(&value).contains(&"missing_import_hint".to_string()));
    }
    let (_, value) = project.json(&["lint"]);
    assert!(
        !hint_codes(&value).is_empty(),
        "lint exists to report hints"
    );
}

/// The `inputs_untracked` diagnostics of one JSON envelope.
fn untracked(value: &Json) -> Vec<Json> {
    match get(value, &["diagnostics"]) {
        Json::Array(items) => items
            .iter()
            .filter(|d| get_str(d, &["code"]) == "inputs_untracked")
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn untracked_inputs_are_named_with_their_remedies_and_stay_out_of_artifacts() {
    let project = hinted();
    assert_eq!(untracked(&project.json(&["check"]).1), Vec::<Json>::new());
    project.write("a/shot.png", "image\n");
    project.write("a/notes.txt", "notes\n");
    let says_so = |output: &std::process::Output, count: &str| {
        let err = stderr(output);
        assert!(err.contains("warning [inputs_untracked]"), "{err}");
        assert!(err.contains(count), "{err}");
        for remedy in ["`git add`", "`.gitignore`", "`.git/info/exclude`"] {
            assert!(err.contains(remedy), "{remedy}: {err}");
        }
    };
    let two = "2 inputs are untracked in Git; a clean checkout will not see them.";

    // `check` fails for the pending review and names the untracked cause.
    let (code, value) = project.json(&["check"]);
    assert_eq!(code, 1);
    let found = untracked(&value);
    assert_eq!(found.len(), 1);
    assert_eq!(get_str(&found[0], &["severity"]), "warning");
    assert_eq!(get_u64(&found[0], &["details", "count"]), 2);
    assert_eq!(
        strings(get(&found[0], &["details", "paths"])),
        vec!["a/notes.txt", "a/shot.png"]
    );
    says_so(&project.run(&["check"]), two);

    // The human review says it; the artifact does not, in either form.
    says_so(&project.run(&["review", "a/README.md"]), two);
    let artifact = project.run(&["review", "a/README.md", "--format", "json"]);
    assert_eq!(untracked(&parse_json(&artifact.stdout)), Vec::<Json>::new());
    let outside = tempfile::tempdir().unwrap();
    let dir = outside.path().to_str().unwrap();
    says_so(&project.run(&["review", "a/README.md", "--save", dir]), two);
    let saved = std::fs::read_dir(outside.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read(&saved).unwrap(), artifact.stdout);

    // `ack` records the review and says it once more, and so does a passing
    // `check`: the next clean checkout is where these inputs go missing.
    let acked = project.run(&[
        "ack",
        "a/README.md",
        "--packet",
        saved.to_str().unwrap(),
        "--reviewer",
        "fixture",
        "--result",
        "no-update",
        "--note",
        "The page still describes this folder correctly.",
    ]);
    assert_eq!(acked.status.code(), Some(0), "{}", stderr(&acked));
    says_so(&acked, two);
    let passing = project.run(&["check"]);
    assert_eq!(passing.status.code(), Some(0));
    says_so(&passing, two);
    // A document without untracked inputs has nothing to report.
    project.append("README.md", "\nMore prose.\n");
    assert_eq!(stderr(&project.run(&["review", "README.md"])), "");

    // Each remedy ends the warning for its file.
    project.git(&["add", "a/notes.txt"]);
    let one = "1 input is untracked in Git; a clean checkout will not see it.";
    says_so(&project.run(&["check"]), one);
    project.write(".git/info/exclude", "shot.png\n");
    assert_eq!(untracked(&project.json(&["check"]).1), Vec::<Json>::new());
}

/// Every command that a view prints runs when it is pasted into a shell,
/// also for a path with a space.
#[test]
fn printed_commands_quote_a_path_with_a_space() {
    let project = Project::empty_repo();
    project.write(
        "README.md",
        "# Root\n\nSee the [library](my%20lib/README.md).\n",
    );
    project.write("my lib/README.md", "# Library\n\nIt parses text.\n");
    project.write("my lib/parse.rs", "x\n");
    project.write("memoria.toml", "version = 3\n");
    project.canonical_loop();
    project.append("my lib/parse.rs", "w\n");
    let document = "my lib/README.md";
    let quoted = "'my lib/README.md'";
    let token = |view: &str| {
        let start = view.find("mrv3.").expect("a token");
        view[start..start + 21].to_string()
    };
    for args in [
        &["check"][..],
        &["review"],
        &["review", document],
        &["explain", document],
        &["status", document],
        &["guidance", document],
    ] {
        let view = stdout(&project.run(args));
        for line in view.lines().filter(|line| line.contains("memoria ")) {
            assert!(!line.contains(" my lib/README.md"), "{args:?}: {line}");
        }
        if args == ["check"] || args == ["review"] {
            assert!(
                view.contains(&format!("Next: memoria review {quoted}\n")),
                "{args:?}: {view}"
            );
        }
    }
    // `ack` names the next document in the same form.
    project.canonical_loop();
    project.append("my lib/parse.rs", "y\n");
    project.append("README.md", "\nMore.\n");
    let view = stdout(&project.run(&["review", "README.md"]));
    let output = project.run(&[
        "ack",
        "README.md",
        "--token",
        &token(&view),
        "--reviewer",
        "fixture",
        "--note",
        "The new line describes nothing in the code.",
    ]);
    assert!(
        stdout(&output).ends_with(&format!("Next: memoria review {quoted}\n")),
        "{}",
        stdout(&output)
    );
    // A refused token names the command that prints a new one.
    let old = token(&stdout(&project.run(&["review", document])));
    project.append("my lib/parse.rs", "z\n");
    let refused = project.run(&[
        "ack",
        document,
        "--token",
        &old,
        "--reviewer",
        "fixture",
        "--note",
        "The text still matches the parser.",
    ]);
    assert_eq!(refused.status.code(), Some(3));
    assert!(
        stderr(&refused).contains(&format!("`memoria review {quoted}`")),
        "{}",
        stderr(&refused)
    );
}

/// With a structural error no review can run, so `check` names no review.
#[test]
fn a_check_with_a_structural_error_names_no_review() {
    let project = Project::seed();
    project.baseline();
    project.commit_all("baseline");
    project.git(&["mv", "README.md", "OVERVIEW.md"]);
    let output = project.run(&["check"]);
    assert_eq!(output.status.code(), Some(1));
    let text = stdout(&output);
    assert!(text.contains("structural error"), "{text}");
    assert!(!text.contains("Next: memoria re"), "{text}");
    assert!(
        text.ends_with("Next: fix the structural error, then run memoria check again.\n"),
        "{text}"
    );
    let (_, value) = project.json(&["check"]);
    assert_eq!(get(&value, &["data", "next_action"]), &Json::Null);
}

/// Scripts read the causes of a pending document from its diagnostic.
#[test]
fn the_check_json_keeps_the_causes_in_each_diagnostic() {
    let project = Project::seed();
    project.baseline();
    project.append("src/corpus/types.rs", "// change\n");
    let (_, value) = project.json(&["check"]);
    let Json::Array(diagnostics) = get(&value, &["diagnostics"]) else {
        panic!("{value:?}")
    };
    let pending = diagnostics
        .iter()
        .find(|d| get_str(d, &["code"]) == "review_pending")
        .expect("a pending document");
    let Json::Array(causes) = get(pending, &["details", "causes"]) else {
        panic!("{pending:?}")
    };
    assert_eq!(get_str(&causes[0], &["code"]), "input_changed");
}
