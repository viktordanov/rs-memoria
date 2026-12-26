# Review documentation with Memoria

This guide takes one pending document to a recorded review, and repeats until `memoria check` passes. Use it when `memoria review` lists work, or when a CI check fails because a document is pending.

**Before you start:** the project needs `memoria.toml` and `memoria.lock`. If they are missing, [prepare the project](#prepare-a-project-for-its-first-review) first. If a term here is new to you, read the [concept guide](concepts.md), or run `memoria onboard` for a short overview and the state of your project. The [cookbooks](cookbooks/README.md) show this procedure on complete, tested projects.

Three parties share the work, and each one owns a different decision. The owner chooses the documentation goals. The reviewer, a person or an agent, judges whether an explanation is correct. Memoria checks exact inputs, dependencies, and that each acknowledgement matches what was reviewed. Project guidance is review context: it grants no permission and never overrides the task, so if guidance conflicts with the task, get an owner decision.

Start with the plan, then follow [review one document](#review-one-document):

```sh
memoria review
```

## Contents

1. Every review
   - [The review cycle](#the-review-cycle)
   - [Review one document](#review-one-document), in five steps
   - [Why an old review cannot approve new inputs](#why-an-old-review-cannot-approve-new-inputs)
2. When something gets in the way
   - [Resolve a rejected acknowledgement](#resolve-a-rejected-acknowledgement)
   - [A change that several documents share](#scopes-handoffs-and-shared-reviews)
   - [Parallel reviewers and worktrees](#review-documents-in-parallel)
3. When the rules change
   - [Assess a guidance change](#assess-a-guidance-change)
   - [Request a review after a decision](#request-a-review-after-a-decision-or-policy-change)
   - [Upgrade to Memoria 0.7](#upgrade-a-project-to-memoria-07)
4. Set up and automate
   - [Prepare a project](#prepare-a-project-for-its-first-review)
   - [Start with one guide](#start-with-one-guide)
   - [Project guidance](#read-the-project-documentation-guidance)
   - [The check in CI](#use-the-final-check-in-ci)
   - [Agents and state recovery](#agent-guidance-and-state-recovery)

## The review cycle

<!-- memoria:export id="review-cycle" -->
Every document covers the selected files in its own folder and below it.
A document hands a subfolder to a tracked document there only by a link or an import.
When an input in a document's scope changes, that document becomes pending.
Each pending document gets its own review and its own acknowledgement.

The cycle has five stages:

1. `memoria review` selects the next document, in dependency order.
2. `memoria review <DOCUMENT>` shows what changed, what to read, and a token for that exact snapshot.
3. You or an agent reads the changes, the listed inputs, the guidance, and the whole document.
4. After any edit, the same review runs again, because the edit changed the token.
5. `memoria ack <DOCUMENT> --token <TOKEN>` records the result against that exact snapshot.

Review once, when the change is finished and before you push or hand over.
A review after each edit reads the same files again, and the next edit replaces it.
The review is the handoff.
It names what changed, how each change relates to the document, and what the review still must read.
Its token binds the acknowledgement to one snapshot, so an old review cannot approve new inputs.
`memoria check` passes when no document is pending and every import is current.
<!-- /memoria:export -->

```mermaid
flowchart LR
    accTitle: A code change becomes a recorded documentation review.
    accDescr: The documents whose scope contains the changed file become pending. Memoria states each review, and an acknowledgement records one decision.
    change["A file changes"] --> pending["Each document whose scope contains it becomes pending"]
    pending --> review["Memoria shows the review and its token"]
    review --> decision["A person or an agent checks the explanation"]
    decision --> ack["The acknowledgement records the result"]
```

The diagram makes one claim: a change reaches every document whose scope contains the changed file.
Source evidence: [scope rules](../crates/memoria-domain/src/scope.rs) and [review requirements](../crates/memoria-application/src/usecases/requirements.rs).

## Review one document

Take one document from the plan to a recorded acknowledgement in five steps.

### 1. Select the next action

Obtain the plan:

```sh
memoria review
```

The plan lists required reviews in dependency order and prints the next command.
It changes no files and records no review result.
Each document in it has one of three states:

| State | Meaning |
| --- | --- |
| Pending | The document requires a review. |
| Current | The document has no remaining review cause. |
| Waiting | Another document must finish review before this document can proceed. |

A document can be current and still wait for another document, because the plan orders reviews by their dependencies.

Set the document path to the path from the plan:

```sh
memoria_document='README.md'
```

The example uses `README.md`.
Another stage of the plan can name a different document, for example an opted-in guide.

If the plan requests `render`, a provider's exported summary changed, and the document's managed copy of it, its [import](concepts.md#imports-and-review-order), must be refreshed first:

```sh
memoria render "$memoria_document"
```

This command changes only the declared import bodies.
It does not record a review result.
Run `memoria explain` again to see whether the rendered document requires review.

The plan lists every pending document, also the ones that were pending before your change.
To see only yours, compare with the branch that you started from:

```sh
memoria check --base main
```

It fails for the documents that your change touched, and it lists the others as older.
Review yours. Leave the older ones, unless one of your documents waits for them.

If no document is left for you, go to [finish the review cycle](#5-finish-the-review-cycle).
Never acknowledge an empty plan.

### 2. Open the review

```sh
memoria review "$memoria_document"
memoria guidance "$memoria_document"
```

The review states what this document's review must read: the changes and their relationships, the review mode, the suggested sections, and the reasons.
Its last line is the `ack` command with the token of this exact snapshot.
Ordinary file tools supply the reading.

A program reads the same facts with `--format json`.
Save the review to a file only when it must travel, for example to [another worktree](#separate-git-worktrees) or to a reader without the project:

```sh
memoria_dir=$(mktemp -d)
memoria review "$memoria_document" --full --save "$memoria_dir"
```

`--full` includes every reviewed byte, and `memoria packet view` reads it. Without it, the file holds the review alone.
`--save` refuses a directory inside the Git worktree, including an ignored one, because a saved review there could become a review input.

### 3. Examine the evidence and update the explanation

Read the change first, then what the review asks for.
The view shows the verified hunk from Git under each changed input: the exact lines between the reviewed bytes and the current bytes.
In JSON, read the fields in this order:

1. Read `data.guidance.references`, then run `memoria guidance` for the text.
2. Read `data.covered_invalidations` for explicit review requests and their reasons.
3. Read `data.changes` and each `relationship` for what changed and how it relates to the document.
4. Read `data.review.mode` and `data.review.fallback_reasons` for the required reading.
5. Read `data.inputs` and `data.review.sections` for the suggested reads. A section with a pattern lists only its changed matches in `sources`. Its `files` and `matched` give the authored tokens and the number of matches. Run `memoria status --explain <DOCUMENT>` to see every match.

The default view shows at most 40 hunk lines for each change and 160 lines in total.
If it cuts a hunk, its last line names `memoria review "$memoria_document" --details`, which shows all computed hunks in full. The evidence budget can omit hunks without a reason, even with `--details`.

If `data.review.mode` is `full_baseline`, read all current scope sources, all current import bodies, the whole document, the effective guidance, and every active covered reason. `data.inputs` lists only what changed, so start there. Then read the unchanged sources too: `memoria status --explain "$memoria_document"` lists every source in the scope, and the human view counts the ones not yet listed.

If `data.review.mode` is `focused_candidate`, the CLI found no technical reason to require the full baseline.
That is eligibility, not certification of the previous review.
Decide separately whether to trust that review.
Without that trust, use the full baseline.

The whole-document pass is always required, in both modes.

`data.downstream` names the export consumers that wait for this review and the other documents that cover the same changed sources.
Use them as prompts for judgment.
They are not proof that a change matters.

If Git no longer holds the reviewed bytes, the view says `No hunk` with the reason code.
Unavailable evidence does not mean that the input stayed unchanged: read the whole input.
`memoria explain "$memoria_document"` answers a different question: why a document is current, pending, or waiting.

Before documentation edits, load the skills that the guidance requires.
If a required skill is unavailable, stop documentation edits and report the missing skill by name.
If the explanation requires changes, edit its authored text.
If shared text requires an update, run `memoria render "$memoria_document"`.
Then run `memoria lint`.

After any edit, run the review again:

```sh
memoria review "$memoria_document"
```

The document itself is a review input, so the edit changed the token.
Compare the new requirements with your completed inspection, and read what is new.
A fresh token completes nothing by itself.

### 4. Record the acknowledgement

An acknowledgement records who reviewed one document and why its explanation is correct.
A revision is the counter that increases after each successful acknowledgement for that document.
An invalidation is an explicit review request with a recorded reason.

`ack` takes the token that the review printed, and recomputes it from the repository.
If anything that the review covers changed since, it refuses the token and writes nothing.

An explicit `--reviewer` takes precedence over the optional `MEMORIA_REVIEWER` environment value.
Without either label, acknowledgement reports `reviewer_required` with exit 2.
The label provides attribution, not authority or authentication.
Agents must supply an explicit label.

The note explains why this document is correct for this snapshot.
After trim, it requires 12–1000 Unicode characters and at least three whitespace-separated words.
Generic notes such as `done`, `reviewed`, `looks good`, `no changes`, and `updated` are invalid.
The [command reference](cli.md#memoria-ack) lists all rejected phrases.

Record the review:

```sh
memoria ack "$memoria_document" --token <token> --reviewer "your-name" \
  --note "The document explains the reviewed ownership and error paths."
```

`ack` compares the document with its last review and records `updated` or `no-update`.
A rendered import alone is `no-update`, because nobody edited the document.
Then it prints how many documents are left and the next command.
A successful acknowledgement saves the review and increases this document's revision by one.
It clears only the invalidations that the review showed for this document.
It never clears another document, even one that covers the same sources.

The command rejects changed inputs or a conflicting revision instead of recording an outdated review.
The [rejection table](#resolve-a-rejected-acknowledgement) gives the next action for each common error.

### 5. Finish the review cycle

The `check` command requires valid structure, current reviews, and current imported text.
It changes no files, and it makes no LLM call.
Navigation warnings and hints do not make it fail.
Neither does `inputs_untracked`, but [resolve it](cli.md#selection-order) before you push: a clean checkout does not have those files, so the same check can fail in CI.

1. Run `memoria check --base main`, with the branch that you started from.
2. If it fails, go back to [select the next action](#1-select-the-next-action).
3. If `memoria review` reports a guidance change, [assess it](#assess-a-guidance-change).
4. Run `memoria lint`.
5. Commit `memoria.lock` with the change it belongs to. CI reads only the committed file.
6. If you leave older documents, name them when you hand over.

On the default branch, `memoria check` without `--base` passes only when no document is pending.

A successful check returns exit 0.
A guidance change never makes the check fail.
The plan reports it once, as its own assessment item.

## Scopes, handoffs, and shared reviews

When a change lands in a folder that two documents cover, both become pending, and each one needs its own review and its own acknowledgement. An acknowledgement of one never clears the other, because each document's explanation is judged separately. The artifact lists the other document under `data.downstream.co_covering`, so you can plan both reviews together.

Two documents share a folder in two cases, and only one of them is a choice:

- **Two tracked documents in the same folder** always share it, for example a README and a marked design note. This is the cost of keeping a second page there.
- **A parent and a nested README** share the nested folder until the parent hands it off with a link or an import to that README. `memoria lint` reports the hint `handoff_absent` for each nested document that its parent does not hand off.

Adding or removing a handoff link changes the parent's scope, so the parent becomes pending and its next review is a full baseline with the reason `handoff_changed`. Before you add or remove such a link, run `memoria status --explain` for a file in that subfolder to see which documents cover it now. The [concept guide](concepts.md#handoff) explains handoffs with examples, and the [specification](specification.md#25-scope-and-handoffs) gives the exact rules.

For example, the [maintainer guide](ledger/README.md) takes responsibility for this repository's project rules.
Updating those rules requires a review of that guide. Recording progress in the ledger does not.

## Why an old review cannot approve new inputs

An acknowledgement rebuilds everything that the token bound, and compares it before it saves anything.
So a review from before a change can never approve that change: the comparison fails, and you run the review again and read what is new.

```mermaid
sequenceDiagram
    accTitle: Acknowledgement compares the reviewed inputs before it saves state.
    accDescr: Memoria states the review requirements. Acknowledgement rebuilds every bound component and recomputes the token. A conflict ends the command without a state save.
    actor Reviewer
    participant Memoria
    participant Repository
    participant State as Review state
    Reviewer->>Memoria: review DOCUMENT
    Memoria->>Repository: Read the document, its scope, and its imports
    Memoria-->>Reviewer: What changed, what to read, and a token
    Note over Reviewer,Memoria: After an edit, run the review again for a new token
    Reviewer->>Memoria: ack with the token
    Memoria->>Memoria: Validate the token grammar
    Memoria->>Repository: Rebuild inputs, handoffs, and context under the write lock
    Memoria->>Memoria: Compare revision, providers, and the recomputed token
    alt Inputs, handoffs, or revision changed, or a provider is pending
        Memoria-->>Reviewer: Conflict with exit 3
    else Reviewed inputs still match
        Memoria->>Repository: Rebuild and recompute the token before the save
        alt Final rebuild fails
            Memoria-->>Reviewer: Conflict with exit 3
        else Final comparison passes
            Memoria->>State: Save acknowledgement and next revision
            Memoria-->>Reviewer: Report remaining review work
        end
    end
```

The diagram shows the comparisons that separate a review from a saved acknowledgement.
The write lock covers the state transition and the final comparison.
A conflict at either comparison prevents the state save.
Source evidence: [review requirements](../crates/memoria-application/src/usecases/requirements.rs), [acknowledgement](../crates/memoria-application/src/usecases/ack.rs), and [state save](../crates/memoria-infrastructure/src/state.rs).

## Review documents in parallel

Several reviewers can work at the same time in one checkout.
Each token binds only its own document: its inputs, its previous review, and its context.
Another reviewer's acknowledgement of a different document does not change that binding.

The work splits into two roles:

| Role | Does |
| --- | --- |
| Coordinator | Runs `memoria review --format json`. Gives each reviewer a different document from `data.tasks` with `ready: true`. Runs `render`, the guidance assessment, and the final `check`. |
| Reviewer | Reviews its own document and runs `memoria ack`. It does not select other work and does not run the final check. |

A reviewer follows these rules:

1. Review only the assigned document.
2. If `ack` reports `state_busy`, run the same `ack` again. The token stays valid.
3. If `ack` reports `snapshot_changed`, `guidance_changed`, or `revision_conflict`, run the review again and read what is new.
4. If `review` reports `dependencies_pending`, return the document to the coordinator.

Real dependencies still stop work.
A changed source that two documents cover refuses both older tokens.
A consumer cannot start until its provider is acknowledged and its import is rendered.
Two reviewers of one document get `revision_conflict` for the second acknowledgement, so no record is lost.

`memoria ack` waits up to 10 seconds when another write command, such as another acknowledgement, holds the write lock.
`MEMORIA_LOCK_WAIT_MS` changes that wait, and `0` restores the immediate `state_busy`.

### Separate Git worktrees

A linked worktree has its own copy of `memoria.lock`, so each branch can record its own reviews.
The [merge driver](state.md#7-git-settings) combines the copies.
Register it before you acknowledge on a branch, because without it Git reports a conflict on `memoria.lock` when both branches recorded reviews.

1. In the worktree, edit the documentation and sources.
2. [Review and acknowledge](#review-one-document) there. Commit `memoria.lock` with the change, so that `memoria check --base main` passes on the branch.
3. Merge or rebase the branch.
4. Run `memoria review`, and review only the documents that it lists.

A review stays valid if the merged inputs equal what its reviewer saw.
If two branches changed the inputs of one document, nobody reviewed the combination, so step 4 lists that document.

If the project does not use the driver, do not run `memoria ack` in the worktree.
Save the artifact there after the last edit, with `--save` outside every worktree.
After the merge, acknowledge with that artifact in the main checkout.
If the merge changed what the reviewer saw, `ack` reports `snapshot_changed` or `revision_conflict`. Then save a fresh artifact and reconcile.

## Prepare a project for its first review

You choose what your document tree represents.
Common strategies are architecture modules, business concepts, and operational workflows.
Memoria supports each strategy and selects none of them.

1. Write the root `README.md` yourself.
2. Run `memoria init` at the Git worktree root to preview the setup and the documents it would track.
3. Run `memoria init --apply` to create `memoria.toml` and `memoria.lock`.
4. Examine the generated `memoria.toml` for source files that require exclusion. A comment there proposes changelogs and rendered images.
5. If agents work in the project, copy the two lines that `init` prints into `AGENTS.md` or `CLAUDE.md`. They say which reviews belong to a change and which do not.
6. Run `memoria lint`, then continue at [review one document](#review-one-document).

The preview reads the project and writes nothing.
Apply creates only the two committed files, and it preserves valid existing files.
If the root README is absent, apply reports `root_readme_missing` with exit 1 before any write.

Add a `README.md` to each folder that requires a separate explanation, and link to it from the parent.
To track a guide that is not a README, give it an export, an import, or a section marker.
The first review plan includes each document without a saved review.

To begin with a single explanation instead of the whole project, [start with one guide](#start-with-one-guide).

Commit both generated files.
`memoria.toml` is your configuration.
`memoria.lock` is generated, machine-owned state.
The [state guide](state.md) explains its format, its errors, and its recovery procedure.

<details>
<summary>Optional shared summaries</summary>

The provider `src/retrieval/README.md` can contain this export:

```markdown
<!-- memoria:export id="summary" -->
Retrieval selects documents that are relevant to a query.
<!-- /memoria:export -->
```

The root README can declare this import:

```markdown
<!-- memoria:import src="src/retrieval/README.md#summary" -->
<!-- /memoria:import -->
```

The import path is relative to the consumer document.
An import from a subfolder is also a handoff of that subfolder.
Export bodies accept absolute web and email links.
Relative links, raw HTML, and reference-style links are invalid inside exports.

</details>

### Start with one guide

You can track one guide and its sources, and leave the rest of the project out.
The guide must be in the folder of its sources or above it, because a document covers only its own folder and below.

1. Write the guide beside its sources, for example `src/auth/README.md`.

2. Link to it from the root `README.md`, so that a reader and `memoria lint` can reach it:

<!-- cookbook-file: README.md -->
```markdown
# Shop

Shop sells books. The [sign-in guide](src/auth/README.md) explains accounts.
```

3. Write `memoria.toml`. The first rule leaves every file out, and the second restores one folder:

<!-- cookbook-file: memoria.toml -->
```toml
version = 3
ignore = ["**"]
include = ["src/auth/**"]
```

4. Run `memoria init --apply`. It keeps your `memoria.toml` and creates `memoria.lock`. Then review the two documents once.

From then on, an edit in `src/web/` asks for nothing, and an edit to `src/auth/session.rs` makes the guide pending:

<!-- cookbook-output: one-guide-plan -->
```text
Review plan: 1 pending document (dependency order)
  2. src/auth/README.md  README · input changed: src/auth/session.rs · ready
Next: memoria review src/auth/README.md
```

Two limits follow from the rules.
Every `README.md` in the project is a document, also where your rules leave its folder out. It covers no file there, so it needs one first review and later only a review of its own edits.
A guide can also name a file outside `src/auth/`, and a change to that file makes nothing pending. `memoria lint` reports such a name as `named_file_uncovered`.
Add another folder to `include` when its guide is ready.

## Read the project documentation guidance

Project documentation guidance states your documentation goals, your readers, and your writing standards.
It is review context.
It never selects files, and it never makes a document stale.

```sh
memoria guidance src/README.md
```

Guidance lives in `memoria.toml` under `[documentation]`.
A `README.memoria.toml` sidecar adds local guidance for documents in its folder and below.
A section guide is a shared file of writing rules for one kind of section. The root `memoria.toml` registers it, and a section marker names it. It adds to project guidance for the sections that name it. If the two conflict, follow project guidance and report the conflict.
The [agent instructions cookbook](cookbooks/agent-instructions/README.md) shows a complete example.
When you change the wording, the plan reports one assessment item.
The next section explains that decision.

## Assess a guidance change

A guidance change does not make a document pending.
The text that a reviewer applied changed, but the reviewed inputs did not.
Only you can decide which documents the new text affects.

`memoria review` reports the change in one line:

```text
Guidance changed since review for 26 documents. Assess it: memoria guidance --changed
```

Assess it in four steps:

1. Run `memoria guidance --changed`. It groups the documents by the guidance that their last review saw.
2. Read the current text with `memoria guidance <DOCUMENT>`.
3. Compare the text with its history, for example `git log -p -- memoria.toml`.
4. For each affected document or folder, run `memoria invalidate doc:<DOCUMENT>` or `subtree:<DIRECTORY>` with the reason. Then review those documents.

The assessment writes nothing.
A document that you leave alone stays in the list until its next review, because Memoria records no "assessed" decision.
Do not acknowledge a document only to clear this list: an acknowledgement states that you reviewed it against the current guidance.

## Request a review after a decision or policy change

An explicit invalidation makes the requested documents pending.
It stores the reason without changing their text.

```sh
memoria invalidate all --reason "Review the documentation against the new writing policy."
```

Then run `memoria review`.
The command reference also describes [single-document and subtree scopes](cli.md#memoria-invalidate-scope---reason-text).

## Upgrade a project to Memoria 0.7

Memoria 0.7 reads configuration version 3 only.

1. Update every executable (local, agents, and CI) to 0.7.0 together.
2. Change `version = 2` to `version = 3` in `memoria.toml` and in any `README.memoria.toml` that declares a version.
3. Run `memoria status` and `memoria review`. Do not acknowledge yet.
4. Read each `handoff_absent` hint. A README that neither links nor imports a README in a subfolder now covers that subfolder too.
5. Add the link, or accept the extra reviews.
6. Decide on new opted-in documents. Each one covers its folder.
7. Save new review artifacts. Memoria 0.6 artifacts are refused.
8. Review each document normally. There is no bulk acknowledgement.

The existing `memoria.lock` is read as-is.
Its records are the baselines, and no upgrade converts, resets, or backfills them.
The first acknowledgement rewrites the file as lock format 3 and keeps every record.
After that write, Memoria 0.6 cannot inspect the file.
A record from 0.6 has no coverage evidence until its document's next acknowledgement.
Until then, a source that enters its scope can report `coverage_unrecorded` with a reason: review the complete current scope.
The [changelog](../CHANGELOG.md) gives the complete migration procedure.

## Resolve a rejected acknowledgement

These errors leave the previous saved review in place:

| Diagnostic | Meaning | Next action |
| --- | --- | --- |
| `snapshot_changed` | A bound component changed. | Run the review again and read what is new. |
| `revision_conflict` | Another acknowledgement advanced the document revision. | Run the review again. |
| `dependencies_pending` | A provider prevents this review. | Run the command after `Next:` in the message. |
| `guidance_changed` | The documentation guidance changed after the review. | Read the new guidance, then run the review again. |
| `state_busy` | Another command kept the write lock for the whole wait. | Run the same command again. The token stays valid. |
| `packet_integrity_failed` | The artifact differs from its integrity digest. | Save the artifact again through the CLI. |
| `packet_schema_invalid` | The file is an old or foreign artifact, or a save receipt. | Pass the saved artifact from this release. |
| `note_invalid` | The note does not satisfy the text rules. | Write a specific note with at least three words. |

The [command reference](cli.md#exit-statuses) maps all exit statuses.

## Use the final check in CI

```sh
memoria check --format json
```

The check fails for pending reviews, outdated imports, uncovered files, and invalid documentation structure.
Use it on the default branch, where every review should be done.

For a pull request, compare with the branch that receives it:

```sh
memoria check --base origin/main
```

This check fails only for documents that the change touched, and it lists the older pending ones. A person who changes one file is then not asked for reviews that somebody else left open. The older ones do not disappear, because the check on the default branch still fails for them. The [generated GitHub workflow](github-actions.md#3-the-generated-workflow) does both.

It establishes matching inputs and valid structure.
It does not establish whether the explanation is correct.

<details>
<summary>Manual pre-commit hook</summary>

Memoria does not install Git pre-commit hooks.
A manually installed executable `.git/hooks/pre-commit` can contain this script:

```sh
#!/bin/sh
exec memoria check --base main
```

If the check fails, the hook rejects the commit.
It does not start a prose review.

</details>

## Agent guidance and state recovery

The [Memoria skill](../skills/memoria/SKILL.md) gives agents the review procedure in four stages, with four reference files that load on demand.
The executable embeds all five files at build time.
The [agent integrations guide](agents.md) describes skill scopes and the lifecycle.

A corrupt state file causes `state_corrupt` with exit 4.
Memoria does not reset corrupt state.
Recovery requires a known valid `memoria.lock` from repository history or a backup.

```sh
memoria state inspect --file /tmp/candidate.lock
```

The [state guide](state.md#6-errors-and-recovery) gives the complete recovery procedure.

Run `memoria review` to obtain the next documentation action.
