//! `memoria integrations github`: the managed consumer workflow lifecycle.
//!
//! The CLI creates and maintains the workflow file. The setup Action installs
//! the executable on the runner. These fixtures cover preview and apply,
//! ownership and conflicts, path safety, durability, and the documentation
//! policy for the generated files.

use crate::common;

use std::fs;

use common::{Project, diagnostic_codes, get, get_bool, get_str, stderr, stdout, strings};
use memoria_infrastructure::json::Json;

const WORKFLOW: &str = ".github/workflows/memoria.yml";
const RECORD: &str = ".github/memoria-workflows/memoria.yml.json";

fn plan_str<'a>(value: &'a Json, key: &str) -> &'a str {
    get_str(value, &["data", "plan", key])
}

/// A seeded project that meets the workflow prerequisites.
///
/// The workflow runs `memoria check` on a runner, so install and upgrade
/// require an authored root README, a valid `memoria.toml`, and a readable
/// `memoria.lock`. A pending review is permitted: review follows the change.
fn initialized() -> Project {
    let project = Project::seed();
    let output = project.run(&["init", "--apply"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    project
}

fn install(project: &Project) -> Json {
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 0, "install failed: {value:?}");
    value
}

// ---------------------------------------------------------------------------
// Preview and lifecycle
// ---------------------------------------------------------------------------

#[test]
fn a_preview_writes_nothing_and_names_its_apply_command() {
    let project = Project::seed();
    let before = project.tree_snapshot();
    for arguments in [
        vec!["integrations", "github", "install"],
        vec!["integrations", "github", "install", "--dry-run"],
        vec!["integrations", "github", "uninstall"],
    ] {
        let (code, value) = project.json(&arguments);
        assert_eq!(code, 0, "{arguments:?}: {value:?}");
        assert!(!get_bool(&value, &["data", "applied"]));
        assert_eq!(
            project.tree_snapshot(),
            before,
            "{arguments:?} wrote a file"
        );
    }
    let (_, value) = project.json(&["integrations", "github", "install"]);
    assert_eq!(
        get_str(&value, &["data", "apply_command"]),
        "memoria integrations github install --apply"
    );
    // A preview creates no directory, lock, or record either.
    assert!(!project.exists(".github"));
    assert!(!project.root.join(".git/memoria/github").exists());
}

/// A red job stops nobody until GitHub requires it. Both places where a
/// person installs the check say so.
#[test]
fn the_install_output_says_when_the_check_blocks_a_merge() {
    let project = initialized();
    let sentence = "It blocks a merge only when the repository settings on GitHub make `memoria` a required status check.";
    for arguments in [
        vec!["integrations", "github", "install"],
        vec!["integrations", "github", "install", "--apply"],
    ] {
        let text = stdout(&project.run(&arguments));
        assert!(text.contains(sentence), "{arguments:?}: {text}");
    }
    // Nothing changes, so there is nothing to explain.
    let text = stdout(&project.run(&["integrations", "github", "install"]));
    assert!(!text.contains(sentence), "{text}");
    // The status check has the name of the job.
    assert!(
        project
            .read_string(WORKFLOW)
            .contains("jobs:\n  memoria:\n    runs-on:")
    );
    let topic = stdout(&project.run(&["onboard", "ci"]));
    assert!(topic.contains("required status"), "{topic}");
    assert!(
        topic.contains("/actions/workflows/memoria.yml/badge.svg)"),
        "{topic}"
    );
}

/// One run of the check step, as the runner executes it for an event.
struct Event<'a> {
    name: &'a str,
    ref_type: &'a str,
    ref_name: &'a str,
}

