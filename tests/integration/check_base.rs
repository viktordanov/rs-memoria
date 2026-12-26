//! `memoria check --base`: a change fails only for the documents that it
//! touched, and the older pending documents stay visible.

use crate::common;

use common::{Project, diagnostic_codes, get, get_str, stderr, stdout, strings};
use memoria_infrastructure::json::{self, Json};

/// Four folders with a document each. `b` and `c` are already pending on
/// `main`, and the branch `work` starts there.
fn with_older_reviews() -> Project {
    let project = Project::empty_repo();
    project.git(&["checkout", "-q", "-b", "main"]);
    let mut root = "# Root\n\n".to_string();
    for folder in ["a", "b", "c", "d"] {
        root.push_str(&format!("- [{folder}]({folder}/README.md)\n"));
        project.write(
            &format!("{folder}/README.md"),
            format!("# {folder}\n\nWhat {folder} does.\n"),
        );
        project.write(&format!("{folder}/lib.rs"), "// one\n");
        project.write(&format!("{folder}/other.rs"), "// other\n");
    }
    project.write("README.md", root);
    project.baseline();
    project.commit_all("reviewed");
    project.append("b/lib.rs", "// two\n");
    project.write("c/new.rs", "// added on main\n");
    project.commit_all("two changes without a review");
    assert_eq!(project.pending(), ["b/README.md", "c/README.md"]);
    project.git(&["checkout", "-q", "-b", "work"]);
    project
}

/// The exit status, the documents that fail, and the older ones, by name.
fn check(project: &Project, base: &str) -> (i32, Vec<String>, Vec<String>) {
    let (code, value) = project.json(&["check", "--base", base]);
    let names = |key: &str| match get(&value, &["data", key]) {
        Json::Array(items) => {
            let mut names: Vec<String> = items
                .iter()
                .map(|item| get_str(item, &["document"]).to_string())
                .collect();
            names.sort();
            names
        }
        _ => panic!("no list {key}: {}", json::to_pretty(&value)),
    };
    (code, names("pending"), names("older_pending"))
}

#[track_caller]
fn assert_check(project: &Project, failing: &[&str], older: &[&str]) {
    let expected = (
        i32::from(!failing.is_empty()),
        failing.iter().map(|d| d.to_string()).collect(),
        older.iter().map(|d| d.to_string()).collect(),
    );
    assert_eq!(check(project, "main"), expected);
}

