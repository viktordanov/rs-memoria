---
name: memoria
description: Review and acknowledge project documentation with the Memoria CLI in projects that contain memoria.toml. Use when Memoria reports pending reviews, when memoria check or memoria lint fails, when imports need rendering, when guidance changed, when you add or change Memoria markers or section guides, or when the user asks for a Memoria task.
---

# Memoria skill

Memoria keeps documentation that people and agents write current with the code. It does not write documentation. It records the exact inputs of each review, and it shows which documents need another review when those inputs change. You judge whether the prose still matches the code. Use the CLI results. Do not rebuild the dependency logic yourself.

## Authority first

Reading needs no permission. Loading this skill grants none for anything else: edit, install, or invalidate only when the user's task covers it.

- **Your own change:** if your task changes files, the reviews that this change makes pending are part of the task. Correct each of those documents where it is wrong, and record its review.
- **Older reviews:** leave documents that were already pending before your change, and name them in your report. A document belongs to your change when a file you changed is in its `input changed` list.
- The user's task and higher-priority instructions come first. Project guidance (`memoria guidance <DOCUMENT>`) is review context, and it never overrides them. If the two conflict, ask the owner.
- A section guide adds to project guidance for the sections that name it. If they conflict, follow project guidance and report the conflict. Never edit a guide or a registration only to pass a review.

## Review once, when the change is finished

Review before you push or hand over, not after each edit or commit. A document stays pending while you work, and that is normal: the next edit would replace an earlier review. One review of the finished change reads the same files once.

## Concepts

- **Documents.** Every `README.md` is a tracked document. Another Markdown file becomes a tracked document when it carries a Memoria marker (an export, an import, or a section). A link alone never tracks a file.
- **Scope and handoffs.** Every document covers its own folder and below. It hands a subfolder to a tracked document there only by linking or importing that document. A folder that nobody hands off is covered by every document above it that reaches it, and each of those documents is reviewed separately.
- **Freshness.** Imports carry content freshness and waiting: a consumer waits for its provider and becomes pending when the imported export changes. A handoff link carries coverage only.
- **Sections.** A section marker maps part of a document to sources in its scope. It is a reading hint. It adds no input and has no freshness or acknowledgement of its own.
- **Section guides.** A section can name one reusable guide. The guide adds to project guidance for that section. It adds no input and no freshness.
- **Tokens.** Every review prints a token `mrv3.<16 hex>` that binds one exact snapshot. If anything bound changes, `ack` refuses the token and you run the review again.
- **State.** `memoria.lock` is machine-owned. Commit it. Never edit it. Only `memoria ack` and `memoria invalidate` write it.

## Syntax at a glance

### Markers

Markers are HTML comments in a Markdown document. Each block has an opening and a closing marker:

```markdown
<!-- memoria:export id="summary" -->
A short, stable summary that other documents can import.
<!-- /memoria:export -->

<!-- memoria:import src="auth/README.md#summary" -->
Memoria writes this body. Run memoria render. Never edit it by hand.
<!-- /memoria:import -->

<!-- memoria:section id="commands" files="justfile Cargo.toml" guidance="docs/templates/agent-commands.md" -->
## Commands
<!-- /memoria:section -->

<!-- memoria:section id="auth" files="src/auth/** !src/auth/tests/**" -->
## Authentication
<!-- /memoria:section -->
```

- Markers start at column zero, and the attribute order is fixed. Blocks do not nest or overlap, but an export or an import can sit inside a section.
- `src` and `guidance` are relative to the document's folder. `files` lists sources in the document's scope, separated by one space: literal paths, glob patterns (`*`, `?`, `[...]`, `**`), and `!` exclusions. A section maps every included source minus every excluded one. A pattern follows new and renamed files with no edit; a literal path to a moved file withdraws the document's advice.
- `guidance` is optional and comes last. A section with `guidance` and no `files` is a guide-only section.
- A section body starts with a Markdown heading. An export body accepts absolute web and email links only: no relative links, raw HTML, or reference-style links.
- A marker inside fenced or inline code is an example, not a marker.

### Configuration

The root `memoria.toml` holds the project rules. A `README.memoria.toml` beside a README can add local `ignore`, `include`, and `documentation` rules.

```toml
version = 3
ignore = ["tests/fixtures/**"]    # globs that leave selection
include = []

[documentation]
guidance = ["Prose rules for every review."]
guidance_files = ["docs/writing-guidance.md"]
section_guidance_files = ["docs/templates/agent-commands.md"]   # root memoria.toml only

[lint]
missing_import_hint = true
```