/// The exit status, the log, and the summary page of the job.
fn run_check_step(project: &Project, event: &Event) -> (i32, String, String) {
    let workflow = project.read_string(WORKFLOW);
    let (_, step) = workflow
        .split_once("      - name: Check the documentation\n")
        .expect("the workflow has a check step");
    let (environment, block) = step.split_once("        run: |\n").expect("a run block");
    assert_eq!(
        environment,
        "        env:\n          DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}\n"
    );
    let script: String = block
        .lines()
        .map(|line| format!("{}\n", line.strip_prefix("          ").unwrap_or(line)))
        .collect();
    let runner = tempfile::tempdir().unwrap();
    let summary = runner.path().join("summary.md");
    fs::write(&summary, "").unwrap();
    let binaries = std::path::Path::new(common::memoria_bin())
        .parent()
        .unwrap();
    let path = format!(
        "{}:{}",
        binaries.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let output = project
        .isolated_command("bash")
        .args(["-e", "-c", &script])
        .current_dir(&project.root)
        .env("PATH", path)
        .env("DEFAULT_BRANCH", "main")
        .env("GITHUB_EVENT_NAME", event.name)
        .env("GITHUB_REF_TYPE", event.ref_type)
        .env("GITHUB_REF_NAME", event.ref_name)
        .env("RUNNER_TEMP", runner.path())
        .env("GITHUB_STEP_SUMMARY", &summary)
        .output()
        .unwrap();
    assert_eq!(stderr(&output), "");
    (
        output.status.code().unwrap(),
        stdout(&output),
        fs::read_to_string(&summary).unwrap(),
    )
}

const PULL_REQUEST: Event = Event {
    name: "pull_request",
    ref_type: "branch",
    ref_name: "7/merge",
};
const BRANCH: Event = Event {
    name: "push",
    ref_type: "branch",
    ref_name: "work",
};
const DEFAULT_BRANCH: Event = Event {
    name: "push",
    ref_type: "branch",
    ref_name: "main",
};
const TAG: Event = Event {
    name: "push",
    ref_type: "tag",
    ref_name: "v1.0.0",
};

/// A pull request and a branch answer for their own change. The default
/// branch and a tag answer for every document.
#[test]
fn the_workflow_asks_a_pull_request_only_for_its_own_reviews() {
    let project = initialized();
    install(&project);
    project.canonical_loop();
    project.git(&["checkout", "-q", "-B", "main"]);
    project.commit_all("reviewed");
    project.append("src/execution/runner.rs", "// changed on main\n");
    project.commit_all("a change without its review");
    project.git(&["update-ref", "refs/remotes/origin/main", "main"]);

    // The branch changes something else, and main moves on.
    project.git(&["checkout", "-q", "-b", "work"]);
    project.append("src/corpus/types.rs", "// changed on the branch\n");
    project.commit_all("change the corpus");
    let merge = |project: &Project| {
        project.git(&["checkout", "-q", "--detach", "main"]);
        project.git(&["merge", "-q", "--no-ff", "--no-edit", "work"]);
    };

    merge(&project);
    let (code, log, summary) = run_check_step(&project, &PULL_REQUEST);
    assert_eq!(code, 1, "{log}");
    let own = "  src/corpus/README.md · input changed: src/corpus/types.rs\n";
    let older =
        "Older, not from your change: 1 document needs review\n  src/execution/README.md · ";
    assert!(log.contains("FAILED: 1 document needs review\n"), "{log}");
    assert!(log.contains(own) && log.contains(older), "{log}");
    assert!(log.ends_with("Next: memoria review src/corpus/README.md\n"));
    // The summary page shows the same list, inside a code block.
    assert!(
        summary.starts_with("### `memoria check` failed\n"),
        "{summary}"
    );
    let shown: String = log.lines().map(|line| format!("    {line}\n")).collect();
    assert!(summary.ends_with(&shown), "{summary}");

    project.git(&["checkout", "-q", "work"]);
    assert_eq!(run_check_step(&project, &BRANCH).0, 1);
    project.ack_ok("src/corpus/README.md");
    project.commit_all("review the corpus");
    let (code, log, summary) = run_check_step(&project, &BRANCH);
    assert_eq!((code, summary.as_str()), (0, ""), "{log}");
    assert!(log.contains(older), "{log}");
    merge(&project);
    let (code, log, summary) = run_check_step(&project, &PULL_REQUEST);
    assert_eq!((code, summary.as_str()), (0, ""), "{log}");

    // The older review stays visible where everybody shares it.
    for event in [&DEFAULT_BRANCH, &TAG] {
        let (code, log, _) = run_check_step(&project, event);
        assert_eq!(code, 1, "{log}");
        assert!(log.contains("src/execution/README.md"), "{log}");
        assert!(!log.contains("Older"), "{log}");
    }
}

/// A failed check leaves the documents and the next command on the summary
/// page of the job, also for a structural error.
#[test]
fn a_failed_check_writes_the_reviews_to_the_job_summary() {
    let project = initialized();
    install(&project);
    let (code, _, text) = run_check_step(&project, &DEFAULT_BRANCH);
    assert_eq!(code, 1);
    assert!(text.starts_with("### `memoria check` failed\n"), "{text}");
    assert!(text.contains("README.md"), "{text}");
    assert!(text.contains("memoria review "), "the next command: {text}");
    // A request can hold any text, and a pull request can carry one. Every
    // line of the output stays inside the code block.
    assert_eq!(
        project
            .json(&[
                "invalidate",
                "all",
                "--reason",
                "The policy changed today\n```\n# Injected heading\n![x](https://example.invalid/p.png)",
            ])
            .0,
        0
    );
    let (_, _, text) = run_check_step(&project, &DEFAULT_BRANCH);
    let (_, block) = text.split_once("records a review.\n\n").expect("the block");
    assert!(block.contains("README.md"), "{block}");
    for line in block.lines() {
        assert!(line.is_empty() || line.starts_with("    "), "{line:?}");
    }

    // A broken marker stops the review too. The summary names it.
    project.append("README.md", "\n<!-- memoria:export id=\"open\" -->\n");
    let (code, _, text) = run_check_step(&project, &DEFAULT_BRANCH);
    assert_eq!(code, 1);
    assert!(text.contains("marker_unclosed"), "{text}");
}

/// Replace the installed workflow and its record with the ones that an older
/// release wrote for `version`.
fn write_template_1(project: &Project, version: &str) -> String {
    let own = env!("CARGO_PKG_VERSION");
    let current = project.read_string(WORKFLOW);
    let (before, _) = current
        .split_once("      - name: Check the documentation\n")
        .unwrap();
    let old = format!("{before}      - run: memoria check\n")
        .replace("          fetch-depth: 0\n", "")
        .replace(own, version);
    project.write(WORKFLOW, &old);
    let mut record = common::parse_json(&project.read(RECORD));
    for (key, value) in [
        ("template_version", Json::Number(1)),
        ("expected_workflow", Json::String(old.clone())),
        ("binary_version", Json::String(version.to_string())),
        ("installer_version", Json::String(version.to_string())),
        ("action_ref", Json::String(format!("v{version}"))),
    ] {
        common::set_path(&mut record, &[key], value);
    }
    project.write(RECORD, memoria_infrastructure::json::to_pretty(&record));
    old
}

/// A workflow from an older release has template 1. It stays managed, and
/// `upgrade` replaces its check step.
#[test]
fn a_template_1_workflow_is_outdated_and_upgrades() {
    let project = initialized();
    install(&project);
    let current = project.read_string(WORKFLOW);
    write_template_1(&project, "0.9.0");

    let (code, value) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0, "{value:?}");
    assert_eq!(plan_str(&value, "state"), "outdated");
    let text = stdout(&project.run(&["integrations", "github", "status"]));
    assert!(
        text.contains("  template   installed 1 / desired 2\n"),
        "{text}"
    );

    let (code, value) = project.json(&["integrations", "github", "upgrade", "--apply"]);
    assert_eq!(code, 0, "{value:?}");
    assert_eq!(project.read_string(WORKFLOW), current);
}

