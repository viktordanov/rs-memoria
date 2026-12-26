# Memoria command reference

This reference describes Memoria commands, their arguments, and their effects on documentation state.

Each command either reports project information or changes a specific part of the project.
A human or agent remains responsible for the prose.

Read the [workflow](workflow.md) for a first review with commands in task order.

## On this page

- [Terms, invocation, and paths](#terms-used-in-this-reference)
- [Configuration and document scopes](#configuration-and-document-scopes)
- [Inspection commands and review artifacts](#inspection-commands)
- [Mutations, agent packages, and integrations](#review-mutations)
- [Diagnostics, exits, and limits](#json-and-diagnostics)

## Terms used in this reference

A tracked document is a `README.md`, or another selected Markdown file with a Memoria marker outside code.
Its scope is the selected sources in its own folder and below, minus the subfolders it hands off.
A handoff is a link or an import from a document to a tracked document in a strict subfolder.
An export is a marked section that another document can copy.
An import declares the managed copy of that section.
The supplier is the provider, and the recipient is the consumer.

A review manifest states what one document's review must read, and why it
cannot read less. A full export adds the exact bytes of those inputs.
Both are review artifacts. Both bind the same snapshot.
A section is an optional advisory mapping from document prose to sources in its scope.
An acknowledgement records the reviewer, result, and reason that the explanation is correct.
A revision counts successful acknowledgements for one document.
An invalidation is an explicit review request with a recorded reason.
The token identifies the document, revision, inputs, and invalidations that the acknowledgement must match.

Pending means that a document requires review.
Current means that it has no remaining review cause.
A consumer waits until its providers finish review.
The `render` command updates imported text without recording a review result.

The `lint` command examines documentation structure.
The `check` command also requires current reviews and current imported text.
Neither command changes files.

## Invocation and paths

| Argument | Meaning |
| --- | --- |
| `--root <directory>` | The directory must equal the Git worktree root. |
| `--format human\|json` | Human text is the default. JSON produces one envelope on stdout. |
| `--verbose` | Also report advisory hints, and print mutation progress notes on stderr. |
| `--color auto\|always\|never` | Color human output. `auto`, the default, colors a stream only when it is a terminal, `NO_COLOR` is unset or empty, and `TERM` is not `dumb`. `always` colors a pipe too. JSON is never colored. Color adds escape sequences only: without them the text is the same bytes. |
| `--help`, `--version` | These arguments print text. On a terminal, help uses the same colors as other human output. |

Commands discover the worktree root from the current directory.
Document and scope paths are relative to the project root.
The `--packet`, `--save`, and `--path` arguments resolve from the process directory.
A document path names `README.md`, `*.md`, or `*.markdown`; any other path is `document_invalid` with exit 2.
Arguments must contain valid UTF-8 text.
The [CLI grammar](../src/presentation/cli.rs#L13) defines the command arguments.

## Configuration and document scopes

| File | Purpose |
| --- | --- |
| `memoria.toml` | The root configuration defines project rules. |
| `README.md` | Each README is a tracked document. |
| `*.md`, `*.markdown` with a marker | A Markdown file with an export, import, or section marker outside code is an opted-in document. |
| `README.memoria.toml` | An optional sidecar defines local rules beside a README. |
| `memoria.lock` | This generated file contains the latest review for each document and the active invalidations. |
| `.gitattributes` | The rule `/memoria.lock -text diff=memoria merge=memoria` prevents newline conversion and selects the [readable diff and the merge driver](state.md#7-git-settings). |

Commit `memoria.toml` and `memoria.lock` together.
Memoria owns the bytes of `memoria.lock`; do not edit it.
`memoria.lock` is not the write lock.
The [write lock](state.md#8-durability-and-locks) adds no file to the worktree, and linked worktrees receive separate locks.

Each document covers the selected sources in its own folder and below.
A nested document alone removes nothing.
A document stops covering a subfolder only when it links to or imports a tracked document strictly inside it.
No document hashes another document as an ordinary source input.
Declared imports carry the relevant export content into consumer inputs.
The [specification](specification.md#25-scope-and-handoffs) gives the complete handoff rules.

| Reference in a document | Result |
| --- | --- |
| Link or import to a tracked document in a strict subfolder | Handoff: the subfolder leaves the scope |
| Link to a same-folder, parent, or sibling document | No handoff |
| Link to unmarked Markdown, a missing path, a folder without `README.md`, or an unselected file in a subfolder | No handoff; hint `handoff_not_applied` with reason `untracked_markdown`, `missing`, `no_document_in_directory`, or `not_selected` |
| Link to a non-Markdown file, a URL, `mailto:`, or a fragment | No handoff, no hint |

A tracked document below a document that does not hand it off gets the hint `handoff_absent` on the parent.
Hints never fail a command.

The root configuration supports these defaults. The optional `section_guidance_files` list is described in [Section guides](#section-guides-section_guidance_files).

```toml
version = 3
ignore = []
include = []

[documentation]
guidance = []
guidance_files = []

[fingerprints]
default = "raw"
languages = {}

[lint]
missing_import_hint = true
```

The supported sidecar fields are `ignore`, `include`, and `documentation`.
Documentation guidance enters the review context without changing selection fingerprints.
A sidecar with only guidance does not add a selection scope to the fingerprint policy.
This rule also applies to a sidecar beside the root README.
An explicit invalidation requests review after a guidance change.

Guidance appends from the root scope toward the document scope.
Within each scope, inline entries come before file entries, and each list keeps its authored order.
Memoria does not override, deduplicate, or rank conflicting prose.

A `guidance_files` entry resolves relative to its declaring configuration file.
The destination must stay inside the project and hold a regular UTF-8 file.
These destinations are invalid: a symlink, a missing file, Git metadata, a state artifact, a configuration file, and a `README.md`.

#### Section guides: `section_guidance_files`

```toml
[documentation]
section_guidance_files = ["docs/templates/agent-commands.md"]
```

`section_guidance_files` registers section guides. A section marker names a registered guide in its `guidance` attribute (see [Advisory sections](#advisory-sections)).

- Only the root `memoria.toml` can set the key. In a `README.memoria.toml`, it fails with `configuration_invalid`, exit 1.
- Each entry resolves relative to the project root and follows the `guidance_files` destination rules.
- A registered guide must carry no Memoria marker outside code, must not also be in a `guidance_files` list, must appear once, and must hold at most 65,536 bytes. Each violation is `guidance_file_invalid`, exit 1. A missing file is `guidance_file_missing`.
- A registration reserves the file as `reserved:guidance-file`, whether or not a section names it. The file is never a source and never a tracked document.
- A registration alone applies the guide to no document. A registered guide that no section names gets the hint `section_guidance_unused`.
- Git-ignored and untracked guides are read, as for `guidance_files`.

Memoria 0.8 and earlier refuse the key as an unknown field. Upgrade every executable before you register a guide.

Configuration version 3 is required. Version 2 fails with `configuration_invalid`, exit 1, and names the cutover: change `version = 2` to `version = 3` in `memoria.toml` and in any `README.memoria.toml` that declares a version.
A sidecar version, when present, must be 3.
The retired keys `instructions` and `instruction_files` fail with the exact replacement name.
A configuration that holds both spellings fails; Memoria never selects one silently.

Source evidence: [configuration reader](../crates/memoria-infrastructure/src/config.rs#L104) and [effective policy](../crates/memoria-application/src/snapshot.rs#L1193).

<details>
<summary>Configuration syntax and glob rules</summary>

The TOML reader rejects unknown fields, duplicate keys, invalid value types, and unsupported versions.
Root configuration sections must be TOML tables.
Arrays accept string values.
Basic strings support backslash escapes.
Literal strings preserve backslashes and `#` characters.
TOML comments do not change a rule.
The configuration requires an empty `fingerprints.languages` map in this release.
Only raw byte hashing exists.

Glob patterns match whole paths relative to their configuration directory.
`*` and `?` remain within one path component, and `?` matches one Unicode character.
`[...]` supplies a character class, negated with a leading `!` or `^`, and `**` matches directories.
The pattern `directory/**` selects contents within that directory.
Braces are ordinary characters, a `.` component is skipped, and a leading dot needs no special pattern.
The parser rejects negation of a whole pattern, absolute patterns, `..`, a backslash, a trailing `/`, and a class that does not close inside its component.
Section `files` patterns use the same engine (see [Advisory sections](#advisory-sections)).

Source evidence: [TOML parser](../crates/memoria-infrastructure/src/config.rs#L104) and [glob parser](../crates/memoria-domain/src/glob.rs#L90).

</details>

### Selection order

Selection has four stages:

1. Git supplies tracked files and untracked files that Git does not ignore.
2. Memoria removes reserved inputs from source selection.
3. Root rules apply before sidecar rules, with nearer scopes last.
4. Discovery turns selected Markdown with a marker into opted-in documents, and each remaining source joins the scope of every document that covers it.

An untracked file is an input, so that a review does not miss a file that somebody forgot to add.
A clean checkout does not have that file, so a review that is current here can be pending in CI.
`check`, the human view of `review <DOCUMENT>`, and `ack` therefore print the warning `inputs_untracked`.
It gives the number of untracked inputs, the first ten paths, and the remedies:

- Add the file with `git add`, if it belongs to the project.
- Exclude it with a rule in `.gitignore` or `memoria.toml`, if nobody should commit it.
- Exclude it in `.git/info/exclude`, if only you have it.

An excluded file leaves the scope, so a review that covered it becomes pending once more.
The warning changes no exit status, and the review artifact does not contain it.

Within one scope, `ignore` rules apply before `include` rules.
An include can restore a Memoria exclusion, but it cannot restore a Git exclusion.
If Git ignores a tracked path, that file remains eligible.
Selected files that no document covers cause lint and check errors (`coverage_unowned`). A root README prevents these gaps.

<details>
<summary>Reserved inputs and repository boundaries</summary>

Reserved source inputs include configuration files, READMEs, sidecars, `.gitignore` files, referenced guidance files, `memoria.lock`, `.memoria.lock.tmp.<32 hex>`, and `.memoria/**`.
The agent integration files are also reserved, whether installed or absent: `.codex/hooks.json`, `.codex/config.toml`, `.codex/memoria-hook.json`, `.claude/settings.local.json`, and `.claude/memoria-hook.json`.
Unrelated files in those directories stay ordinary inputs.
Managed Memoria packages and their transaction artifacts are also reserved.
The tool discovers neither sources nor documents within its reserved trees.

The default package parents are `.agents/skills` and `.claude/skills`.
A custom in-project `memoria` package requires a valid `.memoria-install.json` for discovery as managed guidance.
The reserved sibling names are exact:

```text
memoria
memoria.staging
memoria.removing
memoria.install-txn.json
memoria.install.lock
memoria.backup
memoria.backup-<n>
```

Other names, such as `memoria.rs` and `memoria.config`, remain ordinary source candidates.
Nested repositories and submodules remain opaque boundaries.
This rule also applies to contents that the parent index still tracks.

Memoria rejects selected symlinks, selected paths behind symlink ancestors, and selected special files.
Excluded symlinks do not cause source errors.
A symlink at `.memoria`, its lock, or its state file prevents mutations.
A missing tracked README or sidecar counts as a deletion.
The current files determine the resulting scopes and local rules.

README discovery precedes Memoria ignore/include selection.
An eligible nested README remains a document even when Memoria excludes its surrounding source files.
A Memoria ignore rule does not hide a README.
Opted-in documents are discovered after selection: an unselected Markdown file is never a document.
A tracked README absent from the worktree is not a current document.
Markdown that is not valid UTF-8 stays a source, with the warning `document_encoding_invalid` when a line starts with `<!-- memoria:`.

Source evidence: [reserved paths](../crates/memoria-application/src/snapshot.rs#L137) and [filesystem path rules](../crates/memoria-infrastructure/src/fs.rs#L22).

</details>

<details>
<summary>Git policy and inspection limits</summary>

The fingerprint policy includes applicable repository `.gitignore` rules and Memoria selection scopes.
Host excludes affect Git eligibility but never enter the policy hash.
A rule edit makes a document pending only when it adds or removes one of the document's sources.
A rule edit that selects the same files changes the fingerprint alone, so it only refuses an artifact that was captured before the edit.
Git traversal determines which directory ignore files are active.
Ignored directories, nested repositories, and reserved trees stop that traversal.
If Git ignores an active `.gitignore` file, its rules can still affect policy.
An active directory can contribute rules without eligible source files.

An empty or comment-only ignore file contributes no rules.
The reader removes a leading UTF-8 byte order mark.
A later byte order mark remains pattern content.
Effective rule bytes retain their exact identity, even outside UTF-8.

A relative `core.excludesFile` resolves from the worktree root.
Its filename retains leading and trailing spaces.
An explicitly empty value disables global excludes without an XDG fallback.
Otherwise, Git and Memoria use the applicable configured or default path.

The Git adapter disables filesystem monitors, pagers, external diff programs, and lazy object retrieval.
It clears `core.attributesFile` and uses the empty tree as the attribute source.
Submodule content remains opaque during Git context collection.
Only a change to the recorded submodule commit counts as a parent change.

If `info/attributes` declares filters, the adapter compares raw bytes for dirty-worktree context.
It compares symlink text without opening the target.
A changed path kind or symlink ancestor counts as a change without content access.
A missing historical blob makes a diff unavailable without a remote fetch.
The command surface requires Git support for `--attr-source`.

Source evidence: [Git command construction](../crates/memoria-infrastructure/src/git.rs#L16), [Git adapter](../crates/memoria-infrastructure/src/git.rs#L260), and [ignore policy](../crates/memoria-application/src/snapshot.rs#L1193).

</details>

## Inspection commands

### `memoria onboard [review|agent|ci]`

`memoria onboard` is the starting point for a person or an agent. It prints what Memoria is, the state of the current project, one next command, and links to the guides for this release. It writes nothing and needs no installed skill.

The project block reports three facts, each with the command that completes it:

| Row | Values |
| --- | --- |
| `Memoria` | `not set up`, the document count with `all current` or the number pending, or `needs attention` with the first error code. |
| `Agent skill` | `not installed`, or each installed local skill with its state, for example `claude · outdated`. A skill whose status cannot be read shows `unreadable` with the error code. Every action names its target, because a bare agent command detects one only when exactly one of `.claude` and `.agents` exists. |
| `CI check` | `not installed`, or the managed workflow path with its state. An edited workflow is `customized, kept`: Memoria never overwrites it, and nothing is broken. When CI installs another Memoria version than this one, the row adds, for example, `CI runs 0.7.0, this is 0.10.0`, because two versions can disagree about the same document. |

Outside a Git repository, the hub omits the project block. Each topic is a short static guide: `review` gives the five review steps, `agent` the skill, and `ci` the GitHub Actions check. Every view stays under about 1,000 tokens.

JSON output contains `data.topic` (`null` for the hub), `data.project` (`null` outside a project or for a topic), `data.version`, and the exact human text in `data.text`. `data.project.setup.state` is `missing`, `configured`, or `broken`. `data.project.workflow` holds `path`, `state`, and `version`, the version that CI installs, or `null` when an edited workflow no longer holds the recorded value.

### Color

Human output is colored on a terminal. Memoria commands use the amber accent, paths a warm white, labels and separators a muted grey, pending and outdated states a gold, current states a green, and review hunks green for added lines and red for removed lines. `MEMORIA_THEME=light` or `dark` selects the palette; otherwise a light `COLORFGBG` background selects the light one. `COLORTERM=truecolor` or `24bit` selects 24-bit colors, and other terminals get the nearest of 256 colors. Pipes, files, CI logs, and agents read plain text unless `--color always` is given.

### Shell completions

`memoria completions bash|zsh|fish` prints a script without project discovery or installation.
JSON output contains `data.shell` and the same full script in `data.script`.

Create the script for your shell:

```sh
# Bash
memoria completions bash > /tmp/memoria.bash
source /tmp/memoria.bash

# Zsh
mkdir -p ~/.zsh/completions
memoria completions zsh > ~/.zsh/completions/_memoria
fpath=(~/.zsh/completions $fpath)
autoload -Uz compinit
compinit

# Fish
mkdir -p ~/.config/fish/completions
memoria completions fish > ~/.config/fish/completions/memoria.fish
```

### `memoria explain <DOCUMENT>`

This read-only command explains why one document is current, pending, waiting, or never reviewed.
Use it for any document, including a current one, which `memoria review <DOCUMENT>` refuses with `review_not_pending`.
It reports changed paths, hashes, lengths, policy, guidance, imports, invalidations, and locally verified Git hunks.

The default human view gives the state, the scope, the semantic review requests, each change with its hunk or its `No hunk (<code>)` reason, and one next step for that state.
A current document gets "no review needed", never a review command.
A document that waits for a provider gets that provider first.
A document whose import is older than its provider's export gets `memoria render <DOCUMENT>` only, the same first step that the plan uses.
The render can restore bytes that a review already covered, so the view then asks you to run `memoria explain` again instead of predicting a review.
`--full` adds the manifests, the policy, and every evidence field.
It does not acquire a write lock, fetch Git objects, or acknowledge a review.
`status --explain <path>` remains the separate source-selection explanation.

The JSON result has `kind="freshness_explanation"`.
It includes state fields, `document_kind`, `scope` (files, handoffs, and incoming handoffs), `changes`, `policy`, `guidance`, `evidence`, `before_manifest`, and `current_manifest`.
A missing previous review produces a null previous manifest.
Evidence records give baseline verification, expected and observed hashes and lengths, and a fixed unavailable-hunk reason code.
Only a verified baseline permits a hunk.
Unavailable hunks alone do not fail the command.

The lock stores previous policy and guidance hashes, not previous rules or prose.
The result labels that missing context `not_stored`.
Current policy scopes retain their order and exact rule bytes, with base64 for non-UTF-8 rules.
Guidance remains advisory, and a guidance-only change does not create a pending cause.
The command preserves whole-file freshness even for a one-line comment change.

Within the lookup budgets, equal inputs and equal local Git evidence produce equal JSON.
Limits are 32 MiB of decoded evidence, 100,000 records, and 64 MiB of buffered output.
Old bytes and generated hunks count toward the evidence limit.
A whole-result refusal returns `explain_limit_exceeded` with exit 1 and no partial success result.

### `memoria state diff <OLD_LOCK> <NEW_LOCK>`

This read-only command compares two explicit lock snapshots without project discovery.
Both paths resolve from the invocation directory, even with `--root`.
It compares saved records, not current source freshness.
It does not convert files or store history.

The JSON result has `kind="state_diff"`, frame metadata, `byte_equal`, `logical_equal`, and ordered `changes`.
Each change has a path, presence flags, and before/after values.
Presence flags distinguish absent values from stored nulls.
Files match by path, imports by provider and export ID, and invalidations by ID.
Both old and new notes remain visible.

Equal and different snapshots both succeed with exit 0.
Invalid snapshots retain state diagnostics and exit 4, with the failing operand identified.
Each input retains the existing 64 MiB limits and expansion checks.
The comparison has a 256 MiB buffered output limit.
An output refusal returns `state_comparison_limit_exceeded` with exit 4.

### `memoria state merge-driver <BASE> <OURS> <THEIRS>`

Git runs this command during a merge or a rebase, after the [setup in the state guide](state.md#7-git-settings).
It merges three versions of `memoria.lock` by document and replaces `OURS` with a format 3 lock.
The state guide lists which review stays.
An empty `BASE` file means that the branches have no common version.

The paths resolve from the invocation directory, even with `--root`.
The command reads no configuration, project file, or Git data, and it makes no freshness claim.
It takes no write lock, because Git gives it temporary files.

Every refusal exits 1, which Git reports as an ordinary conflict, and leaves `OURS` unchanged.
`state_merge_refused` means that the invalidations of the two versions cannot be matched safely.
A version that the command cannot read keeps its state diagnostic, such as `state_corrupt` or `state_unsupported_schema`.

Human output goes to stderr, because Git commands such as `git merge-tree` print their own result on stdout.
The JSON result has `kind="state_merge"` and two lists of documents: `one_side` for reviews that changed in one version, and `both_sides` for reviews that changed in both.
A failure to deliver this output does not change the exit status, because Git reads that status as the merge result.

| Command | Result |
| --- | --- |
| `memoria status [--explain <path>]` | It shows documents, handoffs, overlaps, selected bytes, review state, guidance counts, and exclusions. |
| `memoria status --summary` | It emits bounded counts only. |
| `memoria guidance [<DOCUMENT>]` | It shows the documentation guidance that applies to a document. |
| `memoria lint` | It examines configuration, coverage, markers, exports, imports, cycles, and navigation. |
| `memoria review` | It shows pending documents in dependency order and the next action. |
| `memoria check [--base <COMMIT>]` | It requires valid structure, current reviews, and current import copies. With `--base`, only for what your change touched. |
| `memoria graph` | It shows documents, handoffs, overlaps, and import and navigation edges with review state. |
| `memoria state inspect [--file <path>]` | It decodes committed state and shows its framing. |

Every command in this table is read-only.
None of them creates a lock, a temporary file, or a directory.

`status` also shows active invalidations, uncovered files, disconnected documents, and repository boundaries.
Its `data` holds `documents`, `readmes`, `opted_in_documents`, `handoffs`, and `overlapping_sources`, and each document entry holds `document_kind`, `scope_files`, and `handoffs`.
The human view starts with "Documents N: M READMEs, K opted-in documents; H handoffs; S sources covered by more than one document".

`status --explain <path>` names the rule chain for one path.
For a selected source it adds `covered_by`, the documents whose scope contains it, and `handed_off`, each handoff `{by, to, subtree, via, line}` whose subtree contains it.
It also adds `sections`: each valid section `{document, id, via}` that maps the source, where `via` lists the `files` tokens that name it.
For a tracked document the outcome is `document`, and `document` holds its `kind`, `scope_files`, `scope` (every source in its scope, sorted), `handoffs`, `handed_off_by`, `section_state` (`absent`, `valid`, or `invalid`), and `sections`.
Each entry of `sections` is `{id, files, sources, unmatched}`: the authored tokens, every source they expand to in the current scope, and the tokens that match nothing.
The human view prints one `section` line for each, followed by its sources.
A normal Markdown link supplies navigation without creating a review dependency, except a link to a tracked document in a strict subfolder, which is a handoff.
Local navigation decodes URL path escapes once and leaves `+` literal.
Invalid encodings or paths outside the root do not create navigation edges.

`lint` fails with exit 1 for structural errors.
Its `imports_outdated` and `navigation_disconnected` warnings do not fail lint.
Its `missing_import_hint` diagnostics remain optional hints.
The configuration key `lint.missing_import_hint: false` suppresses those hints.
Only `lint` reports `section_pattern_empty`, a hint for each section token that matches nothing.
Only `lint` reports `named_file_uncovered`, a hint for each document that names a file which no document covers, because a pattern such as `ignore = ["**"]` leaves it out.
Such a file can change without making the document that explains it pending, so `details.files` lists what `include` could add.
A name counts when it is in a code span with a `/` or in a link, and the file exists; an ignore pattern that names a folder or a file never causes the hint, wherever it stands in the list. An imported text counts for its provider only.
`check` treats outdated imports as errors and fails for pending reviews.
A changed-guidance count is a hint in `check`, and it never fails the command.

### `memoria check [--base <COMMIT>]`

A failing `check` prints one line for each pending document with what changed, then the next command:

```text
FAILED: 2 documents need review
  billing/README.md · input changed: billing/tax.rs
  README.md · input changed: billing/README.md · waiting on billing/README.md
Review what your change affected before you push or hand over. To see only those documents, name the branch you started from: memoria check --base main
Next: memoria review billing/README.md
```

Structure errors and outdated imports keep their own diagnostics above that list.
JSON holds the causes in `data.pending` and the same step in `data.next_action`, which is `null` while a structural error stops every review.

With `--base <COMMIT>`, `check` fails only for documents that your change touched, and lists the older pending ones without failing for them:

```text
FAILED: 1 document needs review
  billing/README.md · input changed: billing/tax.rs
Older, not from your change: 1 document needs review
  search/README.md · input changed: search/index.rs
Review these before you push or hand over.
Next: memoria review billing/README.md
```

`<COMMIT>` is a branch, a tag, or a commit, such as `main`.
Your change starts at the last commit that HEAD shares with it, and includes files that you did not commit yet.
For work directly on `main`, use `--base origin/main`.

A pending document belongs to your change when the change did one of these things:

- It edited the document, one of its sources, or a text that the document imports.
- It added, removed, or moved a source, or changed a rule or a document that decides which files the document covers.
- It changed the review record of the document, or requested a review.

When Memoria cannot tell, for example because the older commit has no readable `memoria.lock`, the document belongs to your change.
Outdated imports follow the same rule. Structure errors always fail.
If one of your documents waits for an older one, `Next` names the older one, because its review must come first.
JSON adds `data.base` with `reference` and `commit`, `data.older_pending`, and `data.older_outdated_imports`.
`data.pending` and the `review_pending` diagnostics then hold only what fails the check.

A name that Git does not know gives `base_not_found`, and a commit without shared history gives `base_unrelated`. Both exit with status 2.
A shallow clone causes the second one, so give the checkout enough history.

`data.lock_committed` is `false` when `memoria.lock` differs from HEAD, and `null` without a commit to compare. A passing human check says it too, because CI reads only the committed lock.

### `memoria status --summary`

Summary mode uses the same snapshot and freshness logic as ordinary status.
It emits counts without per-document manifests, source content, full guidance, or exclusion explanations.
It rejects `--explain` as a usage error.

Its `data` object holds `documents`, `readmes`, `opted_in_documents`, `handoffs`, `overlapping_sources`, `selected_files`, `selected_bytes`, the four review counts, guidance counts, the `unowned` (uncovered) and disconnected counts, invalidation counts, and diagnostic counts.
Waiting can overlap current, pending, or never-reviewed status.
These counters are not disjoint categories.

### `memoria guidance [<DOCUMENT>] [--changed]`

Without a path, the command shows the effective guidance of the root README.
It also lists each scope that adds guidance, with the command that inspects that scope.
When the project registers section guides, it also lists each one under "Registered section guides", with the number of documents and sections that name it.
JSON adds `data.section_guides[] = {source, documents, sections}` in that case only.
With a path, it shows that document's entries, exact sources, digest, and applicable scope.
A document's guidance comes from the configuration scopes in its folder and above it.

The command works for current documents.
It needs no review artifact, and it changes no state.

Its `data` object holds `document`, `digest`, `entries`, `sources`, `scopes`, `reviewed_digest`, and `changed_since_review`.
Each entry holds `scope`, `source`, `kind`, and `text`.
The empty scope string is the repository root.
Entry kinds are exactly `inline`, `file`, and `section`.
Project entries (`inline`, `file`) come first. Section guide entries follow, one for each distinct guide that the document's sections name, sorted by path.
A `section` entry has the root scope and also holds `sections`: one `{id, heading, lines: [first, last]}` object for each section that names the guide.
The `sections` list is presentation only. It is not part of the digest.

When a section guide applies, the human view prints two labelled layers: "Project guidance, in applied order. It applies to the whole document:" and "Section guides:", where each guide names its sections and line ranges.
It then prints this rule once: "Project guidance applies to the whole document. A section guide adds to it for the sections that name it. If they conflict, follow project guidance and report the conflict."
A document that names no guide prints the 0.8 view.

#### Guidance assessment: `--changed`

`memoria guidance --changed` lists the reviewed documents whose effective guidance differs from the guidance that their last review saw.
It groups them by the pair of digests: the digest at review time and the current digest.
Each group lists its documents and its current guidance sources.
The command is read-only. It records no assessment and makes no document pending.

`--changed` cannot be combined with a document path. That combination is a usage error with exit 2.

The JSON `data` object holds `kind` (`guidance_assessment`), `changed_documents`, and `groups`.
Each group holds `reviewed_digest`, `current_digest`, `documents`, and `sources`.
With no change, `groups` is empty and the human view prints "No reviewed document has changed guidance."

The review plan reports the same count once.
Its JSON `data.guidance_assessment` is `null`, or `{"changed_documents": n, "command": "memoria guidance --changed"}`.
`memoria check` counts them in `data.guidance` and never fails for them. With `--verbose` it adds the advisory `guidance_changed` hint.

To act on the assessment, request the review of each affected scope with `memoria invalidate`.
A document left alone stays listed until its next acknowledgement records the current guidance digest.

### `memoria state inspect [--file <path>]`

Without `--file`, the command inspects `memoria.lock` in the selected project.
A missing file returns `state_missing` with exit 4.
With `--file`, it resolves the path against the invocation directory, works outside Git, and needs no configuration.
The human view then leaves out the path, so that two files with equal bytes give equal output.

Inspection decodes stored bytes.
It makes no freshness claim, and it offers no export, import, reset, or migration.
It reads lock formats 2 and 3 and reports `format_version`.
Each record in `data.state.reviews` has `coverage_evidence`: `null` when the record has no evidence, or the sorted list of folders that the acknowledged scope handed off.
The human view shows `coverage evidence: auth/, docs/`, `coverage evidence: none handed off`, or `coverage evidence: not recorded`.
The [state guide](state.md) describes the format, the limits, and the recovery procedure.

The review plan orders providers before consumers, with path order for ties.
`data.next_ready` names the first ready document.
`data.next_action` names the required `render` or `review` action for that document.
If its imports are outdated, a ready document still requires `render` before a review.
Each pending task adds `document_kind`, `scope_files`, and `co_covering`, the other documents that cover a source that changed for it.
The human plan starts with "Review plan: N pending documents (dependency order)" and gives one line per document with its kind, its causes, and whether it is ready.

Source evidence: [plan](../crates/memoria-application/src/usecases/plan.rs), [lint](../crates/memoria-application/src/usecases/lint.rs), and [check](../crates/memoria-application/src/usecases/check.rs).

## Review requirements

```sh
memoria review <DOCUMENT> [--max-bytes <n>] [--full] [--save <DIR>] [--details] [--format json]
```

A review requires a pending document. Its providers must permit review, and
its import copies must be current.

The default result is a review manifest. The manifest states what the reviewer
must read and why the reviewer cannot read less. It contains no document body,
no source body, no import body, no historical content, and no guidance prose.
Read the listed paths with ordinary file tools.

The manifest (`manifest_version` 3) reports the document and its kind, its
scope and handoffs, the review revision, the token, the bound snapshot
digests, the previous review, the changed inputs with their relationships,
the review mode, the suggested sections, the suggested reads, the downstream
consumers and co-covering documents, the guidance references, the covered
invalidations, bounded counts, and the built-in workflow steps.

The human view is change-first:

1. A header: "Review auth/flows.md — opted-in document, pending since revision 1".
2. The scope: its size and each handoff with its kind and line.
3. The baseline: revision, reviewer, and result.
4. "What changed since that review", one line per change with its relationship.
5. Semantic review requests.
6. "Also pending for the same changes": co-covering documents, at most 10 lines.
7. "Downstream": export consumers, at most 10 lines.
8. "How to read": the mode and its reasons, suggested sections, the reads, the whole-document pass, and the guidance command. In a full baseline, the reads are labelled "Read first:" and hold the document and the changed inputs. When a section's `files` rules match an added or a removed source, a row such as `deploy/runbook.md section "release" (describes added deploy/rollback.sh)` names where the text about that file belongs. The next line counts the unchanged sources and imports that the review must also cover, and names `memoria status --explain <DOCUMENT>`, which lists every source in the scope. When nothing else is in the scope, the line says "Rest of the scope: none". The artifact does not list the unchanged sources, so its size stays proportional to the changes. A suggested section that names a guide ends with `· guide: <path>`. When section guides apply, the guidance line ends with "(project guidance and N section guides)".
9. "Next": read and edit, save a fresh artifact, and acknowledge.
10. Only when a hunk was cut: the line "Complete hunks: memoria review DOCUMENT --details".

Under each change line in item 4, the human view shows the verified Git hunk for that input, with the same evidence rules as `memoria explain`.
It shows at most 40 hunk lines for one change and 160 lines in total.
If Git no longer holds the reviewed bytes, one `No hunk (<code>): <reason>` line replaces the hunk.
An added input shows no hunk line.
The hunks are human context only. The manifest, the JSON output, and the saved artifact carry no hunk.

`--details` adds the token, the digests, per-input sizes and hashes, counts, and at most 10 section guide paths (then `+N more`) to the human view, and shows all computed hunks without display truncation. If evidence computation exceeds its budget, hunks can be omitted without a reason, even with `--details`.

### A complete manifest

This is one captured `review_manifest` envelope, exactly as the built
executable wrote it for a small project in which `auth/login.rs` changed
after every document was acknowledged.
The document is the opted-in `auth/flows.md`, whose section `login` maps that
source, so the review is a focused candidate with one suggested section.
`auth/README.md` covers the same folder, so it appears as a co-covering
document.

<!-- documented-manifest-example -->
```json
{
  "command": "review",
  "data": {
    "artifact_digest": "d9d32df89a099a78",
    "baseline": {
      "evidence_status": "verified",
      "recorded_commit": "d581480ea210251eb43f90a0ca3721d1c64e6cab",
      "result": "no-update",
      "reviewer": "fixture",
      "revision": 1,
      "token_digest": "4f9ff5808cbf17ff"
    },
    "changes": [
      {
        "after_bytes": 19,
        "after_hash": "d34917e84a73a8f6",
        "before_bytes": 14,
        "before_hash": "3e66e2ce1ec9dd61",
        "change": "changed",
        "identity": "auth/login.rs",
        "kind": "file",
        "relationship": {
          "also_covered_by_total": 1,
          "export_id": null,
          "kind": "scope_source",
          "provider": null,
          "sections": [
            "login"
          ],
          "unrecorded_reason": null
        }
      }
    ],
    "counts": {
      "handoffs": 0,
      "imports": 0,
      "raw_input_bytes": 159,
      "scope_files": 3,
      "suggested_sources": 1
    },
    "covered_invalidations": [],
    "document": "auth/flows.md",
    "document_kind": "opted_in",
    "downstream": {
      "co_covering": [
        {
          "document": "auth/README.md",
          "document_kind": "readme",
          "status": "pending"
        }
      ],
      "co_covering_total": 1,
      "consumers": [],
      "consumers_total": 0
    },
    "guidance": {
      "changed_since_review": false,
      "command": [
        "memoria",
        "guidance",
        "auth/flows.md"
      ],
      "digest": "bb97f9223e4cba99",
      "references": []
    },
    "inputs": [
      {
        "bytes": 114,
        "export_id": null,
        "hash": "68db31dcdffd1432",
        "kind": "document",
        "path": "auth/flows.md",
        "role": "whole_document"
      },
      {
        "bytes": 19,
        "export_id": null,
        "hash": "d34917e84a73a8f6",
        "kind": "file",
        "path": "auth/login.rs",
        "role": "changed_source"
      }
    ],
    "kind": "review_manifest",
    "manifest_version": 3,
    "review": {
      "fallback_reasons": [],
      "mode": "focused_candidate",
      "sections": [
        {
          "files": [
            "login.rs"
          ],
          "guidance": null,
          "heading": "Login",
          "id": "login",
          "lines": [
            4,
            6
          ],
          "matched": 1,
          "sources": [
            "auth/login.rs"
          ]
        }
      ],
      "whole_document_pass": true
    },
    "review_revision": 1,
    "scope": {
      "files": 3,
      "handed_off_by": [],
      "handed_off_by_total": 0,
      "handoffs": [],
      "handoffs_total": 0
    },
    "snapshot": {
      "baseline_digest": "7128fc4d1de1fa3b",
      "context_digest": "ac6f9a256466da33",
      "guidance_digest": "bb97f9223e4cba99",
      "inputs_digest": "659dabed259ca916",
      "selection_version": 2
    },
    "token": "mrv3.1e0b8f5d35052cfa",
    "workflow": {
      "policy": "section-review-v2",
      "steps": [
        "Read current guidance and covered reasons.",
        "Inspect the changes, their relationships, and suggested sections.",
        "Expand uncertain context or use the full baseline.",
        "Read the whole document.",
        "Capture a fresh artifact after edits and reconcile before acknowledgement."
      ]
    }
  },
  "diagnostics": [
    {
      "code": "navigation_disconnected",
      "column": null,
      "details": {
        "scope_files": 3
      },
      "line": null,
      "message": "no link or import path from the root README reaches this document",
      "path": "auth/flows.md",
      "severity": "warning"
    },
    {
      "code": "navigation_disconnected",
      "column": null,
      "details": {
        "scope_files": 1
      },
      "line": null,
      "message": "no link or import path from the root README reaches this document",
      "path": "legacy/README.md",
      "severity": "warning"
    }
  ],
  "ok": true,
  "schema_version": 3
}
```

The test suite regenerates the same fixture with the built executable and
checks that the production decoder accepts these exact bytes. A fresh run
produces different digests, a different token, and a different recorded
commit, because those bind the exact snapshot and the exact prior review.
This example is a fixture capture. Copying it acknowledges nothing.

Reading the envelope:

| Field | What the capture shows |
| --- | --- |
| `schema_version`, `kind`, `manifest_version` | `3`, `review_manifest`, `2`. This release accepts these values only. |
| `document`, `document_kind`, `scope` | `auth/flows.md`, `opted_in`, and its scope of three sources with no handoffs. |
| `token`, `artifact_digest` | The snapshot token, and the integrity digest over the envelope without that field. |
| `snapshot` | The four recorded digests, and `selection_version: 2`. The token binds three of them directly, and `context_digest` binds `guidance_digest`. |
| `baseline` | The prior review, with `evidence_status: verified`: the reviewed bytes were recoverable. |
| `changes` | One changed source, with both sides' lengths and hashes, and its relationship: a scope source that section `login` describes, also covered by one other document. |
| `review` | `focused_candidate` with no fallback reasons, one suggested section, and the always-required whole-document pass. |
| `inputs` | The document with role `whole_document`, and the changed source with role `changed_source`. Advice, not the complete inventory. |
| `downstream` | No export consumers, and `auth/README.md` as the one co-covering document. |
| `guidance` | The effective digest, the references, and the command that prints the text. No authored prose. |
| `counts` | The complete scope: three files, no imports, the raw input bytes, and no handoffs. |
| `workflow` | The built-in policy `section-review-v2` and its five fixed steps. |

An older example is regenerated, never migrated. Run `memoria review` again.

### Advisory sections

Any tracked document can map one part of its prose to the sources it describes:

```markdown
<!-- memoria:section id="persistence" files="handle.go service.go" -->
## Saving and synchronizing

Save writes a local archive. Sync also uploads the archive.
<!-- /memoria:section -->
```

Both markers sit at column zero. The attribute order is fixed. Exactly one
space separates two tokens. The identifier matches
`[A-Za-z][A-Za-z0-9_-]{0,63}` and stays unique inside one document. Each token
is relative to the document's folder. The body must open with a Markdown heading.

A section describes a kind of file, so a token can be a pattern or an
exclusion as well as a path:

```markdown
<!-- memoria:section id="auth" files="src/auth/** !src/auth/tests/** !src/auth/generated.rs" -->
## Authentication
<!-- /memoria:section -->
```

| Token | Meaning |
| --- | --- |
| A literal path, such as `handle.go` | One selected regular source file in the document's scope: not a tracked document, not a handed-off file. Otherwise the mapping is invalid. |
| A pattern, with `*`, `?`, or `[` | Every source in the document's scope that matches. It uses the same glob rules as `ignore` and `include`. |
| `!` and a path or a pattern | Removes the matching sources from the section. |

The section maps every included source minus every excluded one, in any token
order. Exclusions alone are invalid. A pattern matches only the document's
effective scope, so it never matches a tracked document, a guide, an ignored
file, or a handed-off folder. Braces are rejected. A file whose name starts
with `!` cannot be named by a literal path; a pattern can still match it.

A pattern or an exclusion that matches nothing keeps the mapping valid.
`memoria lint` reports each one as the hint `section_pattern_empty`. Other
commands do not repeat it. `memoria status --explain <document>` lists each
section's tokens, every source they match, and the tokens that match nothing.

Sections do not nest. An export or an import can sit wholly inside a section.
A section cannot sit inside or cross an export or an import. Marker text
inside fenced or indented code is inert.

A section can also name one registered section guide in a last `guidance`
attribute. The path is relative to the document's folder, like an import
`src`, and must resolve to an entry of `section_guidance_files`:

```markdown
<!-- memoria:section id="commands" files="justfile" guidance="docs/templates/agent-commands.md" -->
## Commands
<!-- /memoria:section -->
```

A section with `guidance` and no `files` is a guide-only section. A change
never suggests it. Adding a guide-only section changes the mapping identity
once. Adding `guidance` to a mapped section does not.

| Problem | Code | Result |
| --- | --- | --- |
| A malformed `guidance` attribute or path, an escape above the root, or more than 64 distinct guides in one document | `section_guidance_invalid` | Error, exit 1 |
| The path is not in `section_guidance_files` | `section_guidance_unregistered` | Error, exit 1 |
| A bad `id` or `files` with a valid `guidance` | `section_mapping_invalid` | Warning. The guide still applies. |
| `files` names a registered guide | `section_mapping_invalid` | Warning that names the cause |

A guide changes no input. An edit to a guide is a guidance change for the
documents that name it: `memoria guidance --changed` lists them, and an `ack`
of an artifact saved before the edit fails with `guidance_changed`.

A section is advice. It adds or removes no input and has no separate
freshness. A pattern changes no scope: an added file is a changed path set,
so its review is a full baseline. The change still names the sections whose
patterns match it, and the next change to that file can suggest them. One invalid mapping withdraws the advice of the whole document,
because partial
advice cannot narrow a review. Memoria then reports `section_mapping_invalid`
as a warning with the path, the line, and a precise reason. `lint` does not
fail because of section advice alone. `review` selects the full baseline.

The [specification](specification.md#461-map-document-sections-to-sources) gives
the complete grammar and every rejection rule.

### Review mode and fallback reasons

`data.review.mode` is `focused_candidate` or `full_baseline`.

`focused_candidate` means technical eligibility only. It does not certify the
previous review. Without explicit trust in that review, use the full baseline.

`full_baseline` means all current scope sources, all current import bodies,
the whole document, the effective guidance, and every active covered reason.
`data.review.fallback_reasons` gives one entry for each cause.

| Code | Cause |
| --- | --- |
| `unmapped_change` | No valid section describes a changed source. |
| `path_set_changed` | A source entered or left the scope. A rename appears as both. |
| `baseline_missing` | The document has no previous review. |
| `baseline_unavailable` | The reviewed bytes could not be verified. The message names the history reason. |
| `mapping_invalid` | The document's section mappings are unusable. |
| `mapping_changed` | The section associations changed since the last review. |
| `handoff_changed` | A handoff appeared or disappeared, so a subtree left or entered the scope. The identity is the subtree. |
| `coverage_unrecorded` | A source entered the scope, and the last review of this document did not record its handed-off folders. The identity is the source path. |
| `document_classification_changed` | A Markdown file gained its first marker or lost its last, so it left or joined the scope. |
| `policy_changed` | The effective selection policy changed, and a source entered or left the scope. |
| `imports_changed` | An imported contract changed. |
| `semantic_invalidation` | An explicit reason requires a semantic review. |
| `guidance_changed` | The effective guidance changed since the last review. |

`data.review.whole_document_pass` is always `true`. A suggested reading list
never replaces the whole-document pass.

### Relationships and downstream

Each entry in `data.changes` has a `relationship`:

| `kind` | Meaning |
| --- | --- |
| `own_text` | The document's own text changed. |
| `scope_source` | A source in the scope changed. `sections` names this document's valid sections that map it. |
| `handoff` | A source entered or left the scope because a handoff changed. |
| `coverage_unrecorded` | A source entered the scope, and the former coverage is not recorded. `unrecorded_reason` gives the reason. |
| `import` | An imported export body changed. `provider` and `export_id` name it. |
| `selection_policy` | The effective selection policy changed. |

`also_covered_by_total` counts the other documents that cover the same source.
`unrecorded_reason` is `null` except for `coverage_unrecorded`.

### Coverage unrecorded

`memoria ack` records the folders that the document's scope handed off. A
later review uses that record to classify a source that entered the scope:
inside a recorded folder, the result is `handoff_changed` with the shallowest
such folder. Otherwise, it is `path_set_changed`.

A record from lock format 2 (Memoria 0.6, or an earlier 0.7 build) has no
such record. For it, Memoria tries to rebuild the recorded token from each
subset of candidate folders. An exact match proves the former handoffs. The
proof exists only if all of these conditions are true. Memoria examines them
in this order, and the first one that fails is the reason:

| Condition | `unrecorded_reason` when it fails |
| --- | --- |
| The record is the document's first review. | `revision_not_first` |
| The review acknowledged no invalidation. | `acknowledged_invalidations` |
| The previous document text is available. | `previous_text_unavailable` |
| Each layout tried has at most 12 candidates. | `candidate_limit` |
| One subset reproduces the recorded token digest. | `no_matching_reconstruction` |

Each layout costs at most 4,096 token computations, so at most 8,192 for one
document. The proof runs only for a record without evidence, and only when a
source entered its scope.

If the proof is not available, the review reports `coverage_unrecorded` for
each added source, with this message: "`<path>` entered this document's
scope. This document was last reviewed by a release that did not record
handed-off folders, so Memoria cannot tell whether a handoff ended or the
source is new (`<reason>`). Review the complete current scope. The next
acknowledgement records the coverage." The human phrase is "entered the scope;
former coverage not recorded (<reason>)". The mode is `full_baseline`, as for
every fallback.

`data.scope` holds `files`, `handoffs[] {subtree, target, via, line}`, and
`handed_off_by[] {parent, via, line}`. `data.downstream` holds
`consumers[] {export_id, consumer, consumer_kind, status,
waits_for_this_document}` and `co_covering[] {document, document_kind,
status}`. Each list holds at most 64 entries, with a `*_total` beside it. The
human view shows 10 lines, then "and N more; `memoria graph` lists all".
Downstream is shown for judgment. It is not bound into the token, and it is
not a semantic-change detector.

### Suggested reads

`data.inputs` lists identities, not the complete scope inventory. Each
entry has a `role`: `whole_document`, `changed_source`, `section_context`, or
`current_import`. For the complete inventory, invoke `memoria status` or
produce a full export.

Each `data.review.sections[]` entry holds `files`, the authored tokens, and
`matched`, the number of sources they expand to. Its `sources` are the reads
for that section: every literal path, and each pattern match that changed.
They enter `data.inputs` with the role `section_context`. An unchanged pattern
match is not listed. `status --explain <document>` lists the complete
expansion. The human view prints a pattern section as its tokens, then
`(N matches; read ...)`.

The line range in `data.review.sections[].lines` is a 1-based inclusive hint
for the current document bytes. The complete document hash binds every byte.

### Full export

```sh
memoria review <DOCUMENT> --full --format json
```

`--full` produces the complete offline export instead of the manifest. The
export contains the document under `data.content.document`, every scope file, imported exports, previous
review, documentation guidance, and covered invalidations. It also identifies
changed inputs, exports, consumers, and available diffs. Text content uses
UTF-8, and other content uses base64.

The export repeats the manifest under `data.requirements`. It adds
`data.binding`, which holds the canonical context descriptors and the prior
record. The prior record in `data.binding.baseline` includes its
`coverage_evidence`, because the baseline encoding binds it. A reader can
recompute the token from the file alone.

The guidance shape is `data.context.guidance`. A section guide entry adds
`sections`, as in `memoria guidance`. The digest is recomputable from the four
fields `scope`, `source`, `kind`, and `text` of each entry, and `ack` refuses an
export whose guidance text does not produce its digest
(`packet_content_mismatch`).

```json
{
  "guidance": {
    "digest": "0123456789abcdef",
    "entries": [
      {
        "scope": "",
        "source": "memoria.toml",
        "kind": "inline",
        "text": "Explain the operational workflow before implementation details."
      }
    ]
  }
}
```

### Versions and transport

Every CLI JSON envelope uses schema version 3. The manifest uses
`kind: "review_manifest"` and `manifest_version: 3`. The full export uses
`kind: "focused_review"` and `packet_version: 5`. `packet view` uses
`view_version: 3`.

Version 3 manifests add `review.sections[].files` and `review.sections[].matched`
(see [Suggested reads](#suggested-reads)), `review.sections[].guidance` (the guide path or
`null`) and `section` entries in `guidance.references`, each with `sections`
(the ids of the sections that name it). A section reference's `entry_index`
counts the section entries. Version 5 exports carry each section guide's exact
text. The token contains 21 bytes with the form `mrv3.<16 hex>`.

Memoria accepts the current versions only. An artifact from Memoria 0.8
(`manifest_version: 2` or `packet_version: 4`) or 0.6 is refused with
`packet_schema_invalid` and the text "…`manifest_version` is 2; this release
accepts 3 only. Run `memoria review PATH --format json` again…". Memoria
converts nothing and upgrades nothing. Review artifacts are disposable.
Produce a new one.

### Saved artifacts: `--save <DIR>`

`memoria review <DOCUMENT> --save <DIR>` writes the JSON artifact into `DIR`.
It works with or without `--full`, and it requires a document: without one it
fails with `save_requires_document`, exit 2.

The command validates the arguments, builds the snapshot, and encodes the
artifact under the hard limits before it checks the destination, so a limit
refusal writes nothing. The canonical path of `DIR` must not equal or lie
under the canonical Git worktree root, including ignored folders and `.git`
(`save_destination_in_project`, exit 2, with a `mktemp -d` hint). This guards
against accidental self-invalidation; it is not a security boundary.

After that check, the command creates `DIR` and its missing parents with mode
0700, because a saved artifact can hold project content. An existing folder
keeps its mode. A path that cannot be a folder is `save_destination_invalid`,
exit 2: a file or a broken link is in the way, or `..` follows a missing folder.

The file name is `memoria-<manifest|full>-<slug>-<hex16>.json`. The slug
replaces every byte outside `[A-Za-z0-9._-]` with `_`, capped at 96 bytes, and
`hex16` is the token's hexadecimal part. An existing name takes a suffix `-2`
to `-99`; after that the command fails with `save_name_exhausted`, exit 3.
The file is created exclusively with mode 0600, never follows a symlink at the
final name, and is synced before close. On a write error the file is removed
and the command fails with `save_failed`, exit 4; `details.leftover` names a
file that could not be removed. A crash can leave a truncated file, which
`ack` rejects.

The saved bytes are exactly the bytes that `--format json` prints for the same
snapshot. `review` stays read-only for the project: no lock and no state.
With `--save`, JSON output is a receipt: `{kind: "saved_review_artifact",
path, artifact_kind, bytes, document, document_kind, review_revision, token,
artifact_digest, mode, ack_command}`. Human output is the review view, then
`Saved: <path>` and the `ack` command. A receipt passed to `ack` fails with
`packet_schema_invalid`.

Both artifacts acknowledge from a file or from stdin. Human output supports
reading only. The [workflow](workflow.md#2-open-the-review) stores the
artifact outside the project.

### Limits

| Limit | Value | Applies to |
| --- | --- | --- |
| Default raw inputs | 8 MiB | Both artifacts |
| Maximum raw inputs through `--max-bytes` | 32 MiB | Both artifacts |
| Serialized output | 64 MiB | Both artifacts |
| Array elements and nesting | 100,000 elements and 32 containers | Both artifacts |
| Decoded content | 32 MiB | Full export |

Raw inputs contain the document, its scope files, and imported export bodies.
A manifest does not remove the input-collection limits. It also does not imply
constant-memory snapshot building.

Decoded content counts the transported bytes: current content, guidance text,
available old content, and generated diff text. Only the full export carries
those bytes, so only the full export can exceed that limit. Large guidance
produces an explicit limit error on the export. It never disappears through
silent truncation.

A manifest stays proportional to the number of changes, not to the size of the
scope. Required entries are never truncated.

`size.record_count` counts array elements across the entire full-export
envelope and its diagnostics. The producer encodes the artifact before either
output format can use it. Acknowledgement recomputes the counts and rejects
inconsistent values.

<details>
<summary>Refusals and unavailable history</summary>

A size refusal returns `packet_too_large` without a token and without a
partial manifest.
If the refusal envelope fits the hard limits, it contains the full input manifest.
Otherwise, `data.manifest_omitted` is true and `data.manifest_summary` contains bounded counts and hashes.
The diagnostic supplies the same counts in human and JSON output.
The tool does not omit required content to force a successful artifact within a limit.

Old file content comes from a verified local commit.
The bounded lookup examines the previous reference first.
The content must match the reviewed length and hash before it can supply a diff.
Without that match, the review marks the evidence unavailable and supplies current content.
A manifest reports the same fact as the `baseline_unavailable` fallback reason
and as `data.baseline.evidence_status`.
The state does not store old export bodies.
The bounded lookup can recover matching export bodies from historical provider documents.
A rejected acknowledgement can compare imports against the bytes in a supplied
full export. A manifest carries no old bytes, so its conflict names the changed
digest categories instead of exact hunks.

Source evidence: [packet construction](../crates/memoria-application/src/usecases/prepare_review.rs) and [packet codec](../crates/memoria-infrastructure/src/packet.rs#L268).

</details>

## Saved export views

The [method and results](development/review-context.md) report the observed
reading costs and their limits.

The default human review shows the baseline, the changes, the review mode, the
fallback reasons, the suggested reads, and the next command. It shows bounded verified hunks, but no complete source bodies.
`memoria review README.md --details` adds tokens, digests, and per-input sizes and hashes.
`memoria review README.md --full` shows the detailed human export.
`memoria explain README.md --full` shows the detailed human explanation with
verified hunks.
Both output formats follow `--full`. The default is the manifest in human and
JSON output alike.
The human view never relaxes the artifact limits.

1. Save the full export outside the project:

   ```sh
   dir=$(mktemp -d)
   memoria review README.md --full --save "$dir" --format json
   ```

2. Invoke the saved-export reader:

   ```sh
   memoria packet view "$dir"/memoria-full-README.md-*.json
   memoria packet view "$dir"/memoria-full-README.md-*.json --section guidance
   memoria packet view "$dir"/memoria-full-README.md-*.json --file src/example.rs --format json
   ```

The reader requires no project discovery and makes no writes.
`-` selects stdin.
It validates the full export before selection.
It accepts a current full export only. A manifest carries no content, so the
reader reports `packet_content_unavailable` with exit 2. The message names the
two ways to read the content: ordinary file tools, or `review --full`.
The selected bodies come from that snapshot, even when the live files change.
File bodies retain their declared UTF-8 or base64 encoding.
A missing path causes `packet_view_file_missing` with exit 2.

| Selection | Contents |
| --- | --- |
| `summary` (default), `changes` | Changes, hunks, missing-evidence reasons, scope counts, and a guidance cue |
| `guidance`, `content` | Complete guidance or the current document, files, and imports |
| `history`, `inventory` | Previous review and diffs, or the current manifest |
| `--file PATH` | The current document or one scope file from the export |
| `incremental` | Experimental P1 preparation, with explicit coverage and fallback reasons |

`--file` and an explicit `--section` are mutually exclusive.
Imports remain accessible through `content` or `incremental`.
JSON views use envelope schema 3, `data.kind=packet_view`, and `data.view_version=3`.
When a section guide applies, the `guidance` view adds `authority`, the rule that project guidance applies to the whole document and wins a conflict.
The document body is under the key `document`.
They carry `canonical=false`, `snapshot_token`, and `source_packet_digest`.
They cannot substitute for the canonical acknowledgement artifact.
New view fields do not change the export schema or its decoder.
A view that exceeds 64 MiB in human or JSON rendering causes `packet_view_limit_exceeded` with exit 1.
The reader refuses that result instead of truncating it.

Legacy P1 projection requires explicit owner approval of reliance on a trusted
prior review. The review mode in the manifest governs the required scope. P1
never reduces that scope.

```sh
memoria packet view "$dir"/memoria-full-README.md-*.json --section incremental --trust-prior-review --format json
```

Without that trust flag, preparation requires full review.
The flag has no meaning for other sections and causes `packet_view_trust_invalid` with exit 2.
An unknown section causes `packet_view_section_invalid` with exit 2.
The [shipped skill](../skills/memoria/SKILL.md) defines trust, context retrieval, coverage, and full-review fallback.
`model_quality_gate_passed=false` remains explicit.
No projection records an inspection or approves an input.
Memoria states no target for token savings and no bound on missed
documentation changes.

## Historical coverage

Acknowledgement supplies a `historical_coverage` hint after a successful state save.
The hint reports `verified`, `partial`, or `unavailable`, plus counts and budget status.
Coverage includes the document, its scope files, and imported export bodies at one commit.
Only complete coverage supplies a new saved `git.base_commit`.
Dirty acknowledgements remain valid with a null reference.

History retrieval first examines the saved reference, then at most 64 commits from local HEAD ancestry.
The shared operation budget permits 4,096 blob reads, 32 MiB of historical bytes, and four seconds, plus bounded process cleanup.
Git never fetches missing objects for this operation.
Every historical body must match the acknowledged length and XXH3 fingerprint.
A later matching commit can supply a hunk without changing the earlier review attribution.
`explain` names the actual matched commit in its evidence.
Shallow or missing history cannot establish that matching bytes never existed elsewhere.

`budget_exhausted` identifies incomplete coverage inspection.
`inspection_failed` distinguishes an adapter error from an exhausted budget.

A document with more inputs than one budget can read, for example a README that owns a folder of 5,000 files, cannot get full coverage during `ack`.
When the read, byte, or time budget runs out, the default human output says so in two lines, even without `--verbose`:

```text
History check stopped at its limit: 4096 of 5001 inputs verified, so no base commit was recorded.
To finish it: memoria ack src/README.md --cover
```

If the worktree had uncommitted changes, the second line says to commit the reviewed bytes first.
More candidate commits than the search inspects do not print these lines, because a dirty acknowledgement in a long history ends that way normally.
`memoria ack <DOCUMENT> --cover` finishes the check, as the next section describes.
Unavailable explanation evidence uses `history_limit_exceeded`, `git_read_failed`, `no_base_commit`, `reviewed_bytes_mismatch`, or `blob_unavailable`.
These reasons describe local evidence, not review validity.
Committing source before acknowledgement can improve future evidence, but it is optional.
The [state guide](state.md#2-what-the-file-holds) describes the unchanged storage format.

## Review mutations

A mutation changes stored files or saved review state.

### `memoria init [--apply]`

Without `--apply`, the command is a read-only preview.
It validates setup inputs, not the meaning of prose.
The preview reads root README markers and import reference syntax, existing root configuration, referenced guidance, and existing state.
It records no acknowledgement and does not certify nested documentation.
Invoke `memoria status` and `memoria lint` for the broader project view.
It explains the documentation model, gives three example strategies, and lists the two committed files.
It also lists each document that the setup would track, with the number of files it covers, so you can see a vendored README or an oversized root scope before you write anything.
With an existing `memoria.toml`, the list follows its rules, and `*` marks a README that they leave out: every `README.md` is tracked, even outside `include`.
In JSON, `documents` holds `{path, scope_files, outside_rules}` for each one, and `null` after `--apply` or when Git cannot list the files.
It reports a missing root README without failing.
It writes nothing, not even in an empty project.

With `--apply`, the command creates the missing `memoria.toml` and `memoria.lock` files.
It requires an existing root `README.md`, and it returns `root_readme_missing` with exit 1 before any write when that file is absent.
It never creates README prose, exports, imports, or nested documents.
The generated configuration declares `version = 3` and states the rule: each document covers its folder and below; link or import a document in a subfolder to hand that subfolder to it.

Apply validates existing files first.
An invalid existing configuration, README, or state prevents initialization.
An existing valid installation produces no changes, and existing files keep their bytes and modes.
A partial write failure still reports exactly which files reached disk.

CAUTION: An existing unrelated `memoria.lock` is a conflict to resolve by hand.
Initialization never overwrites a file because its name matches.

The generated configuration holds an empty guidance list and useful comments.
One comment proposes to ignore changelogs and rendered images, because they often change while every explanation stays right.
It is never an active rule: only the author knows whether a document explains such a file.
The output also prints two lines for the project's `AGENTS.md` or `CLAUDE.md`, which tell an agent to review the documents that its own change makes pending and to leave the others.
The command does not write them.
In JSON, these are `ignore_candidates` and `agent_instructions`.
It imposes no writing standard on your project.

### `memoria render [<DOCUMENT>] [--dry-run]`

The command replaces only declared import bodies with current provider export bytes.
It preserves the other document bytes and does not change review state.
Each document replacement is atomic.
A second invocation with identical inputs makes no writes.
Invalid imports or cycles prevent the operation.

After a partial write failure, `render_incomplete` identifies the remaining documents.
The command does not treat several document replacements as one transaction.
The dry run describes the changes without applying them.

### `memoria invalidate <scope> --reason <text>`

The scope is `all`, `doc:<DOCUMENT>`, or `subtree:<directory>`.
Use it to act on a [guidance assessment](#guidance-assessment---changed) or on a decision that no file diff shows.
The command captures the currently tracked documents in that scope; `subtree:` selects documents by folder.
It records the reason without changing their text.
An empty scope causes a usage error.
The reason appears in status, the plan, and each affected review artifact.

### `memoria ack`

```sh
memoria ack <DOCUMENT> --token <token> --reviewer <name> --note <text>
memoria ack <DOCUMENT> --packet <file|-> [--token <token>] \
  --reviewer <name> [--result updated|no-update] --note <text>
memoria ack <DOCUMENT> --cover
```

`--token` takes the token that `memoria review <DOCUMENT>` printed. No file is
needed: the token binds the complete snapshot, so `ack` rebuilds the current
one and compares. If they differ, it writes nothing and exits 3. A token names
no input, so the code says what the project can still tell:

- `revision_conflict`: this token already recorded a review.
- `dependencies_pending`: a provider needs a review first.
- `snapshot_changed`: anything else that the review covers changed, such as a
  source, the guidance, or a new review request.

`--packet` is for a review that travels: another worktree, or a reader without
the project. It accepts a review manifest or a full export, usually the file
that `review --save` wrote. Both bind the same snapshot and carry the same
token. A `--token` beside it must equal the artifact token (`token_mismatch`,
exit 2). A full export also names the exact inputs that changed.

Either way, the complete token is recomputed from the repository under the
write lock. The report adds `token_source`: `artifact` or `argument`.

`ack` records `updated` or `no-update` by comparing the document with its last
review, so the record cannot contradict the file. A rendered import alone is
`no-update`, because nobody edited the document. A new or removed import is
`updated`. `--result` counts only where the bytes do not answer it: for a first
review, and for a rendered import when Git no longer has the reviewed text.
Without the option, both are recorded as `updated`.

After the record, `ack` prints how many documents still need a review and the
next command. JSON holds them in `data.pending_documents` and
`data.next_action`.

The reviewer name permits 1–128 characters.
An explicit `--reviewer` takes precedence over the optional `MEMORIA_REVIEWER` environment value.
An absent or blank environment value without `--reviewer` produces `reviewer_required` with exit 2.
An invalid explicit label never falls back to the environment.
Labels use trim and the existing validation rules.
Memoria never infers identity from the OS, Git, a model, or shared configuration.
Success output confirms the resolved label, which provides attribution but no authentication or review authority.
Managed agents must supply an explicit `--reviewer` label.

After trim, the note permits 12–1000 Unicode characters and requires at least three whitespace-separated words.
A note outside that range is refused with its actual length, so you know how much to cut.
CR/LF are allowed, but tabs and other controls are forbidden.
Normalization rejects generic notes: `done`, `reviewed`, `looks good`, `ok`, `okay`, `lgtm`, `fine`, `no changes`, `no change`, and `updated`.
The note explains why this document is correct for this snapshot.
It is not an instruction, an override, or proof that the reviewer read every input.
Reviewer and note validation precede artifact reads and state mutation.
The `--packet -` argument selects stdin.
Without that argument, acknowledgement does not read stdin.

Acknowledgement has five stages:

1. The application validates arguments and decodes a saved artifact.
2. It validates the artifact digest, and for a full export the content hashes
   and the self-contained token, before the write lock.
3. Under the lock, it rebuilds the complete input manifest and the complete
   review context, then recomputes the v3 token. A token without an artifact is
   compared here.
4. The domain compares the review revision and the covered invalidations.
5. A final rebuild and token recomputation precede the atomic state save.

Stage 3 never validates only `data.inputs`, the suggested sections, or the
changed files. A small manifest narrows the reading list. It never narrows the
validated state.

The review context binds more than the input manifest. It binds the document
kind and its sorted handoffs, the nested repositories in its covered folders,
the effective selection policy and its scope path set, the
section mapping associations, the effective guidance digest, and the
transitive provider closure. A provider edit can invalidate a consumer token
even when the imported export body stays equal. That edit does not make the
consumer stale by itself.

A saved artifact names what changed. The codes below are for `--packet`; a
token alone gives the three codes above.

Changed documentation guidance causes `guidance_changed` with exit 3.
That conflict writes no review state and does not make a current document stale.
The application compares current guidance under the write lock and again before the state save.

A changed input manifest causes `snapshot_changed` with exit 3.
A full export supplies exact per-input differences, because it carries the
reviewed bytes. A manifest names the changed digest categories under
`details.changed` instead. It promises no packet-time hunks it never carried.
A deleted document in an otherwise valid project causes the same conflict.
A later document revision causes `revision_conflict` with exit 3.
A pending provider causes `dependencies_pending` with exit 3. The message names the next command, which is the ready step at the start of the chain.
Adding or removing a handoff, or a handoff target that appears, disappears, or
stops being tracked, changes the context, so an outstanding artifact causes
`snapshot_changed`.
These conflicts leave the stored review unchanged.

The final comparison reports changed inputs before provider readiness errors.
Only covered invalidations clear for this document.
Newer invalidations remain pending and cause `still_pending: true` in a successful acknowledgement.
The state contains the latest review per document, rather than an append-only journal.
Acknowledging one document never clears another, even one that covers the same sources.

#### Finish the history check with `--cover`

`--cover` checks the stored review of a document against HEAD and records HEAD as its `git.base_commit`. It takes no artifact, reviewer, result, or note, and it refuses them with exit 2.

1. The command takes the write lock and reads the stored review.
2. It reads every reviewed input at HEAD: the document, its scope files, and its imported export bodies. It reads them in rounds, and each round has the ordinary history budget, so a document of any size can finish.
3. If every input matches its acknowledged length and XXH3 fingerprint, it saves HEAD as the base commit. The revision, reviewer, result, note, time, and coverage evidence stay as acknowledged.
4. If any input differs from HEAD or is missing there, it writes nothing and fails with `coverage_incomplete`, exit 3. The message names up to five of those inputs. Commit the reviewed bytes, then run the command again.

A review that already has a base commit is left unchanged, and the command reports `already_covered: true`.
A document without a stored review causes `document_not_reviewed`, exit 1.

The base commit is part of the prior review that the next review token binds. A token or an artifact from before `--cover` therefore fails with a conflict and needs a fresh `memoria review`. A document is current right after its acknowledgement, so that is rare.

A document with a very large scope can stop its history check at the budget. `ack --verbose` says so and names this command. It is rarely needed, because the next review searches the same history again.

Source evidence: [acknowledgement](../crates/memoria-application/src/usecases/ack.rs), [render](../crates/memoria-application/src/usecases/render.rs), and [invalidation](../crates/memoria-application/src/usecases/invalidate.rs).

## Integrations

```sh
memoria integrations skill  install|status|upgrade|uninstall
memoria integrations github install|status|upgrade|uninstall
```

The umbrella groups the two integrations. The [integrations guide](integrations.md) maps the branches and their older names.

The skill branch is the established `memoria agent ...` commands under a new name. They take the same arguments, produce the same data, return the same diagnostics, and exit with the same status. The JSON envelope of an equivalent command reports the established `agent ...` label under both spellings.

There is no `memoria integrations agent` level. Versions up to 0.9.2 also had a `hook` branch: [remove an old Stop hook](agents.md#5-a-stop-hook-from-an-older-version).

## Agent packages

```sh
memoria agent install|status|upgrade|uninstall [--target codex|claude] [--scope local|global] [--path <skills-directory>] [--replace-existing] [--dry-run]
```

The binary embeds the five files of `skills/memoria/` at build time: `SKILL.md`, `review-details.md`, `saved-exports.md`, `integrations.md`, and `section-guidance.md`. One body serves Claude Code and Codex.
The default scope is `local`, inside the selected worktree.
The local destination is `.agents/skills/memoria` for Codex or `.claude/skills/memoria` for Claude.
Without `--target`, exactly one of `.agents` and `.claude` must exist.

A global operation requires `--scope global` and an explicit `--target`.
It works outside Git and without `memoria.toml`, and it rejects `--root`.
A custom `--path` requires `--target` and names the package parent.
A local custom path must stay inside the worktree, and a global custom path must be absolute.
A path outside the worktree never implies a global installation.

The dry run makes no changes.
`status` never writes and exits 0 for any readable inspection.

The package contains those five files and `.memoria-install.json`, at record schema 2, with a hash for each file.
A package is `current` only when its version, its file names, and every file's bytes match this executable.
An upgrade replaces exactly the files that the previous record names, so a single-file 0.6 package upgrades cleanly.
An older managed package returns `skill_upgrade_required` with exit 1, so replacement is explicit.
An unmanaged package needs `--replace-existing`, which creates a verified sibling backup first.
Locally edited managed content causes `skill_conflict` with exit 3.
Changed file kinds also cause conflicts without content access through symlinks or special files.

Uninstall of an absent package exits 0 with `no_change`.
It creates no directory and no lock.
The zero-byte parent lock stays in place, reported as `synchronization_lock`.
The [agent integrations guide](agents.md) explains the scopes and the backups.

<details>
<summary>Installation transactions and recovery</summary>

Installation uses the parent lock `memoria.install.lock`.
It prepares the package in `memoria.staging` and records the transaction in `memoria.install-txn.json`.
It moves an existing package to `memoria.backup` or a numbered sibling backup.
Then it renames the prepared package into place and synchronizes the parent directory.
Uninstall uses `memoria.removing` before package removal and backup restoration.

The installation and transaction records identify backups by sibling name.
A record cannot direct restoration outside its package parent.
Recovery examines the schema, phase, paths, backup identity, and managed content before a change.
Unknown content in temporary directories remains in place and causes a conflict.
A temporary directory without a valid transaction also remains in place.

If a package rename succeeds but the next directory synchronization fails, the transaction supports recovery on the next mutation.
The error identifies the transaction record and preserved backup.
A rename that did not occur permits immediate restoration.
An ordinary installation error attempts restoration of the previous package.
A failed restoration reports both errors and the backup location.

The dry run reports `recovery_needed` for an interrupted transaction.
The next installation or removal recovers the transaction under the lock before it determines the requested change.
Recovery of an interrupted removal satisfies an uninstall request.

Source evidence: [skill adapter](../crates/memoria-infrastructure/src/skill.rs#L618).

</details>

## GitHub workflow

```sh
memoria integrations github install   [--path <file>] [--version <version>] [--action-ref <ref>] [--runner <label>] [--apply | --dry-run]
memoria integrations github status    [--path <file>]
memoria integrations github upgrade   [--path <file>] [--version <version>] [--action-ref <ref>] [--runner <label>] [--apply | --dry-run]
memoria integrations github uninstall [--path <file>] [--apply | --dry-run]
```

This branch creates and maintains one consumer workflow file. The workflow calls the first-party setup Action, which installs a verified prebuilt executable on the runner. The [GitHub Actions guide](github-actions.md) describes both parts.

The default destination is `.github/workflows/memoria.yml`. A custom `--path` must name one direct `.yml` or `.yaml` child of `.github/workflows`. Memoria rejects an absolute path, a traversal, a control character, a symlink ancestor, a symlink destination, and a special file.

Install, upgrade, and uninstall preview the change and write nothing without `--apply`. The option `--dry-run` selects the same preview. `--apply` and `--dry-run` together are an argument error. A preview creates no directory, no lock, no temporary file, and no record. An apply recomputes its plan from the current bytes, so an earlier preview never permits an overwrite of a later edit.

`status` is always read-only and rejects `--apply`, `--dry-run`, `--version`, `--action-ref`, and `--runner`.

Install and upgrade need an initialized project, because the generated job runs `memoria check`. The requirements are a regular root `README.md`, a `memoria.toml` that parses, and a readable `memoria.lock`. A preview works without them and reports each one as `github_prerequisite_missing`. An apply refuses with `github_prerequisites_missing` and exit 1, before the store takes a lock, recovers a transaction, or writes anything. A pending review is permitted: review follows the workflow change. Memoria never initializes a project and never acknowledges a review. Status and uninstall do not read the configuration at all, so they work in an uninitialized or broken project.

Memoria records what it wrote in `.github/memoria-workflows/<filename>.json`. Both files belong in the consumer's Git history. Memoria owns a workflow only when a valid record names it. It never adopts a file without that record, even when the bytes match the current template.

| State | Install apply | Upgrade apply | Uninstall apply |
| --- | --- | --- | --- |
| `absent` | Creates both files | `github_not_installed`, exit 1 | No change, exit 0 |
| `current` | No change, exit 0 | No change, exit 0 | Removes both owned files |
| `outdated` | `github_upgrade_required`, exit 1 | Rewrites both files | Removes both owned files |
| `modified` | Preserves and fails | Preserves and fails | Preserves and fails |
| `unmanaged` | Preserves and fails | Preserves and fails | Preserves and fails |
| `conflict` | Preserves and fails | Preserves and fails | Preserves and fails |

`--version` accepts an exact stable version with an optional leading `v`. It refuses one that is older than the running Memoria, because the workflow uses the commands of this release. A recorded older pin stays readable, so `upgrade` can replace it. `--action-ref` accepts a full 40-character commit SHA or an exact `vX.Y.Z` tag. `--runner` accepts `ubuntu-24.04`, `ubuntu-latest`, and `ubuntu-24.04-arm`. An upgrade keeps the recorded runner and a recorded commit pin unless you change them explicitly, and it refuses a downgrade.

The diagnostic codes are `github_not_installed`, `github_upgrade_required`, `github_prerequisites_missing`, `github_unmanaged`, `github_modified`, `github_ownership_conflict`, `github_destination_appeared`, `github_recovery_needed`, `github_recovery_pending`, `github_recovery_unavailable`, `github_busy`, `github_downgrade_refused`, `github_path_unsafe`, and `github_template_unsupported`. The preview also emits the warning `github_prerequisite_missing` and the hints `github_sibling_workflows` and `github_publication_unverified`.

The workflow file and its ownership record are ordinary documentation inputs. A new workflow makes the documents whose scope contains it pending, so review follows the change. Memoria acknowledges nothing automatically.

<details>
<summary>Durable writes and recovery</summary>

A mutation takes a private advisory lock under the worktree's Git metadata, keyed by the destination file name. It then records the expected and the intended bytes of both files in a durable intent record.

The mutation moves each file it replaces into private recovery storage before the replacement appears. The move is an atomic rename on the same filesystem. Memoria refuses the mutation when the recovery directory is on another filesystem. After the move, Memoria compares the displaced bytes with the expected bytes. If they differ, Memoria puts the file back and reports `github_modified`.

The restoration is itself no-clobber. A test for absence followed by a rename would leave a window in which another writer creates the destination and the rename destroys it. Memoria therefore restores with a hard link, which fails when the destination exists. If a file appeared there, both byte sequences survive: the appearing file stays at its path, the displaced bytes stay in recovery storage, and `github_recovery_pending` names both paths.

Creation uses no-clobber semantics. A file that appears between the plan and the write causes `github_destination_appeared` instead of an overwrite.

An interrupted mutation leaves its intent record. Every apply settles that record first, including an apply whose files already match the target. The apply recognizes two states: the expected bytes, which mean that nothing started, and the intended bytes, which mean that the change finished. Any third state preserves both files and reports `github_recovery_needed`. An intent record that does not decode, or that names another workflow or an unknown operation, is evidence rather than a transaction: Memoria preserves it byte for byte and refuses the change. A preview and a status never settle a record.

The advisory lock serializes Memoria writers only. It does not stop an arbitrary editor. Displacement exists for that case: an editor that holds the old file keeps writing into the copy that Memoria preserved.

Source evidence: [workflow adapter](../crates/memoria-infrastructure/src/github_workflow.rs#L1).

</details>

## JSON and diagnostics

Every JSON response uses this envelope:

```json
{"schema_version": 3, "command": "status", "ok": true, "data": {}, "diagnostics": []}
```

Release 0.9 keeps the existing envelope schema version 3.

Diagnostics contain a code, severity, message, and structured details.
Optional `path`, `line`, and `column` fields identify a location.
Severity is `error`, `warning`, or `hint`.
The application sorts diagnostics by path, location, and code.
Human diagnostics go to stderr.

By default, human output and JSON carry every error and every warning.
They carry a hint only in these cases:

- The command is `memoria lint`, which exists to report hints.
- The command has `--verbose`.

A hint about the document that `review` or `explain` names follows the same rule, because link advice does not change what that review must read.

Mutation progress notes (`memoria: ack: …`, `memoria: invalidate: …`, and the others) go to stderr only with `--verbose`, in both formats.
When JSON leaves hints out, the envelope counts them in `hints_omitted`, so a large project returns its state instead of repeating the same link advice in every response.
A saved artifact never has that field.
The `historical_coverage` hint of `memoria ack` and the `github_` hints of the workflow commands always stay in JSON, because they report what that command did.

Argument errors honor an explicit JSON format request.
They return `ok: false`, `data: null`, and a `usage_error` diagnostic with exit 2.
Help and version requests still produce plain text.
If response delivery fails, the process exits 4 with `io_error` on stderr.
A completed mutation remains in place after an output error.

Source evidence: [output delivery](../src/main.rs#L313) and [diagnostic types](../crates/memoria-application/src/error.rs#L107).

## Exit statuses

| Exit | Meaning |
| --- | --- |
| 0 | The command succeeded. New invalidations can still remain after acknowledgement. |
| 1 | Project validation failed, required review work remains, or `state merge-driver` refused a merge. |
| 2 | Arguments, review text, token, artifact validation, or a `--save` destination failed. |
| 3 | A lock, snapshot, revision, or installation conflict prevents the operation. |
| 4 | An I/O error, unsupported Git state, or corrupt state prevents success. |

A project without `memoria.toml` does not use Memoria.
`check`, `review`, `status`, and every other command that needs the file say so, name `memoria init`, and fail with `configuration_missing`, exit 1.
Nothing is broken, and there is nothing to review.

#### The write lock and `state_busy`

`ack`, `invalidate`, `render`, and `init --apply` take one write lock for each worktree.
They need no write access to `.git`, so they also work in a sandbox that protects it.
If another of these commands holds it, the command waits up to 10 seconds, then reports `state_busy` with exit 3.
The request stays valid: run the same command again, with the same artifact.
`MEMORIA_LOCK_WAIT_MS` sets the wait in whole milliseconds, from `0` to `600000`.
`0` reports `state_busy` at once.
Another value is `lock_wait_invalid` with exit 2, and only these four commands read the setting.

<details>
<summary>Diagnostic identifiers</summary>

These identifiers appear in the command contract:

```text
usage_error configuration_missing configuration_invalid sidecar_invalid sidecar_orphan
guidance_file_missing guidance_file_invalid guidance_changed path_invalid path_unsupported
root_readme_missing coverage_unowned markdown_invalid marker_malformed marker_nested
marker_mismatch marker_unclosed export_invalid export_duplicate import_invalid
import_missing_document import_missing_export import_self import_duplicate import_cycle
imports_outdated navigation_disconnected missing_import_hint review_pending
review_not_pending dependencies_pending document_not_found document_invalid
document_encoding_invalid section_mapping_invalid section_guidance_invalid
section_guidance_unregistered section_guidance_unused section_pattern_empty
named_file_uncovered
handoff_not_applied handoff_absent inputs_untracked
save_requires_document save_destination_invalid save_destination_in_project
save_name_exhausted save_failed packet_too_large max_bytes_invalid
summary_invalid token_invalid token_mismatch reviewer_invalid result_invalid note_invalid
packet_unreadable packet_source_invalid packet_limit_exceeded packet_schema_invalid
packet_integrity_failed packet_token_mismatch packet_content_mismatch
packet_document_mismatch snapshot_changed revision_conflict invalidation_not_active
invalidation_reason_mismatch scope_invalid scope_empty reason_invalid state_busy
state_conflict state_corrupt state_unreadable state_missing state_legacy state_ambiguous
state_limit_exceeded state_unsupported_schema state_unsupported_codec
state_inspection_limit_exceeded state_merge_refused
git_unavailable git_unsupported root_mismatch root_invalid
io_error lock_wait_invalid render_incomplete target_required target_ambiguous home_unset worktree_required
path_not_absolute path_outside_worktree claude_config_dir_relative skill_conflict
skill_not_installed skill_upgrade_required skill_replace_required
```

</details>

## Fingerprints and limits of the result

Hashes use XXH3-64 with the default secret, seed zero, and 16 lowercase hexadecimal digits.
The `memoria.lock` frame checksum uses XXH3-128.
Canonical byte encodings use fixed schemas and big-endian lengths.

The canonical domains are `memoria.policy.v2`, `memoria.inputs.v2`, `memoria.guidance.v1`, `memoria-review-baseline-v2`, `memoria-review-context-v2`, `memoria-review-token-v3`, and the integrity domains `memoria.packet.v3` and `memoria.review-manifest.v1`.
The selection tag is `git-worktree-v2`, and the repository ignore inventory is `repository-ignore-v1`.
The policy encoding also holds the identifier `nearest-readme-v1`. It is a frozen hash-domain identifier: its name is historical, and renaming it would change every policy hash.
The selection version is 2, with the section workflow policy `section-review-v2`.

The v3 token combines three digests with four more encoded values:

| Symbol | Contents |
| --- | --- |
| `I` | The digest of the complete input manifest. |
| `B` | The digest of the complete prior review record, or of its absence. |
| `C` | The digest of the review context: document kind, handoffs, selection, mapping, guidance, and the provider closure. |
| `T` | The encoded bytes: the domain string, the document path, the review revision, `I`, `B`, `C`, and the covered invalidations. |

The token is `mrv3.` and the 16 hexadecimal digits of the hash of `T`.

`C` binds the document identity and kind, its sorted handoffs
`(subtree, target)`, the nested-repository boundaries in its covered folders,
the effective policy hash, the scope path set, the selection version, the
mapping validity and its
sorted associations, the effective guidance digest, the target import
identities with their current export hashes, the direct consumer edges, and
the transitive provider closure. Each provider descriptor carries its input
digest, guidance digest, review revision, active invalidations, and resolved
import edges.

The provider closure is deliberately conservative. Unrelated source edits
outside the scope do not change the token. Incoming handoffs and overlaps are
not bound, because they do not change this document's inputs. Git HEAD, worktree dirty
status, and the availability of historical blobs do not define review
validity. Moving HEAD alone cannot invalidate an otherwise identical snapshot.

Timestamps, worktree locations, host ignore settings, and unrelated reviews do
not affect the token. The token and the artifact digests detect accidental
change. They are not signatures. They do not authenticate a reviewer, and they
do not prove which bytes a reviewer read.

Host ignore settings decide which files Git reports as eligible.
They never enter the policy hash.
Two hosts with equal selected inputs and equal repository rules produce equal freshness.
The policy inventory uses fixed case-sensitive matching, so it does not normalize case-only paths, Unicode filenames, or line endings.

This release requires Git worktrees and Linux or macOS local filesystems.
It rejects bare repositories, sparse checkouts, and unmerged index entries.
It does not support language filters or hostile concurrent writers.
Raw fingerprints include whitespace, comments, and exact newlines.
Corrupt review state requires recovery from a known valid copy, as the [state guide](state.md#6-errors-and-recovery) describes.

<details>
<summary>Export syntax limits</summary>

Export bodies accept only absolute `https://`, `http://`, or `mailto:` link destinations.
They reject raw HTML, footnotes, relative links, and reference-style syntax outside literal code.
Malformed inline links and nested brackets in link text also cause errors.
These restrictions prevent imported text from acquiring a different meaning in the consumer.

For literal brackets, use `\[text\]`.
For an export link, use a full inline link with an absolute destination.

Source evidence: [Markdown codec](../crates/memoria-infrastructure/src/markdown.rs#L332).

</details>

The [specification](specification.md) records the approved contract, updated for 0.9.0.
This reference describes the implementation in this checkout.

## Continue

Invoke `memoria review` to find the next documentation action.