#[test]
fn a_change_fails_only_for_what_it_touched_and_lists_the_older_reviews() {
    let project = with_older_reviews();
    // An untouched branch passes, although the whole project does not.
    assert_check(&project, &[], &["b/README.md", "c/README.md"]);
    assert_eq!(project.run(&["check"]).status.code(), Some(1));

    project.append("a/lib.rs", "// changed here\n");
    // The same answer before and after the commit.
    assert_check(&project, &["a/README.md"], &["b/README.md", "c/README.md"]);
    project.commit_all("change a");
    assert_check(&project, &["a/README.md"], &["b/README.md", "c/README.md"]);

    let output = project.run(&["check", "--base", "main"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
    assert_eq!(
        stdout(&output),
        "FAILED: 1 document needs review\n\
         \x20 a/README.md · input changed: a/lib.rs\n\
         Older, not from your change: 2 documents need review\n\
         \x20 b/README.md · input changed: b/lib.rs\n\
         \x20 c/README.md · input changed: c/new.rs\n\
         Review these before you push or hand over.\n\
         Next: memoria review a/README.md\n"
    );

    project.ack_ok("a/README.md");
    project.commit_all("review a");
    let output = project.run(&["check", "--base", "main"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(
        stdout(&output),
        "OK: your change leaves nothing to review.\n\
         Older, not from your change: 2 documents need review\n\
         \x20 b/README.md · input changed: b/lib.rs\n\
         \x20 c/README.md · input changed: c/new.rs\n"
    );
}

#[test]
fn an_older_review_that_the_change_touches_again_fails() {
    let project = with_older_reviews();
    // Another source of the document, a deleted source, and a new file that
    // Git does not track yet.
    project.append("b/other.rs", "// touched\n");
    assert_check(&project, &["b/README.md"], &["c/README.md"]);
    project.git(&["checkout", "-q", "--", "b/other.rs"]);
    project.remove("b/other.rs");
    assert_check(&project, &["b/README.md"], &["c/README.md"]);
    project.git(&["checkout", "-q", "--", "b/other.rs"]);
    project.write("c/untracked.rs", "// untracked\n");
    assert_check(&project, &["c/README.md"], &["b/README.md"]);
    project.remove("c/untracked.rs");
    // The text of the document alone.
    project.append("c/README.md", "\nMore about c.\n");
    assert_check(&project, &["c/README.md"], &["b/README.md"]);
    project.git(&["checkout", "-q", "--", "c/README.md"]);
    // A move between two folders touches both documents.
    project.git(&["mv", "b/other.rs", "c/moved.rs"]);
    assert_check(&project, &["b/README.md", "c/README.md"], &[]);
}

#[test]
fn a_rule_or_a_document_that_moves_a_file_between_scopes_is_part_of_the_change() {
    let project = with_older_reviews();
    // An edit to an unrelated document changes no scope below `c`.
    project.append("d/README.md", "\nMore about d.\n");
    assert_check(&project, &["d/README.md"], &["b/README.md", "c/README.md"]);
    project.git(&["checkout", "-q", "--", "d/README.md"]);
    // The rule removes `b/other.rs` from the scope of `b`. No file changed.
    let config = project.read_string("memoria.toml");
    let edited = config.replacen("\nignore = []", "\nignore = [\"b/other.rs\"]", 1);
    assert_ne!(config, edited);
    project.write("memoria.toml", edited);
    let (code, failing, _) = check(&project, "main");
    assert_eq!(code, 1);
    assert!(failing.contains(&"b/README.md".to_string()), "{failing:?}");
    // The writing instructions in the same file select nothing.
    let guided = config.replacen(
        "\nguidance = [",
        "\nguidance = [\"Write short sentences.\",",
        1,
    );
    assert_ne!(config, guided);
    project.write("memoria.toml", guided);
    assert_check(&project, &[], &["b/README.md", "c/README.md"]);
}

#[test]
fn removing_an_inner_document_gives_its_files_back_to_the_outer_one() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    project.write("c/inner/README.md", "# inner\n");
    project.write("c/inner/lib.rs", "// inner\n");
    project.append("c/README.md", "\n[inner](inner/README.md)\n");
    project.ack_ok("c/inner/README.md");
    project.commit_all("an inner document");
    project.git(&["checkout", "-q", "-B", "work"]);
    assert_check(&project, &[], &["b/README.md", "c/README.md"]);
    project.remove("c/inner/README.md");
    let (_, failing, _) = check(&project, "main");
    assert_eq!(failing, ["c/README.md"]);
}

#[test]
fn a_rule_that_starts_to_track_a_document_brings_its_review() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    let config = project.read_string("memoria.toml");
    let without = config.replacen("\nignore = []", "\nignore = [\"e/**\"]", 1);
    assert_ne!(config, without);
    project.write("memoria.toml", without);
    project.write("e/README.md", "# e\n");
    project.append("README.md", "- [e](e/README.md)\n");
    project.ack_ok("README.md");
    project.commit_all("an ignored document");
    project.git(&["checkout", "-q", "-B", "work"]);
    let (_, failing, _) = check(&project, "main");
    assert_eq!(failing, Vec::<String>::new());
    // The branch tracks it. The document itself did not change.
    project.write("memoria.toml", config);
    let (code, failing, _) = check(&project, "main");
    assert_eq!(code, 1);
    assert!(failing.contains(&"e/README.md".to_string()), "{failing:?}");
}

#[test]
fn only_the_imported_text_carries_a_change_to_a_consumer() {
    let project = with_older_reviews();
    // `a` imports from `d`. The import is new on main and has no review.
    project.git(&["checkout", "-q", "main"]);
    project.write(
        "d/README.md",
        "# d\n\nBefore.\n\n<!-- memoria:export id=\"summary\" -->\nThe summary.\n<!-- /memoria:export -->\n",
    );
    project.append(
        "a/README.md",
        "\n<!-- memoria:import src=\"../d/README.md#summary\" -->\n<!-- /memoria:import -->\n",
    );
    assert_eq!(project.run(&["render"]).status.code(), Some(0));
    project.ack_ok("d/README.md");
    project.commit_all("an import without a review");
    project.git(&["checkout", "-q", "-B", "work"]);
    let older = ["a/README.md", "b/README.md", "c/README.md"];
    assert_check(&project, &[], &older);

    // The rest of the provider does not reach the consumer.
    let provider = project.read_string("d/README.md");
    project.write("d/README.md", provider.replace("Before.", "Reworded."));
    assert_check(&project, &["d/README.md"], &older);
    // The exported text does, and its copy in the consumer is outdated.
    project.write("d/README.md", provider.replace("The summary.", "Another."));
    let (code, value) = project.json(&["check", "--base", "main"]);
    assert_eq!(code, 1);
    assert_eq!(
        strings(get(&value, &["data", "outdated_imports"])),
        ["a/README.md: d/README.md#summary"]
    );
    let (_, failing, _) = check(&project, "main");
    assert_eq!(failing, ["a/README.md", "d/README.md"]);
}

#[test]
fn an_outdated_import_from_before_the_change_does_not_fail_it() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    project.write(
        "d/README.md",
        "# d\n\n<!-- memoria:export id=\"summary\" -->\nThe summary.\n<!-- /memoria:export -->\n",
    );
    project.append(
        "a/README.md",
        "\n<!-- memoria:import src=\"../d/README.md#summary\" -->\nAn old copy.\n<!-- /memoria:import -->\n",
    );
    project.commit_all("an outdated copy");
    project.git(&["checkout", "-q", "-B", "work"]);
    project.append("c/lib.rs", "// changed here\n");
    project.ack_ok("c/README.md");
    let (code, value) = project.json(&["check", "--base", "main"]);
    assert_eq!(code, 0, "{}", json::to_pretty(&value));
    assert_eq!(
        strings(get(&value, &["data", "older_outdated_imports"])),
        ["a/README.md: d/README.md#summary"]
    );
    assert_eq!(diagnostic_codes(&value), ["imports_outdated"]);
    assert!(
        stdout(&project.run(&["check", "--base", "main"]))
            .contains("Older, not from your change: outdated imports\n  a/README.md: d/README.md")
    );
    // Without a base it still fails.
    let (code, value) = project.json(&["check"]);
    assert_eq!(code, 1);
    assert_eq!(strings(get(&value, &["data", "outdated_imports"])).len(), 1);
}

#[test]
fn a_touched_document_names_the_older_one_that_it_waits_for() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    project.write(
        "d/README.md",
        "# d\n\n<!-- memoria:export id=\"summary\" -->\nThe summary.\n<!-- /memoria:export -->\n",
    );
    project.append(
        "a/README.md",
        "\n<!-- memoria:import src=\"../d/README.md#summary\" -->\n<!-- /memoria:import -->\n",
    );
    assert_eq!(project.run(&["render"]).status.code(), Some(0));
    project.ack_ok("d/README.md");
    project.ack_ok("a/README.md");
    project.append("d/lib.rs", "// changed on main\n");
    project.commit_all("the provider is pending");
    project.git(&["checkout", "-q", "-B", "work"]);
    project.append("a/lib.rs", "// changed here\n");
    let output = project.run(&["check", "--base", "main"]);
    assert_eq!(output.status.code(), Some(1));
    let out = stdout(&output);
    assert!(
        out.contains("a/README.md · input changed: a/lib.rs · waiting on d/README.md\n"),
        "{out}"
    );
    assert!(out.ends_with("Next: memoria review d/README.md\n"), "{out}");
}