/// The workflow calls commands of the release that writes it.
#[test]
fn a_version_older_than_the_workflow_needs_is_refused() {
    let project = initialized();
    for operation in ["install", "upgrade"] {
        if operation == "upgrade" {
            install(&project);
            write_template_1(&project, "0.8.0");
        }
        let before = project.tree_snapshot();
        let (code, value) = project.json(&[
            "integrations",
            "github",
            operation,
            "--version",
            "0.9.0",
            "--apply",
        ]);
        assert_eq!(code, 2, "{value:?}");
        assert_eq!(diagnostic_codes(&value), ["version_unsupported"]);
        assert_eq!(project.tree_snapshot(), before);
    }
}

/// The hub tells an edited workflow from a broken one, and names the version
/// that CI installs when it is not this executable's own.
#[test]
fn onboard_names_the_ci_version_and_keeps_a_customized_workflow() {
    let project = initialized();
    let hub = |project: &Project| {
        let output = project.run(&["onboard"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        stdout(&output)
    };
    install(&project);
    write_template_1(&project, "0.7.0");
    let own = env!("CARGO_PKG_VERSION");
    let gap = format!("CI runs 0.7.0, this is {own}");
    let text = hub(&project);
    assert!(
        text.contains(&format!("{WORKFLOW} · outdated · {gap}")),
        "{text}"
    );

    // An unrelated edit keeps the recorded version readable.
    project.append(WORKFLOW, "      - run: echo done\n");
    let text = hub(&project);
    assert!(
        text.contains(&format!("{WORKFLOW} · customized, kept · {gap}\n")),
        "{text}"
    );

    // An edit of the version itself leaves nothing that Memoria can claim.
    let edited = project
        .read_string(WORKFLOW)
        .replace("version: '0.7.0'", "version: '0.8.0'");
    project.write(WORKFLOW, edited);
    let text = hub(&project);
    assert!(
        text.contains(&format!("{WORKFLOW} · customized, kept\n")),
        "{text}"
    );
    let (_, value) = project.json(&["onboard"]);
    assert_eq!(
        get(&value, &["data", "project", "workflow", "version"]),
        &Json::Null
    );
}

#[test]
fn a_preview_states_that_publication_was_not_verified() {
    let project = Project::seed();
    let (code, value) = project.json(&["integrations", "github", "install"]);
    assert_eq!(code, 0);
    assert!(
        diagnostic_codes(&value).contains(&"github_publication_unverified".to_string()),
        "{:?}",
        diagnostic_codes(&value)
    );
}

#[test]
fn apply_and_dry_run_together_are_a_usage_error() {
    let project = Project::seed();
    let (code, value) =
        project.json(&["integrations", "github", "install", "--apply", "--dry-run"]);
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&value), vec!["apply_conflict"]);
}

