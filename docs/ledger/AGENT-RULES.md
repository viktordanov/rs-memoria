# Project rules

## Work on one effort

Only the lead edits the [ledger](LEDGER.md) on `main`. Assign IDs in
sequence from 001. Never reuse an ID. Record the intent, observable checks, dated
evidence and one next action with an actor. Label inferred checks as
proposals. Keep failed checks separate from checks nobody ran.

Start implementation in `../rs-memoria-worktrees/ledger-NNN-shortname`
on `ledger/NNN-shortname`. Record the base and return evidence to the lead.
Keep durable decisions in the [model](../design/model.md). Use the
[research brief](RESEARCH.md) for experiments.

## Check the change

1. Read the [writing guide](../development/writing-guide.md) and effective
   guidance before documentation edits. Use the [canonical skill](../../skills/memoria/SKILL.md)
   for review. Keep saved artifacts outside the checkout.
2. For documentation changes, run the [documentation job](../../.github/workflows/acceptance.yml)
   with the pinned Rust toolchain. It tests examples against the CLI:

   ```sh
   cargo nextest run --locked --test integration --no-fail-fast -E 'test(/^cookbook_/) | test(/^guidance::/) | test(/^sections::/)'
   cargo build --locked --bin memoria
   ./target/debug/memoria lint
   ./target/debug/memoria check
   ```

3. For code, fixtures or the shipped skill, use the [full development checks](../../README.md#repository-map).
   The workflow defines which suite applies.
4. Keep each commit scoped. Use a conventional subject such as `docs(ledger): record the trial`.
   Include the generated `memoria.lock` with the changes it records.
   Never edit the lock or a managed import by hand.

For a separate worktree, follow the [worktree review procedure](../workflow.md#separate-git-worktrees).
Merge, publication, installation and release require separate instructions.