#[test]
fn a_request_for_a_review_belongs_to_the_change_that_made_it() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    let request = |document: &str| {
        let output = project.run(&[
            "invalidate",
            &format!("doc:{document}"),
            "--reason",
            "The words changed.",
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    };
    request("a/README.md");
    project.commit_all("a request on main");
    project.git(&["checkout", "-q", "-B", "work"]);
    let older = ["a/README.md", "b/README.md", "c/README.md"];
    assert_check(&project, &[], &older);
    request("d/README.md");
    assert_check(&project, &["d/README.md"], &older);
    request("a/README.md");
    assert_check(
        &project,
        &["a/README.md", "d/README.md"],
        &["b/README.md", "c/README.md"],
    );
}

#[test]
fn a_review_that_the_change_loses_belongs_to_the_change() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    project.append("a/lib.rs", "// changed on main\n");
    project.ack_ok("a/README.md");
    project.commit_all("change and review a");
    project.git(&["checkout", "-q", "-B", "work"]);
    assert_check(&project, &[], &["b/README.md", "c/README.md"]);
    // A merge that takes the wrong side restores the older reviews.
    project.git(&["checkout", "-q", "HEAD~1", "--", "memoria.lock"]);
    assert_check(&project, &["a/README.md"], &["b/README.md", "c/README.md"]);
}