#[test]
fn status_is_read_only_and_takes_no_change_options() {
    let project = Project::seed();
    for arguments in [
        vec!["integrations", "github", "status", "--apply"],
        vec!["integrations", "github", "status", "--dry-run"],
        vec!["integrations", "github", "status", "--version", "0.5.0"],
    ] {
        let output = project.run(&arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
    }
}

#[test]
fn the_lifecycle_installs_upgrades_and_uninstalls() {
    let project = initialized();

    let installed = install(&project);
    assert!(get_bool(&installed, &["data", "applied"]));
    assert_eq!(plan_str(&installed, "state"), "current");
    assert!(project.exists(WORKFLOW));
    assert!(project.exists(RECORD));
    let workflow = project.read_string(WORKFLOW);
    // The generated workflow installs the version of the executable that
    // wrote it, so the expectation tracks the crate version.
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        workflow.contains(&format!("uses: viktordanov/rs-memoria@v{version}")),
        "{workflow}"
    );
    assert!(workflow.contains("runs-on: ubuntu-24.04"));
    assert!(
        workflow.contains(&format!("version: '{version}'")),
        "{workflow}"
    );

    // A repeated install is a successful no-op that writes nothing.
    let snapshot = project.tree_snapshot();
    let (code, again) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 0);
    assert!(get_bool(&again, &["data", "plan", "no_change"]));
    assert!(!get_bool(&again, &["data", "applied"]));
    assert_eq!(project.tree_snapshot(), snapshot);

    // Status reports the installed and the desired values.
    let (code, status) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0);
    assert_eq!(plan_str(&status, "state"), "current");
    assert_eq!(
        plan_str(&status, "installed_version"),
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(plan_str(&status, "installed_runner"), "ubuntu-24.04");

    // An upgrade to another runner rewrites both files.
    let (code, upgraded) = project.json(&[
        "integrations",
        "github",
        "upgrade",
        "--runner",
        "ubuntu-24.04-arm",
        "--apply",
    ]);
    assert_eq!(code, 0, "{upgraded:?}");
    assert!(get_bool(&upgraded, &["data", "applied"]));
    assert_eq!(plan_str(&upgraded, "installed_runner"), "ubuntu-24.04-arm");
    assert!(
        project
            .read_string(WORKFLOW)
            .contains("runs-on: ubuntu-24.04-arm")
    );

    // Uninstall removes exactly the two owned files and leaves the shared
    // directories in place.
    let (code, removed) = project.json(&["integrations", "github", "uninstall", "--apply"]);
    assert_eq!(code, 0, "{removed:?}");
    assert_eq!(
        strings(get(&removed, &["data", "plan", "removals"])),
        vec![WORKFLOW, RECORD]
    );
    assert!(!project.exists(WORKFLOW));
    assert!(!project.exists(RECORD));
    assert!(project.root.join(".github/workflows").is_dir());

    // Uninstall again is a successful no-op.
    let (code, empty) = project.json(&["integrations", "github", "uninstall", "--apply"]);
    assert_eq!(code, 0);
    assert!(get_bool(&empty, &["data", "plan", "no_change"]));
}

#[test]
fn upgrade_without_an_installation_is_a_validation_failure() {
    let project = initialized();
    let (code, value) = project.json(&["integrations", "github", "upgrade", "--apply"]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&value), vec!["github_not_installed"]);
}

#[test]
fn install_over_a_managed_workflow_with_other_parameters_requires_upgrade() {
    let project = initialized();
    install(&project);
    let (code, value) = project.json(&[
        "integrations",
        "github",
        "install",
        "--runner",
        "ubuntu-latest",
        "--apply",
    ]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&value), vec!["github_upgrade_required"]);
    assert!(
        project
            .read_string(WORKFLOW)
            .contains("runs-on: ubuntu-24.04")
    );
}

#[test]
fn a_downgrade_is_refused_and_a_commit_pin_is_preserved() {
    let project = initialized();
    let sha = "a".repeat(40);
    let (code, value) = project.json(&[
        "integrations",
        "github",
        "install",
        "--version",
        "1.2.3",
        "--action-ref",
        &sha,
        "--apply",
    ]);
    assert_eq!(code, 0, "{value:?}");
    assert!(
        project
            .read_string(WORKFLOW)
            .contains(&format!("rs-memoria@{sha}"))
    );

    // The running executable is older, so the default upgrade target is a
    // downgrade and must be refused.
    let (code, refused) = project.json(&["integrations", "github", "upgrade", "--apply"]);
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&refused), vec!["github_downgrade_refused"]);

    // An explicit newer version keeps the recorded commit pin and says so.
    let (code, upgraded) = project.json(&[
        "integrations",
        "github",
        "upgrade",
        "--version",
        "1.2.4",
        "--apply",
    ]);
    assert_eq!(code, 0, "{upgraded:?}");
    let workflow = project.read_string(WORKFLOW);
    assert!(
        workflow.contains(&format!("rs-memoria@{sha}")),
        "{workflow}"
    );
    assert!(workflow.contains("version: '1.2.4'"));
}

