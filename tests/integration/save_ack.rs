//! `memoria review <DOCUMENT> --save <DIR>` and `memoria ack --packet` with
//! the token derived from the saved artifact (plan §8).

use crate::common;

use std::fs;
use std::path::{Path, PathBuf};

use common::*;
use memoria_infrastructure::json::Json;

const DOC: &str = "src/corpus/README.md";

fn pending_project() -> Project {
    let project = Project::seed();
    project.baseline();
    project.commit_all("baseline");
    project.append("src/corpus/types.rs", "// pending change\n");
    project
}

fn save(project: &Project, dir: &Path, extra: &[&str]) -> (i32, Json) {
    let mut args = vec!["review", DOC, "--save", dir.to_str().unwrap()];
    args.extend_from_slice(extra);
    project.json(&args)
}

fn saved_path(receipt: &Json) -> PathBuf {
    PathBuf::from(get_str(receipt, &["data", "path"]))
}

fn ack_saved(project: &Project, packet: &Path, token: Option<&str>) -> (i32, Json) {
    let mut args = vec![
        "ack",
        DOC,
        "--packet",
        packet.to_str().unwrap(),
        "--reviewer",
        "fixture",
        "--result",
        "no-update",
        "--note",
        NOTE,
    ];
    if let Some(token) = token {
        args.push("--token");
        args.push(token);
    }
    project.json(&args)
}