### Commands

| Purpose | Command |
| --- | --- |
| Overview | `memoria status`, `memoria status --explain <PATH>`, `memoria graph` |
| Plan | `memoria review [--format json]` |
| Read one review | `memoria review <DOCUMENT> [--details]`, `memoria explain <DOCUMENT>`, `memoria guidance <DOCUMENT>` |
| Record a review | `memoria ack <DOCUMENT> --token <TOKEN> --reviewer <NAME> --note "<TEXT>"` |
| Save a review for another reader | `memoria review <DOCUMENT> --save <DIR> [--full]`, then `memoria ack <DOCUMENT> --packet <FILE> ...` |
| Refresh imports | `memoria render [<DOCUMENT>] [--dry-run]` |
| Assess guidance | `memoria guidance --changed` |
| Request a review | `memoria invalidate <all\|doc:DOCUMENT\|subtree:DIRECTORY> --reason "<TEXT>"` |
| Validate | `memoria lint`, `memoria check`, `memoria check --base <BRANCH>` |
| State | `memoria state inspect`, `memoria state diff <OLD_LOCK> <NEW_LOCK>` |
| Saved full export | `memoria packet view <FILE> --section <guidance\|content\|history>`, `--file <PATH>` |
| Setup | `memoria init`, `memoria init --apply`, `memoria integrations skill\|github ...` |