#[test]
fn a_release_tag_reference_advances_with_the_version() {
    let project = initialized();
    let (code, _) = project.json(&[
        "integrations",
        "github",
        "install",
        "--version",
        "1.0.0",
        "--apply",
    ]);
    assert_eq!(code, 0);
    assert!(project.read_string(WORKFLOW).contains("rs-memoria@v1.0.0"));
    let (code, _) = project.json(&[
        "integrations",
        "github",
        "upgrade",
        "--version",
        "1.1.0",
        "--apply",
    ]);
    assert_eq!(code, 0);
    assert!(project.read_string(WORKFLOW).contains("rs-memoria@v1.1.0"));
}

// ---------------------------------------------------------------------------
// Initialization prerequisites
// ---------------------------------------------------------------------------

#[test]
fn a_preview_reports_every_missing_prerequisite_and_writes_nothing() {
    let project = Project::empty_repo();
    let before = project.tree_snapshot();
    let (code, value) = project.json(&["integrations", "github", "install"]);
    assert_eq!(code, 0, "a preview works before initialization: {value:?}");
    let codes = diagnostic_codes(&value);
    assert_eq!(
        codes
            .iter()
            .filter(|code| *code == "github_prerequisite_missing")
            .count(),
        3,
        "{codes:?}"
    );
    let reported: Vec<String> = match get(&value, &["data", "missing_prerequisites"]) {
        Json::Array(items) => items
            .iter()
            .map(|item| get_str(item, &["path"]).to_string())
            .collect(),
        other => panic!("expected a list, got {other:?}"),
    };
    assert_eq!(reported, vec!["README.md", "memoria.toml", "memoria.lock"]);
    assert_eq!(project.tree_snapshot(), before);
}

#[test]
fn an_apply_refuses_before_any_write_when_a_prerequisite_is_missing() {
    for operation in ["install", "upgrade"] {
        let project = Project::empty_repo();
        let before = project.tree_snapshot();
        let (code, value) = project.json(&["integrations", "github", operation, "--apply"]);
        assert_eq!(code, 1, "{operation}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["github_prerequisites_missing"],
            "{operation}"
        );
        assert!(!project.exists(WORKFLOW), "{operation}");
        assert!(!project.exists(RECORD), "{operation}");
        assert_eq!(project.tree_snapshot(), before, "{operation} wrote a file");
        // Nothing was created under Git metadata either: the refusal happens
        // before the store takes a lock or writes an intent.
        assert!(
            !project.root.join(".git/memoria/github").exists(),
            "{operation}"
        );
    }
}

#[test]
fn each_prerequisite_is_reported_separately() {
    // Missing README only.
    let project = initialized();
    project.remove("README.md");
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 1, "{value:?}");
    assert_eq!(
        diagnostic_codes(&value),
        vec!["github_prerequisites_missing"]
    );
    let Json::Array(items) = get(&value, &["diagnostics"]) else {
        panic!("diagnostics is not an array")
    };
    assert!(
        get_str(&items[0], &["message"]).contains("README.md"),
        "{value:?}"
    );
    assert!(!project.exists(WORKFLOW));

    // Invalid configuration.
    let project = initialized();
    project.write("memoria.toml", "version = \"not a number\"\n");
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 1, "{value:?}");
    assert_eq!(
        diagnostic_codes(&value),
        vec!["github_prerequisites_missing"]
    );
    assert!(!project.exists(WORKFLOW));

    // Corrupt committed state.
    let project = initialized();
    project.write("memoria.lock", "not a lock file");
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 1, "{value:?}");
    assert!(!project.exists(WORKFLOW));
}

#[test]
fn a_pending_review_does_not_block_the_workflow() {
    // Review follows the workflow change, so `check` need not pass first.
    let project = initialized();
    let (pending, _) = project.json(&["check"]);
    assert_eq!(pending, 1, "the fixture starts with review pending");
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 0, "{value:?}");
    assert!(project.exists(WORKFLOW));
}

#[test]
fn status_and_uninstall_ignore_configuration_validity() {
    // An uninitialized project must still see and remove a managed workflow.
    let project = initialized();
    install(&project);
    project.write("memoria.toml", "version = \"not a number\"\n");
    project.remove("README.md");

    let (code, status) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0, "{status:?}");
    assert_eq!(plan_str(&status, "state"), "current");
    assert!(
        !diagnostic_codes(&status).contains(&"github_prerequisite_missing".to_string()),
        "status reports no prerequisite: {:?}",
        diagnostic_codes(&status)
    );

    let (code, removed) = project.json(&["integrations", "github", "uninstall", "--apply"]);
    assert_eq!(code, 0, "{removed:?}");
    assert!(!project.exists(WORKFLOW));

    // A status on a project that was never initialized also works.
    let empty = Project::empty_repo();
    let (code, value) = empty.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0, "{value:?}");
    assert_eq!(plan_str(&value, "state"), "absent");
    let (code, _) = empty.json(&["integrations", "github", "uninstall", "--apply"]);
    assert_eq!(code, 0);
}