#[test]
fn saved_bytes_equal_stdout_and_ack_needs_no_token() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let stdout_bytes = project.run(&["review", DOC, "--format", "json"]).stdout;
    let tree = project.tree_snapshot();
    let (code, receipt) = save(&project, outside.path(), &[]);
    // Review writes nothing to the project.
    assert_eq!(project.tree_snapshot(), tree);
    assert_eq!(code, 0, "{receipt:?}");
    assert_eq!(
        get_str(&receipt, &["data", "kind"]),
        "saved_review_artifact"
    );
    assert_eq!(get_str(&receipt, &["data", "artifact_kind"]), "manifest");
    assert_eq!(get_str(&receipt, &["data", "document"]), DOC);
    assert_eq!(get_str(&receipt, &["data", "document_kind"]), "readme");
    let path = saved_path(&receipt);
    assert!(path.starts_with(outside.path().canonicalize().unwrap()));
    let token = get_str(&receipt, &["data", "token"]).to_string();
    assert_eq!(
        path.file_name().unwrap().to_str().unwrap(),
        format!("memoria-manifest-src_corpus_README.md-{}.json", &token[5..])
    );
    // The saved bytes are exactly the stdout bytes for the same snapshot.
    assert_eq!(fs::read(&path).unwrap(), stdout_bytes);
    assert_eq!(
        get_u64(&receipt, &["data", "bytes"]),
        stdout_bytes.len() as u64
    );
    let artifact = parse_json(&stdout_bytes);
    assert_eq!(
        get_str(&receipt, &["data", "artifact_digest"]),
        get_str(&artifact, &["data", "artifact_digest"])
    );
    assert!(get_str(&receipt, &["data", "ack_command"]).contains("--packet"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // A second save of the same snapshot never clobbers: it takes a suffix.
    let (code, again) = save(&project, outside.path(), &[]);
    assert_eq!(code, 0);
    assert!(get_str(&again, &["data", "path"]).ends_with("-2.json"));
    assert_eq!(fs::read(&path).unwrap(), stdout_bytes);
    let (code, acked) = ack_saved(&project, &path, None);
    assert_eq!(code, 0, "{acked:?}");
    assert_eq!(get_str(&acked, &["data", "token_source"]), "artifact");
    assert_eq!(project.status_label(DOC), "current");
}

#[test]
fn the_human_view_names_the_saved_file() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let output = project.run(&["review", DOC, "--save", outside.path().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(
        text.starts_with(&format!("Review {DOC} — README, pending since revision")),
        "{text}"
    );
    assert!(text.contains("\nSaved: "), "{text}");
    assert!(
        text.contains("memoria ack src/corpus/README.md --packet"),
        "{text}"
    );
}

#[test]
fn a_full_export_saves_and_acknowledges_too() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (code, receipt) = save(&project, outside.path(), &["--full"]);
    assert_eq!(code, 0, "{receipt:?}");
    assert_eq!(get_str(&receipt, &["data", "artifact_kind"]), "full");
    let path = saved_path(&receipt);
    assert!(
        path.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("memoria-full-")
    );
    let saved = parse_json(&fs::read(&path).unwrap());
    assert_eq!(get_u64(&saved, &["data", "packet_version"]), 5);
    assert_eq!(
        get_str(&receipt, &["data", "artifact_digest"]),
        get_str(&saved, &["data", "packet_digest"])
    );
    let (code, acked) = ack_saved(&project, &path, None);
    assert_eq!(code, 0, "{acked:?}");
}

#[test]
fn destinations_inside_the_worktree_are_refused() {
    let project = pending_project();
    fs::create_dir_all(project.root.join("ignored-out")).unwrap();
    project.write(".gitignore", "ignored-out/\n");
    fs::create_dir_all(project.root.join("src/sub")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let mut destinations: Vec<PathBuf> = vec![
        project.root.clone(),
        project.root.join("."),
        project.root.join("src/sub"),
        project.root.join("ignored-out"),
        project.root.join(".git"),
    ];
    #[cfg(unix)]
    {
        let link = outside.path().join("into-project");
        std::os::unix::fs::symlink(&project.root, &link).unwrap();
        destinations.push(link);
    }
    let before = project.tree_snapshot();
    for destination in destinations {
        let (code, value) = save(&project, &destination, &[]);
        assert_eq!(code, 2, "{destination:?}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["save_destination_in_project"],
            "{destination:?}"
        );
        let Json::Array(diagnostics) = get(&value, &["diagnostics"]) else {
            panic!()
        };
        assert!(get_str(&diagnostics[0], &["message"]).contains("mktemp -d"));
    }
    assert_eq!(project.tree_snapshot(), before, "nothing was written");
    // A relative destination resolves against the invocation directory.
    let output = project.run_in(
        &project.root.join("src"),
        &["review", DOC, "--save", "sub", "--format", "json"],
    );
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn missing_file_and_unwritable_destinations() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("a-file");
    fs::write(&file, "x").unwrap();
    for destination in [
        file.clone(),
        file.join("below"),
        outside.path().join("absent/../elsewhere"),
    ] {
        let (code, value) = save(&project, &destination, &[]);
        assert_eq!(code, 2, "{destination:?}: {value:?}");
        assert_eq!(diagnostic_codes(&value), vec!["save_destination_invalid"]);
    }
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let readonly = outside.path().join("readonly");
        fs::create_dir(&readonly).unwrap();
        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores directory permissions; the case is meaningless there.
        let writable = fs::write(readonly.join("probe"), "x").is_ok();
        if !writable {
            let (code, value) = save(&project, &readonly, &[]);
            assert_eq!(code, 4, "{value:?}");
            assert_eq!(diagnostic_codes(&value), vec!["save_failed"]);
        }
        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn a_missing_destination_is_created_outside_the_project_only() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let destination = outside.path().join("reviews/today");
    let (code, receipt) = save(&project, &destination, &[]);
    assert_eq!(code, 0, "{receipt:?}");
    let path = saved_path(&receipt);
    assert_eq!(
        path.parent().unwrap(),
        destination.canonicalize().unwrap(),
        "the receipt names the created folder"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for folder in [&destination, &outside.path().join("reviews")] {
            let mode = fs::metadata(folder).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{folder:?}: only the owner reads reviews");
        }
    }
    let (code, acked) = ack_saved(&project, &path, None);
    assert_eq!(code, 0, "{acked:?}");

    // A missing folder inside the worktree is refused before it is created,
    // also when a symlink outside leads there.
    let project = pending_project();
    let mut inside = vec![
        project.root.join("reviews"),
        project.root.join(".git/reviews/today"),
    ];
    #[cfg(unix)]
    {
        let link = outside.path().join("into-project");
        std::os::unix::fs::symlink(&project.root, &link).unwrap();
        inside.push(link.join("reviews"));
    }
    let before = project.tree_snapshot();
    for destination in inside {
        let (code, value) = save(&project, &destination, &[]);
        assert_eq!(code, 2, "{destination:?}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["save_destination_in_project"],
            "{destination:?}"
        );
        assert!(!destination.exists(), "{destination:?}");
    }
    assert_eq!(project.tree_snapshot(), before);
    // A dangling symlink is not a missing folder.
    #[cfg(unix)]
    {
        let dangling = outside.path().join("dangling");
        std::os::unix::fs::symlink(outside.path().join("nowhere"), &dangling).unwrap();
        let (code, value) = save(&project, &dangling, &[]);
        assert_eq!(code, 2);
        assert_eq!(diagnostic_codes(&value), vec!["save_destination_invalid"]);
        assert!(!outside.path().join("nowhere").exists());
    }
}

#[test]
fn a_refused_note_names_its_length_and_the_limit() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (_, receipt) = save(&project, outside.path(), &[]);
    let path = saved_path(&receipt);
    let ack = |note: &str| {
        let (code, value) = project.json(&[
            "ack",
            DOC,
            "--packet",
            path.to_str().unwrap(),
            "--reviewer",
            "fixture",
            "--result",
            "no-update",
            "--note",
            note,
        ]);
        let message = match get(&value, &["diagnostics"]) {
            Json::Array(items) if !items.is_empty() => get_str(&items[0], &["message"]).to_string(),
            _ => String::new(),
        };
        (code, message)
    };
    let long = "Checked every source. ".repeat(60);
    assert_eq!(
        ack(&long),
        (2, "note has 1319 characters; the limit is 1000".to_string())
    );
    assert_eq!(
        ack("too short"),
        (2, "note has 9 characters; it needs at least 12".to_string())
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_at_the_final_name_is_never_followed() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (_, receipt) = save(&project, outside.path(), &[]);
    let path = saved_path(&receipt);
    let name = path.file_name().unwrap().to_owned();
    fs::remove_file(&path).unwrap();
    let target = outside.path().join("victim.txt");
    std::os::unix::fs::symlink(&target, outside.path().join(&name)).unwrap();
    let (code, receipt) = save(&project, outside.path(), &[]);
    assert_eq!(code, 0);
    assert!(get_str(&receipt, &["data", "path"]).ends_with("-2.json"));
    assert!(!target.exists(), "the symlink target was never written");
}

#[test]
fn collisions_are_bounded() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (_, receipt) = save(&project, outside.path(), &[]);
    let first = saved_path(&receipt);
    let stem = first
        .to_str()
        .unwrap()
        .trim_end_matches(".json")
        .to_string();
    for n in 2..=99 {
        fs::write(format!("{stem}-{n}.json"), "taken").unwrap();
    }
    let (code, value) = save(&project, outside.path(), &[]);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["save_name_exhausted"]);
}