#[test]
fn a_merge_commit_counts_only_the_branch_as_github_checks_it_out() {
    let project = with_older_reviews();
    project.append("a/lib.rs", "// changed here\n");
    project.ack_ok("a/README.md");
    project.commit_all("change and review a");
    project.git(&["checkout", "-q", "main"]);
    project.append("d/lib.rs", "// changed on main after the branch\n");
    project.commit_all("main moves on");
    project.git(&["checkout", "-q", "--detach", "main"]);
    project.git(&["merge", "-q", "--no-edit", "work"]);
    assert_check(
        &project,
        &[],
        &["b/README.md", "c/README.md", "d/README.md"],
    );
    // On the branch itself, `main` is ahead. Its newer commit is no change
    // of the branch.
    project.git(&["checkout", "-q", "work"]);
    assert_check(&project, &[], &["b/README.md", "c/README.md"]);
}

#[test]
fn a_project_without_a_base_review_state_has_nothing_older() {
    let project = Project::empty_repo();
    project.git(&["checkout", "-q", "-b", "main"]);
    project.write("README.md", "# Root\n");
    project.write("lib.rs", "// one\n");
    project.commit_all("before Memoria");
    assert_eq!(project.run(&["init", "--apply"]).status.code(), Some(0));
    assert_check(&project, &["README.md"], &[]);
}

#[test]
fn a_structural_error_always_fails() {
    let project = with_older_reviews();
    project.git(&["checkout", "-q", "main"]);
    project.append("d/README.md", "\n<!-- memoria:export id=\"open\" -->\n");
    project.commit_all("an open marker on main");
    project.git(&["checkout", "-q", "-B", "work"]);
    assert_eq!(
        project.run(&["check", "--base", "main"]).status.code(),
        Some(1)
    );
}

#[test]
fn a_base_that_git_cannot_use_is_a_usage_error() {
    let project = with_older_reviews();
    for name in ["origin/none", "--help", "main:README.md", ""] {
        let argument = format!("--base={name}");
        let (code, value) = project.json(&["check", &argument]);
        assert_eq!(code, 2, "{name}");
        assert_eq!(diagnostic_codes(&value), ["base_not_found"], "{name}");
    }
    project.git(&["checkout", "-q", "--orphan", "island"]);
    project.commit_all("no common commit");
    let (code, value) = project.json(&["check", "--base", "main"]);
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&value), ["base_unrelated"]);
}