// ---------------------------------------------------------------------------
// Interrupted transactions
// ---------------------------------------------------------------------------

fn intent_path(project: &Project) -> std::path::PathBuf {
    project
        .root
        .join(".git/memoria/github/memoria.yml.intent.json")
}

#[test]
fn a_completed_intent_clears_on_an_apply_that_writes_nothing() {
    let project = initialized();
    install(&project);
    let workflow = project.read_string(WORKFLOW);
    let record = project.read_string(RECORD);
    let intent = intent_path(&project);
    fs::write(
        &intent,
        format!(
            "{{\n  \"schema_version\": 1,\n  \"operation\": \"install\",\n  \"workflow_path\": {:?},\n  \"record_path\": {:?},\n  \"expected_workflow\": null,\n  \"intended_workflow\": {:?},\n  \"expected_record\": null,\n  \"intended_record\": {:?}\n}}\n",
            WORKFLOW, RECORD, workflow, record
        ),
    )
    .unwrap();

    // The desired files already match, so this apply writes nothing. It must
    // still settle the interrupted transaction.
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 0, "{value:?}");
    assert!(
        !get_bool(&value, &["data", "applied"]),
        "nothing was written"
    );
    assert!(!get_bool(&value, &["data", "plan", "recovery_needed"]));
    assert!(!intent.exists(), "the completed intent is cleared");
    assert_eq!(project.read_string(WORKFLOW), workflow, "no replacement");
    assert_eq!(project.read_string(RECORD), record);
}

#[test]
fn an_unusable_intent_is_preserved_and_never_cleared() {
    for (label, body) in [
        ("invalid json", "{ not json at all".to_string()),
        (
            "another workflow",
            format!(
                "{{\"schema_version\": 1, \"operation\": \"install\", \"workflow_path\": \".github/workflows/other.yml\", \"record_path\": {:?}, \"expected_workflow\": null, \"intended_workflow\": null, \"expected_record\": null, \"intended_record\": null}}",
                RECORD
            ),
        ),
        (
            "unknown operation",
            format!(
                "{{\"schema_version\": 1, \"operation\": \"rewrite\", \"workflow_path\": {:?}, \"record_path\": {:?}, \"expected_workflow\": null, \"intended_workflow\": null, \"expected_record\": null, \"intended_record\": null}}",
                WORKFLOW, RECORD
            ),
        ),
    ] {
        let project = initialized();
        let intent = intent_path(&project);
        fs::create_dir_all(intent.parent().unwrap()).unwrap();
        fs::write(&intent, &body).unwrap();

        let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
        assert_eq!(code, 3, "{label}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["github_recovery_needed"],
            "{label}"
        );
        assert_eq!(
            fs::read_to_string(&intent).unwrap(),
            body,
            "{label}: the record is preserved byte for byte"
        );
        assert!(!project.exists(WORKFLOW), "{label}: nothing was installed");
    }
}

#[test]
fn a_preview_and_a_status_never_clear_an_intent() {
    let project = initialized();
    let intent = intent_path(&project);
    fs::create_dir_all(intent.parent().unwrap()).unwrap();
    fs::write(&intent, "{ not json at all").unwrap();
    for arguments in [
        vec!["integrations", "github", "install"],
        vec!["integrations", "github", "status"],
        vec!["integrations", "github", "install", "--dry-run"],
    ] {
        let (code, value) = project.json(&arguments);
        assert_eq!(code, 0, "{arguments:?}: {value:?}");
        assert!(intent.exists(), "{arguments:?} removed the intent");
    }
}

// ---------------------------------------------------------------------------
// Ownership and conflicts
// ---------------------------------------------------------------------------

#[test]
fn an_identical_unmanaged_file_is_never_adopted() {
    let project = initialized();
    let (_, preview) = project.json(&["integrations", "github", "install"]);
    let rendered = plan_str(&preview, "workflow").to_string();
    project.write(WORKFLOW, &rendered);

    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["github_unmanaged"]);
    assert_eq!(project.read_string(WORKFLOW), rendered);
    assert!(!project.exists(RECORD));

    let (code, status) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0, "a readable status exits 0 even for a conflict");
    assert_eq!(plan_str(&status, "state"), "unmanaged");
}

#[test]
fn an_edited_workflow_is_preserved_by_every_mutation() {
    let project = initialized();
    install(&project);
    let edited = format!("{}# a local edit\n", project.read_string(WORKFLOW));
    project.write(WORKFLOW, &edited);

    let (code, status) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0);
    assert_eq!(plan_str(&status, "state"), "modified");

    for operation in ["install", "upgrade", "uninstall"] {
        let (code, value) = project.json(&["integrations", "github", operation, "--apply"]);
        assert_eq!(code, 3, "{operation}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["github_modified"],
            "{operation}"
        );
        assert_eq!(project.read_string(WORKFLOW), edited, "{operation}");
    }
}