#[test]
fn a_limit_refusal_writes_nothing() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (code, value) = save(&project, outside.path(), &["--max-bytes", "1"]);
    assert_ne!(code, 0, "{value:?}");
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn save_requires_one_document() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (code, value) = project.json(&["review", "--save", outside.path().to_str().unwrap()]);
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&value), vec!["save_requires_document"]);
}

#[test]
fn ack_refusals_leave_state_unchanged() {
    let project = pending_project();
    let outside = tempfile::tempdir().unwrap();
    let (_, receipt) = save(&project, outside.path(), &[]);
    let path = saved_path(&receipt);
    let token = get_str(&receipt, &["data", "token"]).to_string();
    let before = project.state();

    // A token that does not match the artifact.
    let forged = format!("mrv3.{}", "0".repeat(16));
    let (code, value) = ack_saved(&project, &path, Some(&forged));
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&value), vec!["token_mismatch"]);

    // A tampered artifact fails its integrity check.
    let mut tampered = parse_json(&fs::read(&path).unwrap());
    set_path(
        &mut tampered,
        &["data", "token"],
        Json::String(forged.clone()),
    );
    let tampered_path = outside.path().join("tampered.json");
    fs::write(
        &tampered_path,
        memoria_infrastructure::json::to_pretty(&tampered),
    )
    .unwrap();
    let (code, value) = ack_saved(&project, &tampered_path, None);
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&value), vec!["packet_integrity_failed"]);

    // The receipt is not an artifact.
    let receipt_path = outside.path().join("receipt.json");
    fs::write(
        &receipt_path,
        memoria_infrastructure::json::to_pretty(&receipt),
    )
    .unwrap();
    let (code, value) = ack_saved(&project, &receipt_path, None);
    assert_eq!(code, 2, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["packet_schema_invalid"]);

    // A different document.
    let (code, value) = project.json(&[
        "ack",
        "README.md",
        "--packet",
        path.to_str().unwrap(),
        "--reviewer",
        "fixture",
        "--result",
        "no-update",
        "--note",
        NOTE,
    ]);
    assert_eq!(code, 2);
    assert_eq!(diagnostic_codes(&value), vec!["packet_document_mismatch"]);

    // A source that changed after the save.
    project.append("src/corpus/types.rs", "// after the save\n");
    let (code, value) = ack_saved(&project, &path, None);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["snapshot_changed"]);
    assert_eq!(project.state(), before);

    // Guidance that changed after the save is a conflict too.
    let (_, receipt) = save(&project, outside.path(), &[]);
    let fresh = saved_path(&receipt);
    project.write(
        "src/corpus/README.memoria.toml",
        "[documentation]\nguidance = [\"Explain every public type.\"]\n",
    );
    let (code, value) = ack_saved(&project, &fresh, None);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(project.state(), before);

    // An explicit matching token still works, from stdin.
    project.remove("src/corpus/README.memoria.toml");
    let (_, receipt) = save(&project, outside.path(), &[]);
    let bytes = fs::read(saved_path(&receipt)).unwrap();
    let explicit = get_str(&receipt, &["data", "token"]).to_string();
    let output = project.run_stdin(
        &[
            "ack",
            DOC,
            "--packet",
            "-",
            "--token",
            &explicit,
            "--reviewer",
            "fixture",
            "--result",
            "no-update",
            "--note",
            NOTE,
            "--format",
            "json",
        ],
        &bytes,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(
        get_str(&parse_json(&output.stdout), &["data", "token_source"]),
        "argument"
    );
    let _ = token;
}

