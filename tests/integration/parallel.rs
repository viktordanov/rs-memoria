//! Independent reviews in one checkout and across linked worktrees.
//!
//! Every case runs real Memoria processes. Reviewers capture their artifacts
//! before anyone acknowledges, as parallel reviewers do. The cases check that
//! unrelated work never forces a fresh capture, and that a real dependency
//! change still refuses an older artifact.

use crate::common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::*;
use memoria_infrastructure::json::Json;

const NOTE: &str = "The prose matches the current sources in this folder.";

/// A root README that links `count` folders, each with one tracked README
/// and one source file.
fn disjoint(count: usize) -> (Project, Vec<String>) {
    let project = Project::empty_repo();
    let documents: Vec<String> = (1..=count).map(|i| format!("d{i:02}/README.md")).collect();
    let links: Vec<String> = documents.iter().map(|d| format!("- [{d}]({d})")).collect();
    project.write(
        "README.md",
        format!("# Root\n\nThe folders:\n\n{}\n", links.join("\n")),
    );
    for (i, document) in documents.iter().enumerate() {
        let dir = document.trim_end_matches("/README.md");
        project.write(document, format!("# Folder {i}\n\nIt owns its source.\n"));
        project.write(&format!("{dir}/lib.rs"), format!("fn f{i}() {{}}\n"));
    }
    project.commit_all("fixture");
    project.baseline();
    project.commit_all("baseline");
    (project, documents)
}

/// Root links `a/` and `b/`. `a` imports `b#summary`. `c/` is not handed
/// off, so the root and `c` both cover `c/sub/x.rs`.
fn shared() -> Project {
    let project = Project::empty_repo();
    project.write(
        "README.md",
        "# Root\n\nSee [A](a/README.md) and [B](b/README.md).\n",
    );
    project.write(
        "a/README.md",
        "# A\n\n<!-- memoria:import src=\"../b/README.md#summary\" -->\n<!-- /memoria:import -->\n",
    );
    project.write("a/lib.rs", "fn a() {}\n");
    project.write(
        "b/README.md",
        "# B\n\n<!-- memoria:export id=\"summary\" -->\nB summary one.\n<!-- /memoria:export -->\n",
    );
    project.write("b/lib.rs", "fn b() {}\n");
    project.write("c/README.md", "# C\n\nC covers its folder too.\n");
    project.write("c/sub/x.rs", "fn x() {}\n");
    project.commit_all("fixture");
    project.baseline();
    project.commit_all("baseline");
    project
}

/// Save one document's artifact outside the worktree and return its path.
fn capture(project: &Project, cwd: &Path, document: &str) -> PathBuf {
    let dir = tempfile::Builder::new()
        .prefix("artifact-")
        .tempdir_in(project.packets.path())
        .unwrap()
        .keep();
    let output = project
        .command(
            cwd,
            &[
                "review",
                document,
                "--save",
                dir.to_str().unwrap(),
                "--format",
                "json",
            ],
        )
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "capture {document}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let value = parse_json(&output.stdout);
    PathBuf::from(get_str(&value, &["data", "path"]))
}

fn ack_args<'a>(document: &'a str, packet: &'a Path, reviewer: &'a str) -> Vec<&'a str> {
    vec![
        "ack",
        document,
        "--packet",
        packet.to_str().unwrap(),
        "--reviewer",
        reviewer,
        "--result",
        "no-update",
        "--note",
        NOTE,
        "--format",
        "json",
    ]
}

fn ack_in(project: &Project, cwd: &Path, document: &str, packet: &Path) -> (i32, Vec<String>) {
    let output = project
        .command(cwd, &ack_args(document, packet, "fixture"))
        .output()
        .unwrap();
    outcome(&output)
}

fn outcome(output: &Output) -> (i32, Vec<String>) {
    let value = parse_json(&output.stdout);
    let errors = match get(&value, &["diagnostics"]) {
        Json::Array(items) => items
            .iter()
            .filter(|d| get_str(d, &["severity"]) == "error")
            .map(|d| get_str(d, &["code"]).to_string())
            .collect(),
        _ => Vec::new(),
    };
    (output.status.code().unwrap(), errors)
}

fn reviewer_of(project: &Project, document: &str) -> String {
    let state = project.inspect_state();
    get_str(&state, &["reviews", document, "reviewer"]).to_string()
}