#[test]
fn an_edited_or_corrupt_record_never_authorizes_a_repair() {
    let project = initialized();
    install(&project);
    let workflow = project.read_string(WORKFLOW);
    let valid = project.read_string(RECORD);

    // An unusable record is an ownership conflict.
    for record in [
        "{}\n".to_string(),
        "not json at all\n".to_string(),
        valid.replace(
            ".github/workflows/memoria.yml",
            ".github/workflows/other.yml",
        ),
        "{\n  \"schema_version\": 99\n}\n".to_string(),
    ] {
        project.write(RECORD, &record);
        let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
        assert_eq!(code, 3, "{record}: {value:?}");
        assert_eq!(diagnostic_codes(&value), vec!["github_ownership_conflict"]);
        assert_eq!(project.read_string(WORKFLOW), workflow);
        assert_eq!(project.read_string(RECORD), record);
    }

    // A record edited into a different but self-consistent claim does not
    // repair anything either: the file no longer matches what it records.
    let claimed = valid.replace("ubuntu-24.04", "ubuntu-latest");
    project.write(RECORD, &claimed);
    let (code, value) = project.json(&["integrations", "github", "upgrade", "--apply"]);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["github_modified"]);
    assert_eq!(project.read_string(WORKFLOW), workflow);
    assert_eq!(project.read_string(RECORD), claimed);
}

#[test]
fn an_oversized_record_is_refused_without_reading_it_all() {
    let project = initialized();
    install(&project);
    project.write(RECORD, "x".repeat(200 * 1024));
    let (code, value) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0);
    assert_eq!(plan_str(&value, "state"), "conflict");
    let (code, refused) = project.json(&["integrations", "github", "upgrade", "--apply"]);
    assert_eq!(code, 3);
    assert_eq!(
        diagnostic_codes(&refused),
        vec!["github_ownership_conflict"]
    );
}

#[test]
fn a_record_without_its_workflow_is_an_inconsistent_pair() {
    let project = initialized();
    install(&project);
    project.remove(WORKFLOW);
    let (code, value) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0);
    assert_eq!(plan_str(&value, "state"), "conflict");
    let (code, refused) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 3);
    assert_eq!(
        diagnostic_codes(&refused),
        vec!["github_ownership_conflict"]
    );
    assert!(project.exists(RECORD), "the record is preserved");
}

#[test]
fn unrelated_workflows_are_reported_and_never_touched() {
    let project = initialized();
    let other = ".github/workflows/ci.yml";
    project.write(other, "name: CI\non: [push]\njobs: {}\n");
    let before = project.read_string(other);

    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 0, "{value:?}");
    assert_eq!(
        strings(get(&value, &["data", "plan", "siblings"])),
        vec!["ci.yml"]
    );
    assert_eq!(project.read_string(other), before);

    let (_, preview) = project.json(&["integrations", "github", "status"]);
    assert!(
        diagnostic_codes(&preview).contains(&"github_sibling_workflows".to_string()),
        "{:?}",
        diagnostic_codes(&preview)
    );
}

// ---------------------------------------------------------------------------
// Paths and filesystem safety
// ---------------------------------------------------------------------------

#[test]
fn a_custom_path_must_be_one_direct_workflow_child() {
    let project = Project::seed();
    for path in [
        "/etc/cron.d/memoria.yml",
        "../escape.yml",
        ".github/workflows/../../escape.yml",
        ".github/workflows/nested/deep.yml",
        ".github/memoria.yml",
        ".github/workflows/memoria.txt",
        ".github/workflows/",
    ] {
        let (code, value) = project.json(&["integrations", "github", "status", "--path", path]);
        assert_eq!(code, 2, "{path}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["workflow_path_invalid"],
            "{path}"
        );
    }
}

#[test]
fn a_custom_path_installs_beside_its_own_record() {
    let project = initialized();
    let path = ".github/workflows/docs.yaml";
    let (code, value) = project.json(&[
        "integrations",
        "github",
        "install",
        "--path",
        path,
        "--apply",
    ]);
    assert_eq!(code, 0, "{value:?}");
    assert!(project.exists(path));
    assert!(project.exists(".github/memoria-workflows/docs.yaml.json"));
    // The default destination stays absent and is managed independently.
    let (_, other) = project.json(&["integrations", "github", "status"]);
    assert_eq!(plan_str(&other, "state"), "absent");
}

