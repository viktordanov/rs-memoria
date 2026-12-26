# Command entry point

The `memoria` executable connects command-line arguments to application calls and results for the user.

This directory owns argument parsing, adapter assembly, and output delivery.
An adapter supplies an external operation, such as file access, through an application contract.
The composition root constructs these adapters and connects them to application functions.
The application and domain determine review state.

Read [main.rs](main.rs) to start with the command dispatch.

## On this page

- [Role in the project](#role-in-the-project)
- [Command surface](#command-surface)
- [Arguments become an outcome](#arguments-become-an-outcome)
- [Output and exit statuses](#output-can-fail-after-a-mutation)
- [File map and next step](#file-map)

## Role in the project

<!-- memoria:export id="summary" -->
The executable parses arguments, constructs adapters, and calls the application.
It writes human text or JSON and returns a process exit status.
<!-- /memoria:export -->

## Command surface

The root README imports this block.
This arrangement keeps the public command list with the command entry point.

<!-- memoria:export id="cli-help" -->
```text
Memoria 0.9.2 — CI for your docs

Keep a project's documented mental model connected to its code.

Usage: memoria [OPTIONS] <COMMAND>

Commands:
  onboard       Start here: what Memoria is, where this project stands, and the next step
  completions   Print a shell completion script without project discovery or installation
  explain       Explain why one document is current, pending, or waiting, with verified local Git evidence
  packet        Read exact sections from a saved full export without project discovery
  init          Validate root setup inputs, or create missing configuration and state with --apply
  status        Show coverage, input size, and review state
  guidance      Show the guidance for one document, or list documents whose guidance changed since review
  state         Inspect, compare, or merge committed state
  lint          Check structure, configuration, markers, and link hints
  review        Show the ordered review plan, or the review requirements for one document
  render        Refresh declared import blocks only
  ack           Record a review result against the exact reviewed snapshot
  invalidate    Mark one document, a subtree, or the whole project for semantic review
  check         Run read-only validation for CI
  graph         Show document scopes, handoffs, imports, navigation, and status
  agent         Install or remove the managed Memoria skill and hooks for an agent
  integrations  Manage the agent skill, the agent hook, and the GitHub workflow
  help          Print this message or the help of the given subcommand(s)

Options:
      --root <DIRECTORY>  Project root. Must be the Git worktree root. Defaults to discovery from the current directory
      --format <FORMAT>   Output format [default: human] [possible values: human, json]
      --verbose           Also report advisory hints, and print progress notes
      --color <COLOR>     Color human output on a terminal (auto), always, or never. NO_COLOR turns auto off. JSON is never colored [default: auto] [possible values: auto, always, never]
  -h, --help              Print help
  -V, --version           Print version

Start here: memoria onboard
Guides:     https://github.com/viktordanov/rs-memoria/tree/v0.9.2/docs
```
<!-- /memoria:export -->

## Arguments become an outcome

`Cli` parses the command, document path, and flags.
A document path is a `README.md` or another Markdown file; the application decides whether it is tracked.
`discover_root` identifies the Git worktree root.
`run` creates `Services` from the concrete adapters and dispatches the command.
Completions, saved export views, and explicit state comparisons dispatch before project discovery.
The CLI resolves the optional reviewer environment default only for acknowledgement.
`ack --cover` dispatches to the coverage completion instead, so it takes no artifact, reviewer, result, or note. Without `--cover`, the parser requires `--note` and either `--token` or `--packet`.
An explicit reviewer label takes precedence, and success output confirms that label.
The write lock is on the project root directory, and on a worktree-private file whose path comes from the Git port. The committed state file is therefore never the process lock.
Only the write commands (`ack`, `invalidate`, `render`, and `init`) read `MEMORIA_LOCK_WAIT_MS`, the time that the lock adapter waits for another writer.
A malformed value is a usage error for those commands and never breaks a read-only command or the hook runner.
The application function returns structured data and diagnostics.
The presentation code describes those values without recalculating review decisions.

`parse` builds the grammar with the branded top-level help: a title, a footer that names `memoria onboard`, and the help colors from `presentation/style.rs`.
Every human result and every human diagnostic passes through a `Painter` before delivery.
Stdout and stderr each decide on their own, so a redirected stdout stays plain while diagnostics on a terminal keep color.
When color is off, a painter returns the text unchanged, and JSON never reaches a painter.

Source evidence: [cli.rs](presentation/cli.rs), [style.rs](presentation/style.rs), and [main.rs](main.rs).

<!-- memoria:section id="review-artifacts" files="main.rs presentation/review.rs" -->
## Review artifacts

A review manifest states what one document's review must read.
A full export adds the exact input bytes.
An acknowledgement is the saved result of that review.

`--full` selects the representation, and `--format` selects the rendering.
The executable encodes the artifact before it selects the output format, so the artifact limits apply equally to human text and JSON.
Only the JSON artifact supports acknowledgement.
Human text supports reading.
`presentation/text.rs` renders `memoria guidance` as two labelled layers, project guidance and section guides, when a section guide applies.

`--save DIR` writes the encoded JSON artifact into a directory outside the Git worktree, after the limits pass.
The saved bytes are the bytes that `--format json` prints for the same snapshot.
With `--save`, the JSON output is a receipt that names the saved file, and the human output adds the saved path and the `ack` command.

The default human view in `presentation/review.rs` is change-first.
It shows the header, the scope and its handoffs, the baseline, what changed with each relationship and its verified hunk, semantic requests, co-covering documents, export consumers, how to read, and three next steps.
The hunks come from the same snapshot as the artifact, and only the human view shows them, bounded to 40 lines for one change and 160 in total.
When section guides apply, a suggested section ends with `· guide: <path>`, and the guidance line counts the section guides. A document without guides keeps the 0.8 lines.
A suggested section with a pattern prints its authored tokens and `(N matches; read ...)`, which names only the reads. A section with literal paths only keeps the earlier line.
A full baseline labels its reads `Read first:`, names the section that describes an added or a removed source, and adds one line that counts the unchanged sources and imports the review must also cover, or says that nothing else is in the scope. The count comes from the manifest, so the view never lists the unchanged sources itself.
`presentation/text.rs` prints the scope and the `section` lines of `status --explain`: every source in a document's scope with each section's tokens and matches, or the sections that map a source.
`--details` adds tokens, digests, per-input sizes and hashes, counts, and at most 10 section guide paths, and shows all computed hunks. The evidence budget can omit hunks without a reason, even with `--details`.

Source evidence: [main.rs](main.rs) and [presentation/review.rs](presentation/review.rs).
<!-- /memoria:section -->

## Output can fail after a mutation

The JSON envelope contains `schema_version`, `command`, `ok`, `data`, and `diagnostics`, at schema version 3.
The native hook runner is the one exception: it writes one native JSON object and always exits 0.
The runner starts one three-second deadline at entry and bounds its input, its discovery, and its child.
One supervisor owns every process it starts, so an expired deadline terminates them before the runner returns.
Its grammar has no format option, so an explicit `--format` value is a usage error.
Human diagnostics go to stderr.
`published_diagnostics` decides which ones print: every error and warning, and a hint only for `lint` or with `--verbose`.
Mutation progress notes print only with `--verbose`.
JSON output uses the same filter and counts what it left out in `hints_omitted`.
The human renderer uses terminal width with an 80-column fallback and preserves structured evidence.
It groups navigation warnings and import hints without changing individual JSON diagnostics.
The final response goes to stdout.
Help and version output use plain text.

If stdout fails after a mutation, the process exits 4.
The completed mutation remains in place.
`memoria status` shows the resulting review state.
An output error does not mean that the mutation failed.

Source evidence: [json.rs](presentation/json.rs) and [main.rs](main.rs).

## Exit statuses

An exit status is the number that the process returns to its caller.

| Exit | Meaning |
| --- | --- |
| 0 | The command succeeded. |
| 1 | Project validation failed or required reviews remain. |
| 2 | The command arguments or the review artifact are invalid. |
| 3 | A lock, snapshot, revision, or installation conflict prevents the operation. |
| 4 | An I/O error, unsupported Git state, or corrupt review state prevents success. |

Application exit classes come from [error.rs](../crates/memoria-application/src/error.rs).
The executable also owns usage errors and errors during output delivery.

## File map

| File | Ownership |
| --- | --- |
| [main.rs](main.rs) | Adapter assembly, command dispatch, and output delivery |
| [presentation/cli.rs](presentation/cli.rs) | Command grammar |
| [presentation/text.rs](presentation/text.rs) | Detailed full-export human output and other command views |
| [presentation/review.rs](presentation/review.rs) | Change-first human review view and explanation |
| [presentation/human.rs](presentation/human.rs) | Human diagnostics and structured evidence |
| [presentation/json.rs](presentation/json.rs) | JSON envelope |
| [presentation/style.rs](presentation/style.rs) | Terminal color: one painter per stream, and the help styles |
| [presentation/onboard.rs](presentation/onboard.rs) | The `memoria onboard` hub and its topics |

An agent skill is a set of instruction files for an agent.
`main.rs` embeds the five files of `skills/memoria/` at build time as `SKILL_PACKAGE`.
The installer receives that embedded package through `FsSkillStore`, which records a hash for each file.
A later edit to a source skill file requires a new binary build to change the installed text.

`memoria packet view` also dispatches before project discovery.
It validates the saved packet before it returns exact snapshot selections.
The default human review and explanation use `presentation/review.rs`.
`review --full` and `explain --full` retain detailed output.
Canonical JSON remains complete.

`Cli::normalized` rewrites the `integrations skill` and `integrations hook` spellings onto the established `agent` requests.
It runs once, directly after argument parsing and before every dispatch decision.
Each spelling therefore reaches the same code, the same JSON command label, and the same exit status.
`integrations github` keeps its own grammar and reaches the workflow use case.

An argument error happens before that rewrite, because the parser rejects the arguments first.
`command_word` therefore recognizes the two aliases itself and reports the established `agent` label for them.
The workflow branch keeps its own label, and an unknown `integrations` subcommand keeps the umbrella label.

These other command paths resolve before project discovery:

1. `memoria agent hook run` speaks native hook JSON on stdin and stdout.
2. `memoria state inspect --file` decodes one explicit file outside Git.
3. A global `memoria agent` operation builds narrow agent services.
4. `memoria completions` generates a shell script.
5. `memoria state diff` compares two explicit lock snapshots.
6. `memoria onboard` with a topic prints a static guide, and the hub prints its static view outside Git.
7. `memoria state merge-driver` merges three lock versions while Git runs a merge. Its human output goes to stderr, because Git owns stdout then.

An ordinary command runs no agent client program.
Only a hook installation measures the version of the client that the target selects.

## Continue

Read [main.rs](main.rs#L1) to trace the adapter assembly.