fn status_of(project: &Project, document: &str) -> String {
    get_str(&project.doc_status(document), &["status"]).to_string()
}

/// Capture every document first, then acknowledge them all at once.
fn simultaneous(count: usize) {
    let (project, documents) = disjoint(count);
    project.run(&[
        "invalidate",
        "all",
        "--reason",
        "Parallel reviewers check every folder.",
    ]);
    let packets: Vec<PathBuf> = documents
        .iter()
        .map(|document| capture(&project, &project.root, document))
        .collect();
    let reviewers: Vec<String> = (1..=count).map(|i| format!("worker-{i}")).collect();
    let children: Vec<_> = documents
        .iter()
        .zip(&packets)
        .zip(&reviewers)
        .map(|((document, packet), reviewer)| {
            project
                .command(&project.root, &ack_args(document, packet, reviewer))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for (child, document) in children.into_iter().zip(&documents) {
        let output = child.wait_with_output().unwrap();
        assert_eq!(outcome(&output), (0, vec![]), "{document}");
    }
    // No acknowledgement was lost: every record names its own reviewer.
    for (document, reviewer) in documents.iter().zip(&reviewers) {
        assert_eq!(&reviewer_of(&project, document), reviewer);
        assert_eq!(status_of(&project, document), "current");
    }
    // Only the root is still pending for the invalidation.
    assert_eq!(status_of(&project, "README.md"), "pending");
}

#[test]
fn two_reviewers_capture_first_and_acknowledge_at_once() {
    simultaneous(2);
}

#[test]
fn nine_reviewers_capture_first_and_acknowledge_at_once() {
    simultaneous(9);
}

#[test]
fn an_unchanged_shared_source_allows_independent_reviews() {
    let project = shared();
    project.run(&[
        "invalidate",
        "all",
        "--reason",
        "Shared source independence check.",
    ]);
    let root = capture(&project, &project.root, "README.md");
    let c = capture(&project, &project.root, "c/README.md");
    assert_eq!(
        ack_in(&project, &project.root, "c/README.md", &c),
        (0, vec![])
    );
    assert_eq!(
        ack_in(&project, &project.root, "README.md", &root),
        (0, vec![])
    );
}

#[test]
fn a_changed_shared_source_refuses_every_artifact_that_covers_it() {
    let project = shared();
    project.append("c/sub/x.rs", "// first change\n");
    let root = capture(&project, &project.root, "README.md");
    let c = capture(&project, &project.root, "c/README.md");
    project.append("c/sub/x.rs", "// second change\n");
    let refused = (3, vec!["snapshot_changed".to_string()]);
    assert_eq!(ack_in(&project, &project.root, "README.md", &root), refused);
    assert_eq!(ack_in(&project, &project.root, "c/README.md", &c), refused);
    let root = capture(&project, &project.root, "README.md");
    assert_eq!(
        ack_in(&project, &project.root, "README.md", &root),
        (0, vec![])
    );
}

#[test]
fn a_consumer_waits_for_its_provider_and_the_rendered_import() {
    let project = shared();
    let text = project.read_string("b/README.md").replace("one", "two");
    project.write("b/README.md", text);
    let (code, early) = project.json(&["review", "a/README.md"]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&early), vec!["dependencies_pending"]);
    let b = capture(&project, &project.root, "b/README.md");
    assert_eq!(
        ack_in(&project, &project.root, "b/README.md", &b),
        (0, vec![])
    );
    let (code, outdated) = project.json(&["review", "a/README.md"]);
    assert_eq!(code, 1);
    assert_eq!(diagnostic_codes(&outdated), vec!["imports_outdated"]);
    assert_eq!(
        project.run(&["render", "a/README.md"]).status.code(),
        Some(0)
    );
    let a = capture(&project, &project.root, "a/README.md");
    assert_eq!(
        ack_in(&project, &project.root, "a/README.md", &a),
        (0, vec![])
    );
    let (code, _) = project.json(&["check"]);
    assert_eq!(code, 0);
}

#[test]
fn two_reviewers_of_one_document_conflict_explicitly() {
    let project = shared();
    project.run(&[
        "invalidate",
        "doc:b/README.md",
        "--reason",
        "Two reviewers pick the same document.",
    ]);
    let first = capture(&project, &project.root, "b/README.md");
    let second = capture(&project, &project.root, "b/README.md");
    assert_eq!(
        ack_in(&project, &project.root, "b/README.md", &first),
        (0, vec![])
    );
    assert_eq!(
        ack_in(&project, &project.root, "b/README.md", &second),
        (3, vec!["revision_conflict".to_string()])
    );
    let state = project.inspect_state();
    assert_eq!(get_u64(&state, &["reviews", "b/README.md", "revision"]), 2);
}

#[test]
fn a_guidance_change_after_capture_refuses_the_older_artifact() {
    let project = shared();
    project.run(&[
        "invalidate",
        "all",
        "--reason",
        "Guidance changes while reviewers work.",
    ]);
    let c = capture(&project, &project.root, "c/README.md");
    let config = project
        .read_string("memoria.toml")
        .replace("guidance = []", "guidance = [\"Write for operators.\"]");
    project.write("memoria.toml", config);
    assert_eq!(
        ack_in(&project, &project.root, "c/README.md", &c),
        (3, vec!["guidance_changed".to_string()])
    );
}

#[test]
fn a_busy_lock_is_awaited_and_a_zero_wait_refuses_at_once() {
    let project = shared();
    project.append("c/sub/x.rs", "// pending\n");
    let c = capture(&project, &project.root, "c/README.md");
    let lock = project.write_lock();
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let guard = memoria_infrastructure::fs::lock_file(&lock).unwrap_or_else(|_| panic!("lock"));
    let refused = project
        .command(&project.root, &ack_args("c/README.md", &c, "fixture"))
        .env("MEMORIA_LOCK_WAIT_MS", "0")
        .output()
        .unwrap();
    assert_eq!(outcome(&refused), (3, vec!["state_busy".to_string()]));
    let child = project
        .command(&project.root, &ack_args("c/README.md", &c, "fixture"))
        .env("MEMORIA_LOCK_WAIT_MS", "20000")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    drop(guard);
    let output = child.wait_with_output().unwrap();
    assert_eq!(outcome(&output), (0, vec![]));
}

/// Git metadata without write permission, as an agent sandbox presents it.
/// Dropping the guard restores the modes, so the fixture can be removed.
#[cfg(unix)]
struct ReadOnlyGit(Vec<(PathBuf, u32)>);

#[cfg(unix)]
impl ReadOnlyGit {
    /// `None` when permissions do not bind this user, as for root.
    fn new(project: &Project) -> Option<ReadOnlyGit> {
        use std::os::unix::fs::PermissionsExt as _;
        fn collect(path: &Path, entries: &mut Vec<(PathBuf, u32)>) {
            let meta = std::fs::symlink_metadata(path).unwrap();
            if meta.file_type().is_symlink() {
                return;
            }
            entries.push((path.to_path_buf(), meta.permissions().mode()));
            if meta.is_dir() {
                for entry in std::fs::read_dir(path).unwrap() {
                    collect(&entry.unwrap().path(), entries);
                }
            }
        }
        let git = project.root.join(".git");
        let mut entries = Vec::new();
        collect(&git, &mut entries);
        for (path, mode) in &entries {
            let mode = std::fs::Permissions::from_mode(mode & !0o222);
            std::fs::set_permissions(path, mode).unwrap();
        }
        let guard = ReadOnlyGit(entries);
        let probe = git.join("probe");
        if std::fs::write(&probe, "x").is_ok() {
            std::fs::remove_file(&probe).unwrap();
            return None;
        }
        Some(guard)
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyGit {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt as _;
        for (path, mode) in &self.0 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(*mode));
        }
    }
}