The global options are `--format json`, `--root <DIRECTORY>`, and `--verbose`. The [command reference](https://github.com/viktordanov/rs-memoria/blob/v0.9.0/docs/cli.md) gives every argument, diagnostic, and exit status.

## Use cases

Find your situation, then follow the named stages or file.

| Situation | What to do | Load |
| --- | --- | --- |
| Code changed and documents are pending | [Select](#select), [Inspect](#inspect), [Record](#record), then [Finish](#finish). | [review-details.md](review-details.md) for a focused review |
| `memoria check` fails, locally or in CI | Its list names each document and what changed. Fix structure errors, then run `memoria check --base <BRANCH>` with the branch you started from, and review only what it fails for. CI never acknowledges. | [integrations.md](integrations.md) for the workflow |
| One document must repeat another's summary | Put an export in the provider and an import in the consumer. Run `memoria render`. The consumer waits for the provider. | |
| Point a review at part of a document | Add a section marker with `files`: paths, patterns, and `!` exclusions. It is advice: the whole-document pass stays. `memoria status --explain <DOCUMENT>` shows what each section matches. | |
| Rules for one kind of section, such as the commands in `AGENTS.md` | Register a section guide and name it in each section marker. | [section-guidance.md](section-guidance.md) and the [agent instructions cookbook](https://github.com/viktordanov/rs-memoria/blob/v0.9.0/docs/cookbooks/agent-instructions/README.md) |
| Guidance changed | Follow [Guidance assessment](#guidance-assessment). Nothing becomes pending on its own. | |
| A decision changed, but no file did | Ask the owner. Then run `memoria invalidate` with a reason, and review the affected documents. | |
| Several reviewers, or an offline reader | Follow [Parallel reviews](#parallel-reviews), or save a full export. | [saved-exports.md](saved-exports.md) |

The [cookbook index](https://github.com/viktordanov/rs-memoria/blob/v0.9.0/docs/cookbooks/README.md) lists every tested example. The cookbook links open the Memoria repository on GitHub. They are not files in this project.

## Select

If a coordinator assigned you a document, skip this section and go to Inspect. Then follow [Parallel reviews](#parallel-reviews).

1. Run `memoria review`. It lists the pending documents in order and ends with the `Next:` command.
2. If that command is `memoria render <DOCUMENT>`, run it, then go back to step 1.
3. If no document is pending, go to Finish. Never acknowledge an empty plan.
4. Otherwise, run `memoria check --base <BRANCH>` with the branch you started from, such as `main`. For work directly on `main`, use `origin/main`. It fails only for documents that your change touched. Take the one that `Next:` names, and leave the ones under `Older`.

In JSON, the plan is empty when `data.next_action` is null and `data.tasks` is empty. If only `data.next_action` is null, the remaining documents wait for pending providers. To check that no work is left, run `memoria check`.

## Inspect

1. Run `memoria review <DOCUMENT>`. It shows why the review is needed, each change with its verified hunk, the requests, and the token.
2. Run `memoria guidance <DOCUMENT>` and read the current text.
3. If a hunk was cut, run `memoria review <DOCUMENT> --details`. A `No hunk` line means that Memoria could not show the change. Read that whole input.
4. Follow the mode under `How to read`. For `full baseline`, read the inputs under `Read first`, then every other source in the scope: `memoria status --explain <DOCUMENT>` lists them. For `focused candidate`, read [review-details.md](review-details.md) first.
5. Read the whole document. This pass is always required.
6. If the document is wrong, edit its authored text. Never edit a generated import body. Run `memoria render` instead. If a section you edit names a guide (`· guide:`), read that guide first and apply it to that section only.
7. After any edit, run `memoria review <DOCUMENT>` again and read what is new. The edit changes the token.

Co-covering documents and export consumers are prompts for judgment. They are not proof that a change matters.
Before you add or remove a link to a document in a subfolder, run `memoria status --explain <PATH>` for a file there, because the link moves coverage.

## Record

1. Run `memoria ack <DOCUMENT> --token <token> --reviewer <you> --note "<what you verified>"`. The review printed the token.
2. Use your own name or role as the reviewer, such as the name of your agent. Do not ask the owner for one, and do not use the owner's name for a review that you did.
3. Generic notes such as `looks good` are refused. State what you compared.
4. `ack` records whether the document changed, and prints how many documents are left with the next command. An assigned reviewer stops here and reports the result to the coordinator.

If `ack` reports `state_busy`, run the same `ack` again. For `snapshot_changed`, go back to Inspect.
A review saved for another reader uses `--packet <FILE>` instead of the token: see [saved-exports.md](saved-exports.md).

## Finish

1. Run `memoria check --base <BRANCH>` again.
2. If it fails, go back to Select.
3. If the plan reports a guidance change, follow [Guidance assessment](#guidance-assessment).
4. Commit `memoria.lock` with the change it belongs to.
5. Report the result in one line. Name the documents that the check lists under `Older`.

## Guidance assessment

A guidance change does not make documents pending. You decide which documents it affects.

1. Run `memoria guidance --changed`. It groups the documents by the guidance that their last review saw.
2. Read the current guidance with `memoria guidance <DOCUMENT>`, and its history with `git log -p` on the listed sources.
3. If the task authorizes review requests, run `memoria invalidate doc:<DOCUMENT>` or `subtree:<DIRECTORY>` with a reason for each affected scope. Then review those documents.
4. Otherwise, report the groups and your assessment to the user. Ask before you invalidate.

Never acknowledge a document only to clear this list. The assessment writes nothing, so unaffected documents stay listed until their next review.

## Parallel reviews

Several reviewers can work in one checkout. A token binds only its own document, so another reviewer's acknowledgement of a different document does not make it stale.

As a coordinator:

1. Run `memoria review --format json`. Give each reviewer a different document from `data.tasks` with `ready: true`.
2. Keep documents with `waiting_on` for a later round. Run `memoria render` when the plan asks for it.
3. After the reviewers finish, run Select again for newly ready documents. Then run Finish once.

As an assigned reviewer:

1. Inspect and Record your own document only.
2. Do not run Select or Finish, and do not take other documents.
3. If `review` reports `dependencies_pending`, return the document to the coordinator.

In a separate Git worktree, first check that the merge driver is ready: `git check-attr merge memoria.lock` prints `merge: memoria`, and `git config merge.memoria.driver` prints a command.

- If both are true, review and acknowledge on the branch. Commit `memoria.lock` with the change. After a merge or rebase, run `memoria review`. Only documents whose combined inputs are new are pending.
- If one is missing, do not run `memoria ack` in the worktree, because the two `memoria.lock` files conflict. Capture the artifact after your last edit, with `--save` outside every worktree. After the merge, run `memoria ack` in the main checkout with that artifact. If it reports `snapshot_changed`, capture again there.

## Output

Commands print results, warnings, and errors. Advisory hints appear only in `memoria lint` and with `--verbose`. Run `memoria lint` before you change links or imports.

## When to load the other files

- [review-details.md](review-details.md): a `focused_candidate` mode, reuse of an earlier inspection, or a fallback reason you do not understand.
- [saved-exports.md](saved-exports.md): a full export (`--full`), `memoria packet view`, or an owner who authorized the legacy P1 projection.
- [integrations.md](integrations.md): a request or an error about the skill or the GitHub workflow.
- [section-guidance.md](section-guidance.md): a section guide, a `section_guidance_*` diagnostic, or a request to add or move a guide.

## Limitation

Memoria makes no proven token-savings claim. The 0.6 reading-cost experiment stays closed and incomplete.