#[test]
fn an_edit_to_any_section_guide_after_saving_refuses_acknowledgement() {
    for guide in [
        // The guide of the suggested section.
        "docs/templates/agent-commands.md",
        // The guide of a section that the review does not suggest.
        "docs/templates/agent-rules.md",
    ] {
        let project = Project::agent_instructions();
        project.append("justfile", "\nlint:\n    cargo clippy\n");
        let (packet, token) = project.review_packet("AGENTS.md");
        let state = project.state();
        project.append(guide, "One more rule.\n");
        let (code, value) = project.ack_json("AGENTS.md", &packet, &token, "no-update", NOTE);
        assert_eq!(code, 3, "{guide}: {value:?}");
        assert_eq!(
            diagnostic_codes(&value),
            vec!["guidance_changed"],
            "{guide}"
        );
        assert_eq!(project.state(), state, "{guide}: no state write");
        // A fresh artifact acknowledges.
        let (packet, token) = project.review_packet("AGENTS.md");
        let output = project.ack("AGENTS.md", &packet, &token, "no-update", NOTE);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
}

/// The token that the human review view prints in its `ack` line.
fn printed_token(project: &Project, document: &str) -> String {
    let view = stdout(&project.run(&["review", document]));
    let line = view
        .lines()
        .find(|line| line.contains("Record the result: memoria ack"))
        .unwrap_or_else(|| panic!("no ack line: {view}"));
    let start = line.find("mrv3.").expect("the line carries the token");
    line[start..start + 21].to_string()
}

fn ack_with_token(project: &Project, document: &str, token: &str) -> (i32, Json) {
    project.json(&[
        "ack",
        document,
        "--token",
        token,
        "--reviewer",
        "fixture",
        "--note",
        "The text still matches the changed source.",
    ])
}

#[test]
fn the_printed_token_acknowledges_without_a_saved_file() {
    let project = Project::seed();
    project.baseline();
    let document = "src/execution/README.md";
    project.append("src/execution/runner.rs", "// change\n");
    let token = printed_token(&project, document);
    // Anything that changes after the review refuses the token.
    let state = project.state();
    project.append("src/execution/runner.rs", "// later change\n");
    let (code, value) = ack_with_token(&project, document, &token);
    assert_eq!(code, 3);
    assert_eq!(diagnostic_codes(&value), vec!["snapshot_changed"]);
    assert_eq!(project.state(), state, "nothing was written");
    // A fresh token records the review and names what is left.
    let token = printed_token(&project, document);
    let (code, value) = ack_with_token(&project, document, &token);
    assert_eq!(code, 0);
    assert_eq!(
        get_u64(&value, &["data", "pending_documents"]),
        project.pending().len() as u64
    );
    assert!(!project.pending().contains(&document.to_string()));
    // The same token cannot be used twice.
    let state = project.state();
    let (code, value) = ack_with_token(&project, document, &token);
    assert_eq!(code, 3);
    assert_eq!(diagnostic_codes(&value), vec!["revision_conflict"]);
    assert_eq!(project.state(), state);
    // Not even after a later change made the document pending again.
    project.append("src/execution/runner.rs", "// after the record\n");
    let (code, value) = ack_with_token(&project, document, &token);
    assert_eq!(code, 3);
    assert_eq!(diagnostic_codes(&value), vec!["revision_conflict"]);
    assert_eq!(project.state(), state);
}

/// A provider that needs a review stops the token as it stops an artifact:
/// a conflict, with the command that ends the wait.
#[test]
fn a_token_behind_a_pending_provider_is_a_conflict() {
    let project = Project::seed();
    project.baseline();
    let consumer = "README.md";
    project.append(consumer, "\nOne more fact.\n");
    let token = printed_token(&project, consumer);
    let provider = "src/execution/README.md";
    let request = format!("doc:{provider}");
    let reason = "Explain the retry limit after the decision.";
    assert_eq!(
        project
            .json(&["invalidate", &request, "--reason", reason])
            .0,
        0
    );
    let (code, value) = ack_with_token(&project, consumer, &token);
    assert_eq!(code, 3, "{value:?}");
    assert_eq!(diagnostic_codes(&value), vec!["dependencies_pending"]);
    let Json::Array(diagnostics) = get(&value, &["diagnostics"]) else {
        panic!("{value:?}")
    };
    let message = get_str(&diagnostics[0], &["message"]);
    assert!(
        message.contains("Next: `memoria review src/execution/README.md`"),
        "{message}"
    );
}

/// A token `ack` reads the project only after it holds the write lock, so
/// other writers delay it and never make it fail.
#[test]
fn a_token_acknowledgement_waits_for_a_writer_that_changes_the_lock() {
    let project = Project::seed();
    project.baseline();
    let document = "src/execution/README.md";
    project.append("src/execution/runner.rs", "// change\n");
    let token = printed_token(&project, document);
    let state = project.state();
    let path = project.root.join("memoria.lock");
    let lock = project.write_lock();
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let guard = memoria_infrastructure::fs::lock_file(&lock).unwrap_or_else(|_| panic!("lock"));
    let mut child = project
        .command(
            &project.root,
            &[
                "ack",
                document,
                "--token",
                &token,
                "--reviewer",
                "fixture",
                "--note",
                "The text still matches the changed source.",
                "--format",
                "json",
            ],
        )
        .env("MEMORIA_LOCK_WAIT_MS", "20000")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // The writer that holds the lock keeps replacing the state.
    let end = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    let mut turn = 0u32;
    while std::time::Instant::now() < end {
        turn += 1;
        fs::write(&path, format!("writing {turn}")).unwrap();
        assert!(child.try_wait().unwrap().is_none(), "ack did not wait");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    fs::write(&path, &state).unwrap();
    drop(guard);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
}

#[test]
fn a_token_does_not_cover_a_request_raised_after_the_review() {
    let project = Project::seed();
    project.baseline();
    let document = "src/execution/README.md";
    project.append("src/execution/runner.rs", "// change\n");
    let token = printed_token(&project, document);
    let request = format!("doc:{document}");
    let reason = "Explain the retry limit after the decision.";
    assert_eq!(
        project
            .json(&["invalidate", &request, "--reason", reason])
            .0,
        0
    );
    let (code, value) = ack_with_token(&project, document, &token);
    assert_eq!(code, 3);
    assert_eq!(diagnostic_codes(&value), vec!["snapshot_changed"]);
}

#[test]
fn the_recorded_result_follows_the_bytes_and_not_the_flag() {
    let project = Project::seed();
    project.baseline();
    let document = "src/execution/README.md";
    let record = |project: &Project, extra: &[&str]| {
        let token = printed_token(project, document);
        let mut args = vec![
            "ack",
            document,
            "--token",
            &token,
            "--reviewer",
            "fixture",
            "--note",
            "The text matches the changed source.",
        ];
        args.extend_from_slice(extra);
        let (code, value) = project.json(&args);
        assert_eq!(code, 0);
        get_str(&value, &["data", "result"]).to_string()
    };
    project.append("src/execution/runner.rs", "// one\n");
    assert_eq!(record(&project, &["--result", "updated"]), "no-update");
    project.append(document, "\nOne more fact.\n");
    assert_eq!(record(&project, &["--result", "no-update"]), "updated");
    project.append("src/execution/runner.rs", "// two\n");
    assert_eq!(record(&project, &[]), "no-update");
}

/// Change an export, review its provider, and render the consumer.
fn render_a_changed_export(project: &Project) {
    let provider = "src/execution/README.md";
    let consumer = "README.md";
    let text = project.read_string(provider);
    let marker = text
        .lines()
        .find(|line| line.starts_with("<!-- memoria:export"))
        .expect("the provider has an export");
    project.write(
        provider,
        text.replace(marker, &format!("{marker}\nOne new sentence.")),
    );
    project.ack_ok(provider);
    assert_eq!(project.run(&["render"]).status.code(), Some(0));
    for pending in project.pending() {
        if pending != consumer {
            project.ack_ok(&pending);
        }
    }
}

fn recorded_result(project: &Project, document: &str, stated: Option<&str>) -> String {
    let token = printed_token(project, document);
    let mut args = vec![
        "ack",
        document,
        "--token",
        &token,
        "--reviewer",
        "fixture",
        "--note",
        "The new summary fits the text around it.",
    ];
    if let Some(stated) = stated {
        args.extend(["--result", stated]);
    }
    let (code, value) = project.json(&args);
    assert_eq!(code, 0, "{value:?}");
    get_str(&value, &["data", "result"]).to_string()
}

/// A rendered import changes the document's hash, although nobody edited the
/// text. The text around the imports answers, when Git has the reviewed one.
#[test]
fn a_rendered_import_is_not_an_edit_of_the_document() {
    let project = Project::seed();
    project.baseline();
    project.commit_all("baseline");
    render_a_changed_export(&project);
    assert_eq!(
        recorded_result(&project, "README.md", Some("updated")),
        "no-update"
    );

    let project = Project::seed();
    project.baseline();
    project.commit_all("baseline");
    render_a_changed_export(&project);
    project.append("README.md", "\nA new paragraph of the author.\n");
    assert_eq!(
        recorded_result(&project, "README.md", Some("no-update")),
        "updated"
    );
}

/// Without the reviewed text in Git, only the reviewer can answer it.
#[test]
fn a_rendered_import_without_history_leaves_the_result_to_the_reviewer() {
    let project = Project::seed();
    project.baseline();
    render_a_changed_export(&project);
    assert_eq!(
        recorded_result(&project, "README.md", Some("no-update")),
        "no-update"
    );
}

/// A new import block is an edit, with or without the reviewed text in Git.
#[test]
fn a_new_import_is_recorded_as_an_update() {
    let project = Project::seed();
    project.baseline();
    let text = project.read_string("README.md");
    let marker = text
        .lines()
        .find(|line| line.starts_with("<!-- memoria:import"))
        .expect("the consumer has an import")
        .to_string();
    let start = text.find(&marker).unwrap();
    let close = "<!-- /memoria:import -->\n";
    let end = start + text[start..].find(close).unwrap() + close.len();
    let mut without = text.clone();
    without.replace_range(start..end, "");
    project.write("README.md", without);
    assert_eq!(
        recorded_result(&project, "README.md", Some("no-update")),
        "updated"
    );
}

#[test]
fn ack_needs_a_token_or_a_packet() {
    let project = Project::seed();
    let output = project.run(&["ack", "README.md", "--note", "A note without a review."]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("--token"), "{}", stderr(&output));
}