#[cfg(unix)]
#[test]
fn a_writer_needs_no_write_access_to_git_metadata() {
    let project = shared();
    project.append("c/sub/x.rs", "// pending\n");
    let c = capture(&project, &project.root, "c/README.md");
    let before: Vec<PathBuf> = project
        .tree_snapshot()
        .into_keys()
        .map(PathBuf::from)
        .collect();
    let Some(_read_only) = ReadOnlyGit::new(&project) else {
        return;
    };
    // Another writer holds the project folder: a zero wait refuses, and a
    // positive one takes its turn.
    let holder = std::fs::File::open(&project.root).unwrap();
    holder.lock().unwrap();
    let refused = project
        .command(&project.root, &ack_args("c/README.md", &c, "fixture"))
        .env("MEMORIA_LOCK_WAIT_MS", "0")
        .output()
        .unwrap();
    assert_eq!(outcome(&refused), (3, vec!["state_busy".to_string()]));
    let mut child = project
        .command(&project.root, &ack_args("c/README.md", &c, "fixture"))
        .env("MEMORIA_LOCK_WAIT_MS", "60000")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(
        child.try_wait().unwrap().is_none(),
        "the writer still waits"
    );
    drop(holder);
    let output = child.wait_with_output().unwrap();
    assert_eq!(outcome(&output), (0, vec![]));
    assert_eq!(status_of(&project, "c/README.md"), "current");
    let after: Vec<PathBuf> = project
        .tree_snapshot()
        .into_keys()
        .map(PathBuf::from)
        .collect();
    assert_eq!(after, before, "the lock leaves nothing in the worktree");
    // The other write commands take the same lock.
    for args in [
        vec!["render", "c/README.md"],
        vec![
            "invalidate",
            "doc:c/README.md",
            "--reason",
            "Check the page once more after the move.",
        ],
        vec!["init", "--apply"],
    ] {
        let output = project.run(&args);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn a_linked_worktree_does_not_wait_for_a_writer_in_the_main_one() {
    let project = shared();
    let (_parent, linked) = worktree(&project, "lane");
    let holder = std::fs::File::open(&project.root).unwrap();
    holder.lock().unwrap();
    let invalidate = |cwd: &Path| {
        let args = [
            "invalidate",
            "doc:c/README.md",
            "--reason",
            "Check that each worktree has its own lock.",
            "--format",
            "json",
        ];
        let output = project
            .command(cwd, &args)
            .env("MEMORIA_LOCK_WAIT_MS", "0")
            .output()
            .unwrap();
        outcome(&output)
    };
    assert_eq!(invalidate(&linked), (0, vec![]));
    assert_eq!(
        invalidate(&project.root),
        (3, vec!["state_busy".to_string()])
    );
}

#[test]
fn both_locks_share_one_wait() {
    use memoria_application::ports::{LockFailure, WriteCoordinator as _};
    use std::time::{Duration, Instant};
    let project = Project::empty_repo();
    let lock = project.write_lock();
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    // An older version holds its lock throughout; a newer one leaves the
    // project folder after three quarters of the wait.
    let _older = memoria_infrastructure::fs::lock_file(&lock).unwrap_or_else(|_| panic!("lock"));
    let newer = std::fs::File::open(&project.root).unwrap();
    newer.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        drop(newer);
    });
    let coordinator =
        memoria_infrastructure::LockFileCoordinator::new(project.root.clone(), lock.clone())
            .with_wait(Duration::from_millis(2000));
    let started = Instant::now();
    assert!(matches!(coordinator.lock(), Err(LockFailure::Busy)));
    let waited = started.elapsed();
    release.join().unwrap();
    assert!(waited >= Duration::from_millis(2000), "{waited:?}");
    assert!(
        waited < Duration::from_millis(3200),
        "one budget: {waited:?}"
    );
}

