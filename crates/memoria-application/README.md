# memoria-application

The application crate coordinates Memoria commands and returns their results.

A use case is the application function for a command.
A port is a contract for an external operation, such as file access.
An adapter implements that contract.
The `memoria` executable supplies the adapters through `Services`.
This crate depends on `memoria-domain` and the Rust standard library.

Read [plan.rs](src/usecases/plan.rs) to start with a command that makes no writes.

## On this page

- [Role in the project](#role-in-the-project)
- [Review planning](#inputs-become-a-review-plan)
- [Review artifacts and acknowledgements](#a-review-states-its-requirements)
- [Mutation boundaries](#mutation-boundaries-differ)
- [File map and next step](#file-map)

## Role in the project

<!-- memoria:export id="summary" -->
The application crate coordinates Memoria commands through domain rules.
Its ports describe external operations, and adapters supply those operations.
Each command returns structured results for the executable.
<!-- /memoria:export -->

## Inputs become a review plan

A snapshot is a collected view of the repository inputs and saved review state.
`snapshot::build` collects these facts twice through the ports.
If those collections differ, it collects the facts once more.
If the last two collections differ, it returns `snapshot_changed`.
The analysis uses the stable collection to find the tracked documents, build their scopes and handoffs, and determine review order.
A tracked document is a `README.md`, or a selected Markdown file whose parser result has a Memoria marker outside code.
Discovery of opted-in documents happens after selection, so an unselected file is never a document, and a document is never a source.
The analysis resolves every normal link and import to a project path, builds one `ScopeMap`, reports `coverage_unowned` for uncovered files, and adds the hints `handoff_not_applied` and `handoff_absent`.
Each document's policy covers the ignore rules in its ancestor folders and in its covered folders, and its manifest lists exactly its scope.
The snapshot also carries Git context and diagnostics.

An export is a marked section that one document supplies to another document.
An import is the declared copy of that section.
The supplier is the provider, and the recipient is the consumer.
The `render` command updates those copies from their providers.

The plan names one next action in `data.next_action`.
A pending document requires a review.
Documents that share sources are ready together and never wait for each other.
If a provider is pending, the consumer waits for that provider.
That restriction also applies to consumers whose inputs still match their previous review.

Source evidence: [snapshot.rs](src/snapshot.rs) and [plan.rs](src/usecases/plan.rs).

## A review states its requirements

A document's scope is the selected files in its folder and below, minus the subfolders it hands off.
A review states what the reviewer must read for that document, and why the
reviewer cannot read less. A human or agent judges the prose against those
inputs.

`requirements.rs` decides the review mode. Focused reading is a candidate only
when the whole picture holds: a prior declaration exists, the bytes that
declaration named can still be verified, the mapping associations are valid
and unchanged, and nothing outside the mapped sources moved. Any doubt
produces a full baseline with an explicit reason. A file that entered or left
the scope through a handoff gives `handoff_changed` with the subtree as its
identity; a file that gained or lost its last marker gives
`document_classification_changed`. For a file that entered the scope, the
previous record's coverage evidence decides: inside a recorded handed-off
folder, a handoff ended; otherwise, `path_set_changed`. A record without
evidence uses the bounded legacy token proof, and when no proof exists the
reason is `coverage_unrecorded` with the failed condition. Each change carries a relationship, and
`downstream` names export consumers and co-covering documents, bounded to 64
entries with totals.

`prepare_review.rs` returns one of two representations. The default manifest
carries requirements and no bodies. `--full` adds every reviewed byte and the
canonical binding descriptors. Both carry the same token, because both
describe one stable snapshot.
For the human view, `run_with_evidence` also returns the verified hunks of
the changed inputs, from the same snapshot that produced the token. The hunks
never enter the artifact, and an evidence limit leaves them empty instead of
failing the review.

`save_artifact.rs` writes an encoded artifact through the `ArtifactStore`
port. It refuses a destination inside the Git worktree before the write, and
it reports a receipt with the saved path and the `ack` command.

`review_context.rs` assembles the context that the token binds: the document
kind and its handoffs, the effective selection over its scope, the mapping
associations, the guidance digest, and the transitive provider closure.

After a document edit, a new artifact represents the changed bytes.
An outdated import requires `render` before the consumer can receive a review.
A review makes no change to the saved review state.

Application command envelopes use schema version 3.
An artifact from an older envelope is invalid. The reader names the received
version and tells the user to produce a new artifact. Nothing is converted.

## Acknowledgement saves the review result

An acknowledgement records who reviewed one document and why its explanation is correct.
A revision is the counter that increases after each successful acknowledgement for that document.
The token identifies the document, the revision, the complete inputs, the
prior review, the complete review context, and the explicit review requests
that the artifact covers.
An invalidation is an explicit review request with a recorded reason.

The acknowledgement path has five stages:

1. Argument validation accepts the reviewer, the note, an optional result, and a token, a saved artifact, or both.
2. A saved artifact is examined before the write lock for its schema, limits, and digest. A full export also validates its content hashes, recomputes its guidance digest from the captured entries, and checks its self-contained token.
3. Under the write lock, a snapshot rebuilds the complete input manifest and the complete review context, then recomputes the token. With only a token, `current_artifact` builds the review from this snapshot and refuses a token that differs. The lock comes first, so another writer delays the scan and never breaks it.
4. The domain transition compares the revision and covered invalidations.
5. A final rebuild and token recomputation precede the state save through `StateStore`. The record stores the handed-off folders of this final snapshot as its coverage evidence.

The result comes from the bytes of the document, so it cannot contradict them.
Equal bytes give `no-update`, and other bytes give `updated`.
A rendered import changes the bytes although nobody edited the document. `derived_result` then compares the text around the imports with the reviewed text from Git.
The reviewer's `--result` decides only where the bytes cannot: for a first review, and when Git has no copy of the reviewed text.

Stage 3 never validates only the suggested reads, the suggested sections, or
the changed files. A small artifact narrows the reading list. It never narrows
the validated state.

A suggested section lists every literal source as a read, and a pattern match
only when that match changed. Section resolution expands each pattern over the
complete scope first, so the mapping identity and the token still bind every
matched source.

Stage 3 starts with the write lock. If another write command holds it, the
lock adapter retries for its wait budget. A lock that stays busy causes
`state_busy` with exit 3, and its message says to repeat the same command,
because the artifact stays valid.

Changed inputs cause `snapshot_changed` with exit 3. A full export supplies
exact per-input differences, because it carries the reviewed bytes. A manifest
names the changed digest categories instead.
Changed documentation guidance, including an edit to any section guide that the document names, causes `guidance_changed` with exit 3.
A pending provider causes `dependencies_pending` with exit 3.
A later document revision causes `revision_conflict` with exit 3.
These conflicts leave the stored review unchanged.

A token alone names no input and no request. Changed guidance and a request
raised after the review therefore refuse it with `snapshot_changed` too. A
token that already recorded a review gives `revision_conflict`.

With a saved artifact, the token recomputation uses the artifact's own covered
set. A target invalidation raised after the review stays pending instead of
blocking this acknowledgement. The domain refuses a covered reason that is no longer active
or whose text changed.

The current-guidance comparison runs at stage 3 and again at stage 5.
Guidance is review context, so a change invalidates the artifact without
making a current document stale.

Source evidence: [requirements.rs](src/usecases/requirements.rs), [prepare_review.rs](src/usecases/prepare_review.rs), and [ack.rs](src/usecases/ack.rs).

## Saved views and historical evidence

`packet_view` validates a saved full export through the acknowledgement
integrity checks before selection. It returns a separate reading contract and
makes no state change. For a manifest it reports `packet_content_unavailable`,
because a manifest carries no content.
Legacy P1 preparation lists required examination and reuse candidates.
It never asserts completed review, and it never reduces the scope that the
review mode requires.

`history` bounds local commit lookup and compares historical lengths and hashes with acknowledged content.
Acknowledgement stores a commit only when the document, all its scope files, and imported export bodies match one candidate.
Partial coverage produces a diagnostic and a null reference.
Dirty acknowledgement remains valid.
Later evidence recovery never changes the previous review attribution.
When the history budget ends before every input is verified, the acknowledgement report says so, and `ack --cover` can finish later: `history::cover_at` reads every reviewed input at HEAD in rounds of the ordinary budget, and the use case saves HEAD as the base commit only when all of them match. It changes no other field of the record.
The [CLI reference](../../docs/cli.md#historical-coverage) defines the budgets and unavailable-evidence reasons.

## Mutation boundaries differ

`render` changes only declared import bodies and leaves saved review state unchanged.
Its writer compares the expected bytes before each document replacement.
Each replacement is atomic, but a set of document replacements is not one transaction.
After a write error, `render_incomplete` identifies the remaining documents.

`invalidate` records a reason for the documents in its captured scope.
It does not edit those documents.
The `lint` command examines documentation structure without writes.
It also compares the files that a document names with the files that some document covers.
The `check` command also requires current reviews and current imported text.
Neither command records an acknowledgement.

With a base commit, `check` fails only for the documents that the change since then touched, and lists the older pending ones.
`since.rs` decides which is which. It compares what a review binds with the base commit: the document, its sources, the export texts it imports, its review record, and its review requests.
A selection rule or an inner document can move an unchanged file into a scope or out of it, so it compares those rules too.
Every doubt counts as touched. A mistake can therefore ask for one review too many, but it never hides a review that the change needs.

The read-only commands include `status`, `guidance`, `state_inspect`, `state_diff`, `explain`, `plan`, `lint`, `check`, `graph`, and `onboard`.
An `init` preview is read-only too; only `init --apply` writes.

`onboard` composes three read-only use cases: the status summary, the local skill status for each target, and the workflow status.
Each probe is best-effort, because onboarding must answer for a project that is not set up yet.
A missing `memoria.toml` becomes `Setup::Missing`, and any other status error becomes `Setup::Broken` with its first error code.
A skill probe that fails is reported as `unreadable` with its code, never as an absent skill, and a workflow probe that fails is left out.
`detected_agent` names the target of the one agent directory, `.claude` or `.agents`, when exactly one exists.

`explain` uses the stable snapshot without a readiness gate, so current and waiting documents also produce evidence.
Its report also says whether an import is older than its provider's export, so the human next step names `render` before review, in the same order as the plan.
The shared evidence helper `explain::change_evidence` compares Git bytes with the saved length and hash before a hunk.
The review view uses the same helper, so `review` and `explain` show the same hunk for the same change.
Full exports retain their existing evidence contract through that helper.
`state_diff` compares explicit snapshots through `StateInspector` and matches logical records by identity.
`state_merge` serves as a Git merge driver. It reads and replaces only the files that Git names, through `MergeFiles`, and it builds no snapshot, because the worktree is incomplete during a merge.
Every refusal uses exit class 1 and leaves the files unchanged, so Git reports an ordinary conflict.
Neither command writes source contents or hunks into lock state.

`guidance` reports a configuration error for a document that exists.
It returns the errors with the partial report instead of hiding them.
`guidance::run_changed` is the guidance assessment.
It lists the reviewed documents whose guidance digest differs from their record, grouped by the old and the new digest.
It writes nothing, and the plan reports the same count as `guidance_assessment`.
`untracked` builds the `inputs_untracked` warning for `check`, `ack`, and the human review.
`prepare_review` returns that warning beside the artifact in `ReviewDisplay`, so the artifact never contains it.
A guidance change never becomes a pending cause.
Effective guidance holds the project entries, then one `section` entry for each registered section guide that the document's sections name, sorted by path.
The snapshot reads registered guides in both collection passes and reserves them before selection, so a guide is never a source.

`github_workflow` validates the path, the version, the Action reference, and the runner label before it reaches the store.
It requires `--apply` for every change, so the default result is a preview that writes nothing.
The use case never downloads a release asset and never contacts GitHub, so a preview states that it did not confirm publication.
`WorkflowStore` does the filesystem work, and the use case keeps no path or template detail.

Install and upgrade also read three initialization facts through `ProjectFiles`, `ConfigurationReader`, and `StateStore`.
The generated job runs `memoria check`, so a workflow without a root README, a valid configuration, and readable state could only fail.
A preview reports each missing fact and stays read-only.
An apply returns the failure before the store opens a lock, settles a transaction, or writes a file.
A pending review is permitted, because review follows the workflow change.
Status and uninstall read none of those facts, so they work in an uninitialized project.

Source evidence: [render.rs](src/usecases/render.rs), [invalidate.rs](src/usecases/invalidate.rs), [check.rs](src/usecases/check.rs), and [since.rs](src/usecases/since.rs).

## File map

| File | Ownership |
| --- | --- |
| [ports.rs](src/ports.rs) | `Services` and the adapter contracts |
| [github_workflow.rs](src/usecases/github_workflow.rs) | Workflow arguments, preview policy, and reports |
| [snapshot.rs](src/snapshot.rs) | Repository facts, section resolution, and derived review state |
| [review.rs](src/review.rs) | The review manifest and its display shape |
| [review_context.rs](src/review_context.rs) | The context descriptors that a token binds |
| [packet.rs](src/packet.rs) | Artifact values, limits, and token construction |
| [guidance.rs](src/guidance.rs) | Effective guidance and its digest |
| [usecases](src/usecases/mod.rs) | Command coordination and outcomes |
| [error.rs](src/error.rs) | Diagnostics and application exit classes |

`packet::max_records` is the record cap that every check applies. A debug build accepts a lower cap from `MEMORIA_TEST_MAX_RECORDS`, so a test of the cap needs about a thousand files instead of 100,001. A release build ignores it, and it can never raise the cap.

The ports separate two questions that the release keeps apart.
`GitRepository` decides which files are eligible, under the host settings.
`RepositoryIgnoreMatcher` decides which repository rules are active, without host settings.
This separation is what makes freshness portable between machines.

The binary owns argument parsing and output delivery.
Infrastructure owns Git processes, file access, and format parsers.
The domain owns the rules that these use cases apply.

## Continue

Read the [review procedure](../../docs/workflow.md#review-one-document).