#[test]
fn a_symlinked_destination_or_ancestor_is_refused() {
    let project = initialized();
    fs::create_dir_all(project.root.join(".github/workflows")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", project.root.join(WORKFLOW)).unwrap();
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["github_path_unsafe"]);

    let project = initialized();
    let outside = project.home.path().join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(project.root.join(".github")).unwrap();
    std::os::unix::fs::symlink(&outside, project.root.join(".github/workflows")).unwrap();
    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 4, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["io_error"]);
    assert!(
        fs::read_dir(&outside).unwrap().next().is_none(),
        "nothing was written outside the project"
    );
}

#[test]
fn another_memoria_writer_holding_the_lock_is_a_conflict() {
    let project = initialized();
    let lock = project.root.join(".git/memoria/github/memoria.yml.lock");
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock)
        .unwrap();
    rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).unwrap();

    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["github_busy"]);
    assert!(!project.exists(WORKFLOW));
    drop(file);

    let (code, value) = project.json(&["integrations", "github", "install", "--apply"]);
    assert_eq!(code, 0, "{value:?}");
}

#[test]
fn a_linked_worktree_manages_its_own_workflow() {
    let project = initialized();
    project.baseline();
    // The linked worktree checks out HEAD, so the prerequisites have to be
    // committed before it exists.
    project.commit_all("baseline");
    let linked = project.home.path().join("linked");
    project.git(&[
        "worktree",
        "add",
        "--detach",
        linked.to_str().unwrap(),
        "HEAD",
    ]);
    let output = project.run_in(
        &linked,
        &[
            "integrations",
            "github",
            "install",
            "--apply",
            "--format",
            "json",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(linked.join(WORKFLOW).is_file());
    assert!(!project.exists(WORKFLOW), "the main checkout is untouched");
    // The private coordination file belongs to the linked worktree's own
    // Git metadata directory, not to the main checkout's.
    assert!(!project.root.join(".git/memoria/github").exists());
}

// ---------------------------------------------------------------------------
// Documentation policy
// ---------------------------------------------------------------------------

#[test]
fn the_workflow_and_its_record_are_ordinary_documentation_inputs() {
    let project = Project::seed();
    project.baseline();
    let before = project.state();

    install(&project);
    // The lock is untouched: creating a workflow is not a review.
    assert_eq!(project.state(), before);
    for path in [WORKFLOW, RECORD] {
        let (code, explain) = project.json(&["status", "--explain", path]);
        assert_eq!(code, 0, "{path}: {explain:?}");
        assert_eq!(
            get_str(&explain, &["data", "explanation", "outcome"]),
            "selected",
            "{path} must stay an ordinary input"
        );
    }
    // New inputs make the owning README pending. Review follows the change.
    let (code, _) = project.json(&["check"]);
    assert_eq!(code, 1, "a new workflow makes documentation pending");

    project.canonical_loop();
    let (code, value) = project.json(&["check"]);
    assert_eq!(code, 0, "after review the project checks clean: {value:?}");
}

#[test]
fn the_private_coordination_files_stay_outside_documentation_inputs() {
    let project = Project::seed();
    project.baseline();
    install(&project);
    let private = project.root.join(".git/memoria/github");
    assert!(private.is_dir());
    // Git metadata is never an input, so its coordination files never reach
    // the documentation inventory.
    let (code, value) = project.json(&[
        "status",
        "--explain",
        ".git/memoria/github/memoria.yml.lock",
    ]);
    assert_eq!(code, 0, "{value:?}");
    assert_ne!(
        get_str(&value, &["data", "explanation", "outcome"]),
        "selected"
    );
}

#[test]
fn nothing_is_acknowledged_automatically() {
    let project = Project::seed();
    project.baseline();
    let before = project.state();
    install(&project);
    let (code, _) = project.json(&["integrations", "github", "status"]);
    assert_eq!(code, 0);
    assert_eq!(project.state(), before, "no command acknowledged anything");
}

// ---------------------------------------------------------------------------
// Progress and human output
// ---------------------------------------------------------------------------

#[test]
fn an_apply_reports_its_writes_before_it_performs_them() {
    let project = initialized();
    let output = project.run(&["integrations", "github", "install", "--apply", "--verbose"]);
    assert_eq!(output.status.code(), Some(0));
    let notes = stderr(&output);
    assert!(notes.contains("integrations github install"), "{notes}");
    assert!(notes.contains(WORKFLOW), "{notes}");
}

#[test]
fn an_apply_prints_progress_only_on_request() {
    let project = initialized();
    let output = project.run(&["integrations", "github", "install", "--apply"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stderr(&output), "");
}

#[test]
fn the_human_preview_shows_the_exact_proposed_bytes() {
    let project = Project::seed();
    let text = stdout(&project.run(&["integrations", "github", "install"]));
    assert!(
        text.contains("proposed .github/workflows/memoria.yml"),
        "{text}"
    );
    assert!(text.contains("name: Memoria documentation"), "{text}");
    assert!(
        text.contains("Run `memoria integrations github install --apply`"),
        "{text}"
    );
}