#[test]
fn an_invalid_lock_wait_is_a_usage_error_for_mutations_only() {
    let project = shared();
    let output = project
        .command(
            &project.root,
            &[
                "invalidate",
                "all",
                "--reason",
                "Invalid wait setting check.",
                "--format",
                "json",
            ],
        )
        .env("MEMORIA_LOCK_WAIT_MS", "soon")
        .output()
        .unwrap();
    assert_eq!(outcome(&output), (2, vec!["lock_wait_invalid".to_string()]));
    let read_only = project
        .command(&project.root, &["check"])
        .env("MEMORIA_LOCK_WAIT_MS", "soon")
        .output()
        .unwrap();
    assert_eq!(read_only.status.code(), Some(0));
}

/// A linked worktree with its own branch, created from the current commit.
fn worktree(project: &Project, name: &str) -> (tempfile::TempDir, PathBuf) {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().canonicalize().unwrap().join(name);
    let output = project.git(&["worktree", "add", "-q", "-b", name, path.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
    (parent, path)
}

#[test]
fn a_worktree_artifact_is_acknowledged_in_main_after_identical_integration() {
    let project = shared();
    let (_keep, wt) = worktree(&project, "worker-a");
    std::fs::write(wt.join("a/lib.rs"), "fn a() {}\nfn a2() {}\n").unwrap();
    project.git_in(&wt, &["add", "-A"]);
    project.git_in(&wt, &["commit", "-qm", "worker a"]);
    let packet = capture(&project, &wt, "a/README.md");
    let merged = project.git(&["merge", "-q", "--ff-only", "worker-a"]);
    assert!(merged.status.success(), "{merged:?}");
    // The worktree never acknowledged, so main's state is the only state.
    assert_eq!(
        ack_in(&project, &project.root, "a/README.md", &packet),
        (0, vec![])
    );
    assert_eq!(status_of(&project, "a/README.md"), "current");
}

#[test]
fn a_worktree_artifact_is_refused_when_the_integration_differs() {
    let project = shared();
    let (_keep, wt) = worktree(&project, "worker-a");
    std::fs::write(wt.join("a/lib.rs"), "fn a() {}\nfn a2() {}\n").unwrap();
    project.git_in(&wt, &["add", "-A"]);
    project.git_in(&wt, &["commit", "-qm", "worker a"]);
    let packet = capture(&project, &wt, "a/README.md");
    // Another change to a's scope lands in main first.
    project.write("a/other.rs", "fn other() {}\n");
    project.commit_all("other worker");
    let merged = project.git(&["merge", "-q", "--no-edit", "worker-a"]);
    assert!(merged.status.success(), "{merged:?}");
    assert_eq!(
        ack_in(&project, &project.root, "a/README.md", &packet),
        (3, vec!["snapshot_changed".to_string()])
    );
    let fresh = capture(&project, &project.root, "a/README.md");
    assert_eq!(
        ack_in(&project, &project.root, "a/README.md", &fresh),
        (0, vec![])
    );
}

/// `disjoint(2)` with the documented merge-driver setup. Two README.md files
/// own a folder each, and the root README covers every file at the root.
fn with_merge_driver() -> Project {
    let (project, _) = disjoint(2);
    project.write(
        ".gitattributes",
        "/memoria.lock -text diff=memoria merge=memoria\n",
    );
    // The root README covers the new file, as the guide says.
    assert_eq!(project.pending(), ["README.md"]);
    project.ack_ok("README.md");
    project.commit_all("merge driver");
    let driver = format!("'{}' state merge-driver %O %A %B", memoria_bin());
    project.git(&["config", "merge.memoria.driver", &driver]);
    project
}

/// Add a source in a worktree, review the documents there, and commit both.
fn review_on_branch(project: &Project, cwd: &Path, source: &str, documents: &[&str]) {
    let path = cwd.join(source);
    std::fs::write(path, format!("// {source}\n")).unwrap();
    for document in documents {
        let packet = capture(project, cwd, document);
        assert_eq!(ack_in(project, cwd, document, &packet), (0, vec![]));
    }
    project.git_in(cwd, &["add", "-A"]);
    project.git_in(cwd, &["commit", "-qm", source]);
}

/// Run a Git command that may fail, and return its status and output.
fn try_git(project: &Project, cwd: &Path, args: &[&str]) -> Output {
    let mut command = project.isolated_command("git");
    command.arg("-C").arg(cwd).args(args).output().unwrap()
}

fn unmerged(project: &Project) -> String {
    stdout(&project.git(&["diff", "--name-only", "--diff-filter=U"]))
}

/// Two worktrees. Each one reviews its own folder and the shared root README.
fn two_reviewed_branches(project: &Project) -> Vec<(tempfile::TempDir, PathBuf)> {
    let one = worktree(project, "one");
    let two = worktree(project, "two");
    review_on_branch(project, &one.1, "d01/new.rs", &["d01/README.md"]);
    review_on_branch(project, &one.1, "one.rs", &["README.md"]);
    review_on_branch(project, &two.1, "d02/new.rs", &["d02/README.md"]);
    review_on_branch(project, &two.1, "two.rs", &["README.md"]);
    vec![one, two]
}

#[test]
fn reviews_from_two_worktrees_merge_and_only_new_combinations_stay_pending() {
    let project = with_merge_driver();
    let _keep = two_reviewed_branches(&project);
    project.git(&["merge", "-q", "--ff-only", "one"]);

    // Without the driver, Git stops on the lock alone.
    let driver = stdout(&project.git(&["config", "merge.memoria.driver"]));
    project.git(&["config", "--unset", "merge.memoria.driver"]);
    let stopped = try_git(&project, &project.root, &["merge", "--no-edit", "two"]);
    assert_ne!(stopped.status.code(), Some(0));
    assert_eq!(unmerged(&project), "memoria.lock\n");
    project.git(&["merge", "--abort"]);

    project.git(&["config", "merge.memoria.driver", driver.trim_end()]);
    let merged = try_git(&project, &project.root, &["merge", "--no-edit", "two"]);
    assert_eq!(merged.status.code(), Some(0), "{merged:?}");
    // Each folder keeps the review from its branch. Nobody reviewed the root
    // README with both new files, so `check` still fails on it.
    assert_eq!(project.pending(), ["README.md"]);
    assert_eq!(project.json(&["check"]).0, 1);
    project.ack_ok("README.md");
    assert_eq!(project.json(&["check"]).0, 0);
}

#[test]
fn a_rebase_keeps_the_same_reviews_as_a_merge() {
    let project = with_merge_driver();
    let worktrees = two_reviewed_branches(&project);
    project.git(&["merge", "-q", "--ff-only", "one"]);
    let rebased = try_git(&project, &worktrees[1].1, &["rebase", "-q", "one"]);
    assert_eq!(rebased.status.code(), Some(0), "{rebased:?}");
    project.git(&["merge", "-q", "--ff-only", "two"]);
    assert_eq!(project.pending(), ["README.md"]);
}

#[test]
fn a_merge_keeps_a_request_that_one_branch_raised() {
    let project = with_merge_driver();
    let (_keep, one) = worktree(&project, "one");
    review_on_branch(&project, &one, "d01/new.rs", &["d01/README.md"]);
    let raised = project.json(&[
        "invalidate",
        "doc:d01/README.md",
        "--reason",
        "The retry policy changed for every folder",
    ]);
    assert_eq!(raised.0, 0);
    project.commit_all("request");
    let merged = try_git(&project, &project.root, &["merge", "--no-edit", "one"]);
    assert_eq!(merged.status.code(), Some(0), "{merged:?}");
    // The branch reviewed the merged files, but it never saw the request.
    assert_eq!(project.pending(), ["d01/README.md"]);
    assert_eq!(project.json(&["check"]).0, 1);
}

#[test]
fn two_requests_with_one_id_leave_the_ordinary_conflict() {
    let project = with_merge_driver();
    let (_keep, one) = worktree(&project, "one");
    let request = |cwd: &Path, scope: &str, reason: &str| {
        let output = project.run_in(cwd, &["invalidate", scope, "--reason", reason]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        project.git_in(cwd, &["commit", "-qam", reason]);
    };
    request(&one, "doc:d01/README.md", "The retry policy changed");
    request(
        &project.root,
        "doc:d02/README.md",
        "The size limits changed",
    );
    let ours = project.state();
    let stopped = try_git(&project, &project.root, &["merge", "--no-edit", "one"]);
    assert_eq!(stopped.status.code(), Some(1), "{stopped:?}");
    assert!(
        stderr(&stopped).contains("state_merge_refused"),
        "{stopped:?}"
    );
    assert_eq!(unmerged(&project), "memoria.lock\n");
    assert_eq!(project.state(), ours);
}

#[test]
fn the_merge_driver_keeps_git_output_clean() {
    let project = with_merge_driver();
    let _keep = two_reviewed_branches(&project);
    let output = try_git(
        &project,
        &project.root,
        &["merge-tree", "--write-tree", "one", "two"],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    // The result tree is the only line on stdout.
    let text = stdout(&output);
    let tree = text.trim_end();
    assert!(
        tree.len() == 40 && tree.bytes().all(|b| b.is_ascii_hexdigit()),
        "{text}"
    );
}

#[test]
fn a_lock_conflict_without_the_driver_is_recovered_by_hand() {
    let (project, _) = disjoint(2);
    let request = |cwd: &Path, scope: &str, reason: &str| {
        let output = project.run_in(cwd, &["invalidate", scope, "--reason", reason]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        project.git_in(cwd, &["commit", "-qam", reason]);
    };
    let (_keep, one) = worktree(&project, "one");
    review_on_branch(&project, &one, "d01/new.rs", &["d01/README.md"]);
    request(&one, "doc:d02/README.md", "The retry policy changed");
    review_on_branch(&project, &project.root, "d02/new.rs", &["d02/README.md"]);
    request(&project.root, "doc:README.md", "The product name changed");
    let stopped = try_git(&project, &project.root, &["merge", "--no-edit", "one"]);
    assert_eq!(stopped.status.code(), Some(1), "{stopped:?}");
    assert_eq!(unmerged(&project), "memoria.lock\n");

    // Save the three versions outside the worktree, then compare each branch
    // with the common ancestor.
    let saved = tempfile::tempdir().unwrap();
    let version = |stage: u8| {
        let blob = project.git(&["show", &format!(":{stage}:memoria.lock")]);
        assert_eq!(blob.status.code(), Some(0), "{blob:?}");
        let path = saved.path().join(format!("{stage}.lock"));
        std::fs::write(&path, &blob.stdout).unwrap();
        path.to_str().unwrap().to_string()
    };
    let (base, ours, theirs) = (version(1), version(2), version(3));
    let changes = |side: &str| stdout(&project.run(&["state", "diff", &base, side]));
    assert!(changes(&ours).contains("reason: The product name changed"));
    let other = changes(&theirs);
    assert!(other.contains("scope: doc:d02/README.md"), "{other}");
    assert!(
        other.contains("reason: The retry policy changed"),
        "{other}"
    );

    // Memoria reads no project with an unmerged path, so the baseline is
    // staged before the missing request is created again.
    std::fs::copy(&ours, project.root.join("memoria.lock")).unwrap();
    let retry = [
        "invalidate",
        "doc:d02/README.md",
        "--reason",
        "The retry policy changed",
    ];
    let (code, refused) = project.json(&retry);
    assert_eq!(code, 4, "{refused:?}");
    assert_eq!(diagnostic_codes(&refused), vec!["git_unsupported"]);
    project.git(&["add", "memoria.lock"]);
    assert_eq!(project.json(&retry).0, 0);

    // Requests from both branches and the review that the baseline lacks are
    // all pending. After the reviews, the merge is complete.
    let mut pending = project.pending();
    pending.sort();
    assert_eq!(pending, ["README.md", "d01/README.md", "d02/README.md"]);
    for document in ["d01/README.md", "d02/README.md", "README.md"] {
        project.ack_ok(document);
    }
    assert_eq!(project.json(&["check"]).0, 0);
    project.git(&["add", "memoria.lock"]);
    project.git(&["commit", "-qm", "merge"]);
    assert_eq!(unmerged(&project), "");
}

#[test]
fn state_help_links_the_conflict_recovery() {
    let project = Project::empty_repo();
    let help = stdout(&project.run(&["state", "--help"]));
    let link = format!(
        "blob/v{}/docs/state.md#recover-from-a-merge-conflict",
        env!("CARGO_PKG_VERSION")
    );
    assert!(help.contains(&link), "{help}");
}

#[test]
fn git_diff_shows_a_readable_lock_after_the_documented_setup() {
    let project = with_merge_driver();
    let reason = "The retry policy changed";
    let raised = project.json(&["invalidate", "doc:d01/README.md", "--reason", reason]);
    assert_eq!(raised.0, 0);
    let diff = |options: &[&str]| {
        let args = [&["diff"], options, &["--", "memoria.lock"]].concat();
        let output = try_git(&project, &project.root, &args);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        stdout(&output)
    };
    // A clone without the setting keeps the ordinary output.
    assert!(diff(&[]).contains("Binary files"), "{}", diff(&[]));

    let textconv = format!("'{}' state inspect --file", memoria_bin());
    project.git(&["config", "diff.memoria.textconv", &textconv]);
    let text = diff(&[]);
    let added = |line: &str| line.starts_with('+') && line.contains(reason);
    assert!(text.lines().any(added), "{text}");
    // Every changed line comes from the lock, not from the path Git passed.
    assert!(!text.contains("State file"), "{text}");
    assert!(diff(&["--no-textconv"]).contains("Binary files"));
    // `git show` still returns the stored bytes, which recovery depends on.
    project.git(&["add", "memoria.lock"]);
    let stored = project.git(&["show", ":0:memoria.lock"]);
    assert_eq!(stored.stdout, project.state());
}
