//! The project model cookbook: each area README exports what its code
//! promises, and one page imports the promises and explains why they fit
//! together. Every file block and output block on the page comes from this
//! real run.

use crate::common;

use std::fs;

use common::*;

const PAGE: &str = "docs/cookbooks/project-model/README.md";
const MODEL: &str = "docs/model.md";
const HOLDS: &str = "src/holds/README.md";
const LOANS: &str = "src/loans/README.md";

fn replace(project: &Project, path: &str, from: &str, to: &str) {
    let text = project.read_string(path);
    assert!(text.contains(from), "{path}: {from}");
    project.write(path, text.replace(from, to));
}

#[test]
fn the_project_model_cookbook_matches_a_real_run() {
    let page = fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(PAGE))
        .unwrap_or_default();
    let print = std::env::var_os("MEMORIA_PRINT_COOKBOOK").is_some();
    let mut captured: Vec<(&str, String)> = Vec::new();

    let project = Project::seed_from("project-model");
    project.canonical_loop();
    let (code, value) = project.json(&["check"]);
    assert_eq!(code, 0, "check failed: {value:?}");
    project.commit_all("baseline");
    if !print {
        for path in [HOLDS, "src/holds/hold.rs", MODEL] {
            assert_eq!(
                format!("{}\n", cookbook_block(&page, "file", path)),
                project.read_string(path),
                "{path}"
            );
        }
    }
    captured.push(("graph", cookbook_run(&project, &["graph"])));

    // Scenario 1: a code change that keeps the promise.
    project.append(
        "src/loans/loan.rs",
        "\n/// The day a loan ends, counted from the day it starts.\npub fn due_day(start: u32) -> u32 {\n    start + LOAN_DAYS\n}\n",
    );
    captured.push(("kept-plan", cookbook_run(&project, &["review"])));
    assert_eq!(project.pending(), vec![LOANS]);
    cookbook_review_and_ack(
        &project,
        LOANS,
        "The new due_day function uses the same 21 days, so the promise holds.",
    );
    captured.push(("kept-done", cookbook_run(&project, &["review"])));
    project.commit_all("due day");

    // Scenario 2: a code change that breaks a promise, and with it a reason
    // on the model page.
    replace(
        &project,
        "src/holds/hold.rs",
        "SHELF_DAYS: u32 = 7;",
        "SHELF_DAYS: u32 = 3;",
    );
    assert_eq!(project.pending(), vec![HOLDS]);
    replace(&project, HOLDS, "for 7 days", "for 3 days");
    captured.push(("changed-plan", cookbook_run(&project, &["review"])));
    cookbook_review_and_ack(
        &project,
        HOLDS,
        "SHELF_DAYS is 3 now, and the promise states 3 days.",
    );
    cookbook_run(&project, &["render"]);
    captured.push(("review-model", cookbook_run(&project, &["review", MODEL])));
    replace(
        &project,
        MODEL,
        "It still includes a weekend, because many members can visit only then.",
        "It can miss a weekend, so a member who can visit only then can lose the hold.",
    );
    let (_, ack) = cookbook_review_and_ack(
        &project,
        MODEL,
        "Three days can miss a weekend, so the reason for the shelf time changed.",
    );
    captured.push(("ack-model", ack));
    captured.push(("check", cookbook_run(&project, &["check"])));
    project.commit_all("three days");

    // Scenario 3: the reasoning changes, and no promise does.
    project.append(
        MODEL,
        "\nStacks takes no payment for a hold, because a fee would keep some members away.\n",
    );
    assert_eq!(project.pending(), vec![MODEL]);

    for (key, text) in &captured {
        if print {
            println!("<<<{key}\n{text}\n>>>");
        } else {
            assert_eq!(&cookbook_block(&page, "output", key), text, "{key}");
        }
    }
}
