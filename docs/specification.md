# Memoria

## Specification status

**Status:** Approved contract, updated for release 0.9.0: directory scope, explicit handoffs, actionable output, bounded writer waiting, and section guides. The implementation follows it.

**Purpose:** Memoria tracks documentation freshness across machines.

File names, command names, and configuration keys in this document are the released names.
The [command reference](cli.md) gives the exact arguments and diagnostics.

In this document, **must** means required. **Should** means preferred. **May** means optional.

### Portability contract

Two mechanisms decide different questions, and this separation is the core of the release:

| Mechanism | Authority | Host settings |
| --- | --- | --- |
| Actual file eligibility | The Git CLI adapter | Apply normally. |
| Repository policy inventory | Repository `.gitignore` bytes only | Do not read or apply. |

Equal selected inputs and equal repository policy produce equal freshness across hosts.
The guarantee needs equal selected paths, equal bytes, equal tracked documents and handoffs, and equal repository rules.
It does not normalize case-only paths, Unicode filenames, or line endings.

This table gives the required result for each change:

| Change | Required result |
| --- | --- |
| A host rule changes without changing selected files or bytes | No policy change and no new pending review. |
| A host rule removes an untracked selected file | Every manifest whose scope held that file loses it, and those documents require review. |
| A host rule exposes an untracked file | Every document whose scope contains the file gains it and requires review. |
| A host rule matches a tracked file | The file stays selected, and its byte changes still require review. |
| A repository `.gitignore` rule or a Memoria selection rule changes the selected files | Every document that gains or loses a source requires review. |
| Such a rule changes and selects the same files | The policy fingerprint and the review token change. No document requires a new review. |
| Selected content changes with an identical size or timestamp | Its raw byte hash changes, and every document whose scope contains it requires review. |

The repository policy inventory uses `gix-ignore` inside the infrastructure boundary.
It starts with an empty search, adds only the supplied repository rule buffers, and uses fixed case-sensitive matching.
It never loads host-local exclusions.
Fixed case behavior makes the inventory portable; actual eligibility still follows the host Git behavior.

## On this page

- [Purpose](#1-purpose)
- [Repository rules](#2-repository-rules)
- [Documentation links](#3-documentation-links)
- [Change detection and review](#4-change-detection-and-review)
- [CLI, agents, and delivery scope](#5-cli-and-agent-support)
- [Compatibility with 0.6](#7-compatibility-with-06) and [with 0.8](#8-compatibility-with-08)

## 1. Purpose

### 1.1 The problem

Code changes. Documentation can stop matching the code.

A root README cannot explain every detail of a large project. Local READMEs can explain each part.
But readers also need to understand how those parts fit together.

Memoria must help maintain both views: local detail and the larger project model.

### 1.2 The product

Memoria is a separate, repository-independent command-line tool. It should ship as a small binary.

It must detect changed documentation inputs, identify affected documents, and prepare focused reviews.
It must also track the summaries that documents use from other documents.

```text
Code changes
→ Memoria identifies affected documentation
→ A human or agent reviews it
→ Memoria refreshes imported summaries
→ Memoria records the review
→ A final check confirms that no required work remains
```

Maintenance normally happens after implementation and tests settle.

### 1.3 The boundary

**Memoria detects changed inputs. It does not prove that documentation is correct.**

The tool handles file selection, hashes, dependencies, generated text, and review state.
A human or an LLM decides whether the explanation still matches the implementation.

An LLM review may finish without human approval. Repository policy may add approval, but Memoria must not require it.

### 1.4 The main value

The tool must reduce repeated work for people and agents.

It should make these questions easy to answer:

- Which documentation needs attention, and why?
- What does each README cover?
- How do the documented parts connect?

The graph shows the **documented project model**. It does not claim to discover every dependency in the code.

## 2. Repository rules

### 2.1 Project files

**Layout:**

```text
project/
├── memoria.toml              # Root configuration
├── memoria.lock              # Latest review records, generated
├── .gitattributes            # Contains: /memoria.lock -text diff=memoria merge=memoria
├── README.md                 # Project overview
└── src/
    └── retrieval/
        ├── README.md         # Local explanation
        ├── README.memoria.toml # Optional local settings
        └── engine.py
```

Configuration and review state must be ordinary files that Git can track.
The state file must not require a database or hosted service.

Keep large configuration blocks out of README front matter.
Use an optional sidecar file for local settings. Use short HTML comments for documentation relationships.

### 2.2 Find the project

**Default:** Find the Git root from the current directory. Read the root configuration there.

Commands should work from any directory inside that project.
An explicit root option must be available when discovery is not suitable.

Support for repositories without Git is an open scope decision.

### 2.3 Select the inputs

Memoria must respect repository Git ignore rules, including rules in subdirectories.
Memoria-specific ignores must also support glob patterns.

**Selection rule:** Start with tracked files and untracked files that Git does not ignore.
Then apply Memoria rules.

Under this rule, a tracked file stays eligible even when it matches a Git ignore pattern.
Use a Memoria ignore rule to exclude it.

An untracked input makes a local result differ from a clean checkout.
`check`, the human review, and `ack` must name such inputs and the ways to resolve them.
The review artifact must not contain this warning, because it describes the checkout and not the reviewed content.

This matters for committed generated code. Initialization must prompt the user or agent to review generated output, snapshots, and fixtures.

Tests may be excluded. They must not be excluded by default without a project decision.
Some tests or fixtures may be important inputs to a README.

### 2.4 Inherit local rules

Root rules apply across the project. Local rules apply within their scope and pass down to child scopes.

**Precedence:** A more specific local rule overrides an inherited Memoria rule.
A local `include` can restore a file excluded by Memoria.
It does not restore a file excluded by the Git selection step.

Local patterns are relative to the directory that contains the local configuration.
Root patterns are relative to the project root.

The tool must be able to explain why a file was included or excluded.

### 2.5 Scope and handoffs

**Every tracked document covers the selected sources in its own folder and below. A document stops covering a subfolder only when it links to or imports a tracked document inside that subfolder.**

A tracked document is a `README.md`, or another selected Markdown file that carries a recognized Memoria marker outside code: an export, an import, or a section. Links never track a file. Tracked documents are never sources, so no document is an input of another document except through an import.

For a document `D` in folder `dir(D)`:

| Term | Meaning |
| --- | --- |
| Base(D) | Every selected source in `dir(D)` or below it |
| Handoffs(D) | The tracked documents `C` that `D` links to or imports from, where `dir(C)` lies strictly below `dir(D)` |
| Scope(D) | Base(D) minus the subtree of every handoff target |

A handoff exists when all four conditions hold:

1. `D` is a tracked document with valid UTF-8 text.
2. `D` has a normal Markdown link outside code to the target, or an import block whose provider is the target. A folder link resolves to that folder's `README.md`.
3. The target is a tracked document.
4. The target's folder lies strictly below `dir(D)`.

| Reference in `D` | Handoff? |
| --- | --- |
| Link or import to a tracked document in a strict subfolder | Yes: that subfolder leaves Scope(D) |
| Link to a tracked document in the same folder | No: both documents cover the folder |
| Upward or sideways link or import | No |
| Link to unmarked Markdown in a subfolder | No, with hint `handoff_not_applied` (`untracked_markdown`) |
| Link to a missing path, a folder without `README.md`, or an unselected file | No, with hint `handoff_not_applied` |
| Link to a non-Markdown file, an external URL, `mailto:`, or a fragment | No |
| Link in code, inline code, raw HTML, or an image | No: not a Markdown link |

```text
README.md                       links src/retrieval/README.md
app.py                          covered by README.md
src/
├── common.py                   covered by README.md
└── retrieval/
    ├── README.md               imports naive/README.md#summary
    ├── engine.py               covered by src/retrieval/README.md
    └── naive/
        ├── README.md
        └── search.py           covered by src/retrieval/naive/README.md
```

**Nested and overlapping targets.** Linking `a/README.md` and `a/b/guide.md` removes `a/`. A deeper target alone removes only its own subtree. Scopes may overlap: same-folder documents always overlap, and a document that does not hand off a nested document's folder overlaps with it. `status` counts overlapping sources, and lint reports `handoff_absent` for the nearest unhanded document.

**Coverage has no gaps.** When the root README exists, every selected source lies in the scope of at least one document: a handed-off subtree is always covered by its target or a deeper target. Without a root README, an uncovered source is the error `coverage_unowned`.

**No cycles.** Handoff edges point strictly downward in the folder tree, so they cannot form a cycle. A link-only handoff creates no scheduling edge. An import keeps its waiting edge and its content freshness. Scope computation is one pass per document over its own references.

**Freshness.** A handoff binds coverage and the handoff itself into the parent's review context:

| Event | Result |
| --- | --- |
| A source in a handed-off subtree changes | The target, or the deeper document that covers the file, is pending. The parent is not. |
| The parent adds or removes the link or import | The parent is pending, with fallback `handoff_changed` |
| A target stops being tracked, is deleted, or moves, without an edit to the parent | The parent's file set changes, so it is pending, with fallback `handoff_changed` |
| A source enters the scope of a document whose last review recorded no coverage evidence, and no exact proof exists | The document is pending, with fallback `coverage_unrecorded` and its reason |
| A Markdown file gains its first marker or loses its last | Every document whose scope held or will hold it, with fallback `document_classification_changed` |

An import of `C#summary` gives the parent no coverage of `C`'s sources. Only `C`'s own review and acknowledgement cover them.

**Handoff evidence.** Each acknowledgement records the folders that the document's scope handed off, from the snapshot that `ack` revalidated last. When a source enters the scope later, this evidence decides the fallback exactly. A source inside a recorded folder means that a handoff ended: `handoff_changed`, with the shallowest such folder as the identity. Any other added source is an ordinary addition: `path_set_changed`. A record without evidence (lock format 2) uses a bounded token reconstruction. If that reconstruction cannot prove the former coverage, the fallback is `coverage_unrecorded` with a named reason, never a guess. The [CLI reference](cli.md#coverage-unrecorded) gives the conditions and bounds.

**Default:** Recognize `README.md` and opted-in Markdown. Report uncovered selected files as coverage errors. Do not follow paths outside the project or enter nested repositories automatically. A document that moves has a new identity; its old record stays in the state file.

### 2.6 Root configuration

**Example:**

```toml
version = 3
ignore = ["**/generated/**", "**/*.snap"]

[documentation]
guidance = [
    "Use Simplified English.",
    "Keep sections short.",
    "Explain each part before its details.",
]
guidance_files = [
    ".agents/simplified-english.md",
    ".agents/adhd-writing.md",
]

[fingerprints]
default = "raw"
languages = {}
```

An empty `languages` map means that no language-specific filter is enabled.
Instruction paths above are examples. Each project supplies its own files.

**Section guides:**

```toml
[documentation]
section_guidance_files = [
    "docs/templates/agent-commands.md",
    "docs/templates/agent-rules.md",
]
```

`section_guidance_files` registers reusable section guides (§4.6.1, §5.6).
Only the root `memoria.toml` may set it. In a sidecar, it is `configuration_invalid`.
Each entry resolves relative to the project root and follows every `guidance_files` rule.
A registered guide must also carry no Memoria marker outside code, appear in no `guidance_files` list, appear once, and hold at most 65,536 bytes.
Each violation is `guidance_file_invalid` or `guidance_file_missing`.
A registration reserves the file as `reserved:guidance-file` before selection, whether or not a section names it.
A registered guide is never a source and never a tracked document.
A registration alone applies the guide to no document.

**Local exception:**

```toml
# compiler/README.memoria.toml
include = ["fixtures/**"]
```

This restores compiler fixtures only when an inherited Memoria rule excluded them.

## 3. Documentation links

### 3.1 Keep the Markdown useful on its own

READMEs must remain useful in GitHub and ordinary Markdown viewers.
Readers must not need Memoria to read the explanations or copied summaries.

Authors explain each part locally. Parents explain how the parts fit together.
A parent should consume a short child summary, not repeat the child's full explanation.

### 3.2 Export a stable section

An **export** is a marked section that another document can use.
Its identifier must stay separate from its visible heading.

**Syntax in `retrieval/README.md`:**

```markdown
<!-- memoria:export id="summary" -->
## Retrieval

Retrieval selects documents that are relevant to a query.
<!-- /memoria:export -->
```

The heading may change without changing the export identifier.
Identifiers must be unique within a document.

### 3.3 Import that section

An **import** declares a dependency and marks where Memoria writes a copy.

**Syntax in the root README:**

```markdown
<!-- memoria:import src="retrieval/README.md#summary" -->
## Retrieval

Retrieval selects documents that are relevant to a query.
<!-- /memoria:import -->
```

The path is relative to the importing document.
The text between the import markers is generated. The surrounding text belongs to the author.

Humans and agents create the relationships. Memoria validates them and maintains the copied text.
It must not invent architectural claims.

### 3.4 Keep rendering narrow

Rendering must change only declared import blocks. It must preserve all other text.
Running it twice with the same inputs must produce the same file.

Missing exports, duplicate identifiers, and malformed blocks must produce clear errors.
Markers shown inside fenced code examples must not act as declarations.

**Limit:** Blocks cannot overlap or nest.
Parents write their own exported summaries outside imported blocks.

Links and images must remain valid when copied into another directory.
The first release may reject forms that it cannot safely render.
It must not silently produce broken links.

### 3.5 Keep three structures separate

The **file tree** comes from Git and selection.

The **document scopes** come from folders and explicit handoffs (section 2.5).

The **import graph** comes from explicit imports. It may include cross-folder dependencies.
It must be a directed acyclic graph: a graph with no dependency loops.

Normal Markdown links may contain loops. Only import loops are errors.
An error must show the complete loop and the import locations.

The default authoring pattern should be simple: parents import child summaries.
Cross-folder imports are available when needed. No automatic cycle repair is required.

### 3.6 Links are navigation, except handoffs

A normal Markdown link must not create a review dependency.
It means “read this related page,” with one exception: a link to a tracked document in a strict subfolder is a handoff (section 2.5).
A handoff moves coverage. It creates no waiting and no content freshness.

Lint may report a local link to a document with no matching import as a hint.
The hint must be suppressible and must not fail CI by itself.

No custom categories such as “core,” “useful,” or “optional” are required initially.

### 3.7 Find missing connections

Folder scopes do not guarantee that a reader can find a document.

**Orphan rule:** A document is disconnected when no path from the root README reaches it through local links or imports.
This is a navigation warning, not a coverage failure.

The graph must still show disconnected documents. It must not hide them.
Lint should identify their paths and scope file counts.

## 4. Change detection and review

### 4.1 Use content fingerprints

A **fingerprint** is a hash of the inputs used for a review.
Use XXH3-64 with the default secret and seed zero.
Cryptographic proof is outside the intended threat model.

Include selected file paths and content hashes. This must detect additions, deletions, renames, and content changes.
Use a stable order and an unambiguous record format.

Imported inputs must include the target identity and the actual exported section content.
Unrelated text elsewhere in the exporting document must not invalidate consumers.

A commit identifier or timestamp must not decide review validity.
A rebase with identical inputs must not require another review.

### 4.2 Make formatting filters optional

Raw content hashing is the default.
A project may opt into a language-specific filter that removes known formatting-only changes.

Do not use a generic “remove whitespace, comments, and quotes” rule.
A language-aware implementation can still be wrong. Each filter needs a narrow, stated guarantee and tests.

If a file cannot be parsed safely, fall back to raw hashing and report the fallback.
The filter name, version, and settings must be part of the fingerprint policy.

Python remains raw in the initial configuration. No filter is enabled automatically.
Newline conversion also needs an explicit policy; do not assume all content treats newlines the same way.

The first release may have no filters. Any initial filter must be a separate, optional feature.
A broad AST framework is not required for the core pilot.

### 4.3 Track policy changes

Ownership changes, ignore changes, and filter changes can change what a review covers.
Memoria must detect changes to the effective review inputs and policy.

A rule edit that selects the same files must not make a document pending, because every input a reviewer read is still the same.
A rule edit that adds or removes a source already appears as a changed input.
The policy fingerprint still belongs to the review token, so a rule edit between a capture and its acknowledgement refuses that acknowledgement.
A release that changes a fingerprint algorithm or a filter must request the affected reviews explicitly, because the policy fingerprint alone does not.

Project documentation guidance is review context only.
Changing a guidance entry or a guidance file must not automatically make documentation stale.
Memoria cannot deterministically prove that existing prose follows a semantic writing rule.

Do not hash review timestamps, documentation guidance, host ignore rules, or the state file as source inputs.
Otherwise, recording a review or changing review guidance could trigger unrelated source-based reviews.

Each review stores the guidance digest that its reviewer saw.
A changed digest is one assessment item, not a pending cause.
The review plan reports it once, `memoria guidance --changed` lists the affected documents, and `status` counts them.
`check` keeps the advisory in its JSON diagnostics and does not fail.
The reviewer decides which documents the change affects and requests their review with an explicit invalidation.
The item persists until a real review acknowledges the new guidance.
No command manufactures a review record to dismiss it.

The guidance digest uses XXH3-64 with seed 0 and the canonical domain `memoria.guidance.v1`.
The encoding starts with that domain and the entry count, and then each entry's four length-prefixed UTF-8 fields.
It stays outside the policy hash, the input manifest, the review schedule, and the import propagation rules.

Section guides extend the same encoding.
After the project entries, a document's entry list holds one entry for each distinct section guide that one of its sections names, sorted by path.
Each such entry has the root scope, the guide path as its source, the kind `section`, and the exact file text.
The sections that name a guide are presentation only and are never encoded.
A document that names no guide keeps its entry list and digest byte for byte, so an upgrade adds no assessment item.
As a result, an edit to a guide is a guidance change for the documents that name it, and for no other document.

### 4.4 Explicitly invalidate documentation

A human or agent may know that documentation needs semantic review even when source fingerprints have not changed.
Memoria must support explicit invalidation for this case.

Examples include:

- Rewrite documentation using Simplified English.
- Replace outdated terminology.
- Review a subsystem after an architecture decision.
- Add failure-mode explanations across a documentation tree.

The command is:

```sh
memoria invalidate <scope> --reason "<reason>"
```

The scope may be one document, a documentation subtree, or the whole project.
The exact scope syntax is proposed, but the capability is required.

Memoria must store the invalidation in its state file.
It must not edit every document just to insert the reason.
The reason must appear in `status`, the review plan, and every affected review artifact.

An explicitly invalidated document remains pending until it is reviewed against that invalidation.
Acknowledgement clears only the invalidations that were included in the reviewed snapshot.
If another invalidation is added during review, the older acknowledgement must not clear it.

Explicit invalidation is separate from input staleness:

```text
Input staleness
= deterministic change to scope sources, imports, or handoffs

Explicit invalidation
= semantic review requested by a human or agent with a reason
```

Both kinds of pending work may exist at the same time.
The review artifact must present all active reasons together.

### 4.5 Store the latest review

Use one versioned state file: `memoria.lock`, beside `memoria.toml` at the worktree root.
It is generated, machine-owned binary state, at format version 3. The reader also accepts format version 2.
Keep the latest review for each document. Do not append an endless journal to the document.

The artifact must be deterministic, portable, bounded, atomic, corruption-detecting, and safe to commit.
One logical state must produce one byte sequence.

`memoria state merge-driver` must merge two versions by document against their common ancestor.
It must select complete reviews, keep every unanswered review request, and leave the current version unchanged when it refuses.
It must not decide freshness.
It must hold only the information that the review, acknowledgement, invalidation, Git, and migration contracts need.
Historical event logging is outside this release.

The frame is a magic value, a format version, a codec, a decoded length, a body, and an XXH3-128 checksum.
The payload normalizes records into canonical tables of strings, paths, repeated content descriptors, guidance digests, Git contexts, and integer vectors.
The [state guide](state.md) gives the exact layout, the limits, and the measured sizes.

The release has one clean cutover for configuration and review artifacts.
The state file changes lazily: the first ordinary state write rewrites a format 2 lock as format 3, with every record kept and marked as having no coverage evidence.
The legacy path is `.memoria/state.json` and the current path is `memoria.lock`.
A lone `.memoria/state.json` produces `state_legacy`; both files together produce `state_ambiguous`.
There is no automatic migration and no reserved alias.

Git history can retain older committed records. Uncommitted replacements are not a full audit history.

Each record must identify the document, reviewed inputs, review time, reviewer, result, and short note.
It should also record the available base commit and whether the worktree was dirty.
Those Git fields provide context only.

A result must distinguish between **documentation updated** and **reviewed; no update needed**.
Both outcomes can make a review current.

**State details:** Retain per-file and per-import hashes so the tool can explain changed inputs.
Also record the reviewed document content, excluding tool-owned metadata.
Later document edits can then invalidate that review without affecting unrelated consumers.

### 4.6 State the review requirements

The review plan must group work by document, not create one task for every changed file.
A hundred changed files in one document's scope are one review task for that document.

The default result of a review is a small manifest of requirements. It must
explain the cause and name the relevant context:

- Changed input identities with their relationship to the document, and the previous review with its evidence state.
- The document's scope, its handoffs, and the documents that hand its folder to it.
- Export consumers and co-covering documents, bounded, for judgment only.
- The review mode, the suggested sections, and the ordered fallback reasons.
- The suggested reads, the guidance references, and the covered invalidations.

The manifest must carry no document body, no source body, no import body, no
historical content, and no authored guidance prose. Ordinary file tools supply
the reading. Memoria must add no read command, no range command, and no
content API.

Show input size before a review. Do not silently omit changed inputs. Keep the
manifest proportional to the number of changes, not to the size of the
scope.

`--full` must produce an explicit complete export with the same token. The
export carries every reviewed byte for offline reading.

A hash alone cannot reproduce old file contents.
When the old content is unavailable, label the evidence as unavailable and provide the current inputs.
Do not present a diff from a different snapshot as the reviewed diff.

### 4.6.1 Map document sections to sources

Any tracked document can declare optional advisory sections. A section maps one part of
the prose to the sources it describes.

```markdown
<!-- memoria:section id="persistence" files="handle.go service.go" -->
## Saving and synchronizing

Save writes a local archive. Sync also uploads the archive.
<!-- /memoria:section -->
```

Sections are advice and nothing more. They add and remove no input, so a
document's scope is identical with or without sections. They must not carry
their own freshness or acknowledgement. They must not narrow the input state that
acknowledgement validates.

The grammar is exact and small:

| Element | Rule |
| --- | --- |
| Markers | Column zero. The attribute order is fixed. Trailing spaces, tabs, LF, and CRLF are permitted. No trailing prose. |
| `id` | `[A-Za-z][A-Za-z0-9_-]{0,63}`. Case-sensitive and unique in one document. It implies no identity across documents. |
| `files` | Optional when `guidance` is present. One or more tokens relative to the document's folder, separated by exactly one space. A token is a literal path, a glob pattern, or a `!` exclusion. |
| `guidance` | Optional, and always the last attribute. Exactly one path to a registered section guide (§2.6), relative to the document's folder. |
| Body | Nonempty authored Markdown. The first block must be a Markdown heading. |
| Nesting | Sections do not nest. An export or import can sit wholly inside a section. A section cannot sit inside or cross an export or import. |

A section describes a kind of file, so its `files` can name a pattern as well
as a path:

```markdown
<!-- memoria:section id="auth" files="src/auth/** !src/auth/tests/** !src/auth/generated.rs" -->
## Authentication
<!-- /memoria:section -->
```

Each token has one of three forms:

| Token | Form | Meaning |
| --- | --- | --- |
| Literal path | No `*`, `?`, or `[` | One source. It must resolve to a selected regular source file in this document's scope. |
| Pattern | Contains `*`, `?`, or `[` | Every source in this document's scope whose path, relative to the document's folder, matches. |
| Exclusion | `!` followed by a literal path or a pattern | Removes every matching source from the section. |

A section maps the union of its literal paths and patterns, minus the union of
its exclusions. The order of the tokens never changes the result. An exclusion
also removes a source that a literal path names. A section must include at
least one token; exclusions alone are invalid.

Patterns use the same glob grammar as selection rules (§2.3): `*` and `?`
stay within one path component, `[...]` is a character class, and `**` matches
directories. Memoria matches patterns with one shared engine for selection
rules and sections. A pattern matches only sources in the document's effective
scope, so it never matches a tracked document, a reserved or guidance file, an
ignored input, or a handed-off path. Memoria expands each pattern to concrete
files at every resolution. All later rules, including the mapping identity,
use those files.

Memoria must reject an absolute path, a drive prefix, a backslash, a `.` or
`..` component, an empty component, a control character, whitespace, a quote,
a brace, an unclosed character class, a second `!`, and a duplicate token. A
literal path must also not name a reserved file, a guidance file, a tracked
document, an ignored input, a symlink, or a handed-off path. A literal path
must not contain `]`. A mapping that names a file
that became a tracked document reports: "`docs/workflow.md` is now a tracked
document, not a source in this document's scope; name the sources that the
section describes". This syntax cannot spell a
filename that contains a space, starts with `!`, or contains `*`, `?`, `[`,
`]`, `{`, or `}`. Such a file stays a valid ordinary input, and a pattern can
still match it.

A pattern or an exclusion that matches nothing is valid. `memoria lint`
reports it as the hint `section_pattern_empty`, and `status --explain` lists it
for one document. Other commands do not report it.

One source can belong to several sections. After that source changes, all of
those sections become suggestions.

A suggestion lists the sources to read for that section: every literal path,
and each pattern match that changed. It also carries the authored tokens and
the number of sources they match. The complete expansion is available on
demand from `status --explain`. This limit applies to the reading list only.
Freshness, scope, the input manifest, and acknowledgement always use every
source in the scope, whether or not a pattern matches it.

Marker text inside fenced or indented code is inert. Section-like text inside
a generated import body is inert for the consumer.

One invalid mapping makes the whole document's advice unusable. Partial advice
cannot narrow a review, because a reader cannot tell which mapping the author
meant. Memoria must report `section_mapping_invalid` with the document path, the
line, and a precise reason. The diagnostic is a warning. `lint` must not fail
because of optional section advice alone. `review` must select the full
baseline. `ack` can accept that full review when the structural requirements
stay valid.

Mapping identity uses the sorted section identifiers and each section's sorted
normalized source set. For a pattern, the source set is its expansion over the
scope. Body edits, heading text, moved line ranges, the section guide, and a
rewrite of the tokens that keeps the same source set do not change it. Any
changed association requires a full baseline.

A pattern does not make an added file a focused review. An added or removed
source is a changed path set, so that review is a full baseline. The change
still names the sections whose patterns match the added file. After that review
is acknowledged, the next change to the file can suggest those sections. A
literal path to a deleted or renamed file makes the mapping invalid until the
document is edited. A pattern keeps the mapping valid.

#### Section guides

A section can name one section guide, which supplements project guidance for that section:

```markdown
<!-- memoria:section id="commands" files="justfile Cargo.toml" guidance="docs/templates/agent-commands.md" -->
## Commands
<!-- /memoria:section -->
```

The `guidance` value is exactly one path token. Memoria must reject an empty
value, whitespace, a quote, a control character, `\`, `:`, `#`, `?`, a glob
character, a leading `/`, and more than 1024 bytes. `.` and `..` components are
permitted. The path resolves relative to the document's folder, exactly like an
import `src`, and an escape above the root is refused. The resolved path must be
a registered section guide.

A section with `guidance` and no `files` is a guide-only section. Its source set
is empty, a change never suggests it, and it adds no input. It contributes its
identifier with an empty source set to the mapping identity, so its first
appearance requires one full baseline. Adding `guidance` to a mapped section
keeps the identity.

| Problem | Code | Severity |
| --- | --- | --- |
| A malformed `guidance` attribute or token, a root escape, or more than 64 distinct guides in one document | `section_guidance_invalid` | Error |
| The resolved path is not registered | `section_guidance_unregistered` | Error |
| A registered guide is missing or breaks a registration rule | `guidance_file_missing`, `guidance_file_invalid` | Error |
| A bad `id` or `files` while the `guidance` token parsed | `section_mapping_invalid` | Warning. The section's advice is withdrawn, but its guide still applies. |
| `files` names a registered guide | `section_mapping_invalid` | Warning that names the guide as the cause |
| A registered guide that no section names | `section_guidance_unused` | Hint, shown only by `lint` and `--verbose` |

A guide is review context only. It never selects files, changes coverage,
decides freshness, or adds an acknowledgement. Guide text is opaque: Memoria
follows no include or link in it and reads no marker in it, so cycles cannot
occur. A guide never applies to a generated import body.

### 4.7 Review a fixed snapshot

The CLI must identify the exact input snapshot that a reviewer receives.
Acknowledgement must name that snapshot, not whatever happens to be current later.

**Interface:** Return a review token with each review, printed and saved alike. Require the same token when recording the result. The token alone is enough: a saved artifact is only for a review that leaves the checkout.

The token must bind the complete input manifest, the complete prior review
record, and the complete review context. The review context must bind the
document kind, its sorted handoffs `(subtree, target)`, the nested
repositories in its covered folders, the effective selection policy and its
scope path set,
the section mapping associations, the effective guidance digest, and the
transitive provider closure.

Before writing the record, the CLI must rebuild every bound component and
recompute the token. It must never validate only the suggested reads, the
suggested sections, or the changed files. If any bound component changed
during review, it must reject the acknowledgement and explain the difference.

State writes must be atomic. Conflicting updates must not silently replace another review.
An LLM may acknowledge directly, but it must supply a short reason. “Done” is not sufficient.

A token and an artifact digest are consistency checks. They are not
signatures. An ordinary reader can observe intermediate file contents that
later change back. The CLI cannot prove which bytes that reader saw. It cannot
remove the final filesystem race with an arbitrary external editor. It
preserves stable collection, locked revalidation, and compare-and-save without
claiming immutable direct reads.

### 4.8 Propagate only relevant changes

A source change makes pending every document whose scope contains it.
It does not immediately require every ancestor to review its prose: an ancestor that handed the folder off is not pending.

**Fan-out.** In a fully linked README tree, one source change makes exactly one README pending. Each same-folder document, and each ancestor that does not hand the folder off, adds one more review. Each of those documents needs its own whole-document review and acknowledgement; nothing batches, copies, or propagates an acknowledgement.

Review dependencies before their consumers. Import providers come first.
Documents that share sources are ready together and never wait for each other.

```text
Implementation changes
→ The documents whose scope contains it are reviewed
→ Their exported summaries stay the same
→ Stop: no consumer review is required
```

```text
Implementation changes
→ The document that covers it is reviewed
→ Its exported summary changes
→ Refresh the consuming document's import
→ Review that consumer
→ Continue only if its own exported content changes
```

While a provider is pending, show consumers as waiting for it where necessary.
Do not ask an agent to review them against a summary that may still change.

## 5. CLI and agent support

### 5.1 Command surface

The exact names are proposed. These capabilities are required across the planned product.

| Command | Purpose |
| --- | --- |
| `memoria init` | Create root configuration and guide initial setup. |
| `memoria status` | Show coverage, input size, and review state. |
| `memoria lint` | Check structure, configuration, markers, and link hints. |
| `memoria review` | Show the ordered review plan. A document path states one document's review requirements. `--full` exports the complete content. `--save DIR` writes the artifact outside the worktree. |
| `memoria render` | Refresh declared import blocks only. |
| `memoria ack` | Record a selected document's review result against its snapshot. |
| `memoria check` | Run read-only validation for CI. `--base COMMIT` fails only for documents that the change since that commit touched, and lists the older pending ones. |
| `memoria graph` | Show document scopes, handoffs, imports, and current status. |
| `memoria invalidate` | Mark one document, a subtree, or the whole project for semantic review with a reason. |
| `memoria agent install` | Install the managed skill for supported agents. |
| `memoria agent uninstall` | Remove or restore files managed by that installation. |

Review plans and checks must support human-readable and structured JSON output.
Read-only commands must not call an LLM or alter project files.

### 5.2 Show the footprint

Status must make excessive input scope easy to spot.
Show document counts, handoffs, overlapping sources, selected file count, input bytes, and review counts.
Show disconnected documentation and files that no document covers.
Show active explicit invalidations, their reasons, and how many documents remain pending for each one.

**Example output:**

```text
Documents       13: 12 READMEs, 1 opted-in document; 12 handoffs; 0 sources covered by more than one document
Selected files  847
Input size      6.2 MiB
Reviews         9 current, 2 pending, 1 never reviewed, 0 waiting
Invalidations   1 active, 7 documents pending
Navigation      1 document(s) not reachable from the root
```

Explain exclusions when requested.
Do not scan large ignored directory trees just to produce exact ignored-file counts.

### 5.3 Show the documented architecture

The graph must include all tracked documents, including disconnected ones.
Distinguish handoff edges from declared import edges and navigation links, and list overlapping sources.

Overlay review state without implying that the graph is a complete code-dependency map.
A source change must be distinguishable from a change in documentation structure.

Start with a terminal view and a machine-readable export.
A web application or advanced graph editor is not required.

### 5.4 Maintain one canonical skill

The Memoria project must contain the source skill that explains how to use the tool.
Small installation adapters may package it for Codex and Claude.

This is not a runtime plugin framework. It is a managed skill bootstrap.
It must not require Memoria to run its own hosted LLM or maintain a separate review engine for each agent.

The skill must explain document scopes and handoffs, imports, review order, generated regions, acknowledgement, and the final check.
It must teach agents to use CLI results instead of reconstructing the dependency system themselves.

### 5.5 Install and uninstall safely

Installation must detect supported skill locations and allow a custom path.

**Commands:**

```sh
memoria agent install
memoria agent install --target codex --path /custom/skills
memoria agent install --target claude --dry-run
memoria agent uninstall --target codex
```

The adapter must follow the target agent's supported layout.
This specification does not freeze vendor-specific directory paths.

Before writing, display the target agent, destination, and file changes.
Back up existing files that will be replaced. Provide a dry-run mode.

Prefer a dedicated Memoria skill directory. Never replace shared agent configuration wholesale.
Installation must not grant new agent permissions or execute project-supplied code.

Keep an installation record with managed paths, versions, backups, and installed content hashes.
Repeated installation of the same content should make no changes.
A failed installation must not leave a partly installed package.

Uninstall must remove only Memoria-managed content and restore replaced content when safe.
If the user edited an installed file, preserve it and report the conflict.
Never silently overwrite those edits with a backup.

### 5.6 Add project documentation guidance

The root configuration may contain short writing rules and references to guidance files.
Memoria must include the applicable guidance references in each review artifact, and the complete guidance text in each full export.
That guidance informs the reviewer. It does not change fingerprints or staleness.
When a project wants existing documentation reviewed against a new rule, it should create an explicit invalidation with a reason.

A missing guidance file must produce a clear error. Do not silently skip it.
The canonical skill must tell the agent to read these project rules.

A section guide (§4.6.1) is a reusable file of writing rules for one kind of section.
The authority order is: task and higher-priority instructions, then project guidance, then the section guide.
A section guide supplements project guidance and never overrides it.
Memoria orders and labels the layers. It never ranks, merges, deduplicates, or detects contradictions.
The guidance views (`memoria guidance` and `packet view --section guidance`) print one rule when a section guide applies:
"Project guidance applies to the whole document. A section guide adds to it for the sections that name it. If they conflict, follow project guidance and report the conflict."
A reviewer follows project guidance, states a conflict in the `ack` note and to the owner, and never edits a guide or a registration only to pass a review.
A conflict alone does not block an acknowledgement.

Every guide of a document is bound into its review context, including the guide of a section that the review does not suggest.
A guide edit after an artifact is saved makes `ack` fail with `guidance_changed` and writes nothing.

Simplified English and ADHD-friendly structure are project preferences, not hard-coded rules for every user.
A separate LLM style-linting service is not required.

### 5.7 Finish with a deterministic check

A typical source-change workflow is:

```text
Implement and test
→ memoria review
→ Review or edit the next dependency-ready document
→ Render imports before reviewing their consumers
→ Acknowledge each reviewed snapshot
→ Repeat until the plan is clear
→ memoria check
```

A semantic maintenance workflow may start instead with:

```text
memoria invalidate <scope> --reason "..."
→ memoria review
→ Heal and acknowledge affected documents in dependency order
→ memoria check
```

CI must fail for unresolved required reviews, coverage errors, invalid imports, cycles, or outdated generated blocks.
It must provide the affected paths and the reason.

Optional lint hints must remain separate from failures.
Default human output of other commands omits advisory hints, also for the document that `review` or `explain` names.
`--verbose` keeps every hint, in human output and in JSON.
CI checks matching inputs and valid structure. It does not certify semantic correctness.

Document pre-commit hook setup. Automatic hook installation is outside the initial scope.
A hook should use the deterministic check, not trigger an unexpected LLM review.

## 6. Delivery scope

### 6.1 Core pilot

Build the review loop before the convenience features.

The pilot includes source selection, folder scopes with explicit handoffs, raw XXH3-64 fingerprints, explicit section imports, the state file, and explicit semantic invalidation.
It also includes review planning, review artifacts, rendering, acknowledgement, and a deterministic final check.

Use a three-level documentation example to test the full workflow.
DIA is the first intended consumer, including corpus types, NaiveRAG, and shared execution documentation.
DIA-specific knowledge belongs in DIA, not in Memoria.

### 6.2 First-release additions

Add the footprint view, graph display, navigation warnings, and missing-import hints.
Add project documentation guidance and the safe Codex and Claude skill installers.

Local override details and any first language filter must be tested before release.
A filter must not delay the core pilot or become a prerequisite for using Memoria.

### 6.3 Not included initially

Do not build repository-wide automatic rewriting, inferred semantic dependencies, or a hosted review service.
Do not add cross-repository imports, a rich link ontology, automatic cycle repair, or an append-only review journal.

No editor integration, documentation hosting, broad AST framework, or automatic hook management is required.
Opted-in Markdown documents use the same rules as READMEs. Links never opt a file in.

### 6.4 Acceptance tests

| Scenario | Required result |
| --- | --- |
| A selected source file changes. | Every document whose scope contains it needs review. Unrelated branches do not. |
| A selected file is added, deleted, or renamed. | The input set of every document whose scope held or holds it changes. |
| A parent links a new child README. | The parent hands that folder off, and its review inputs are recalculated. |
| A child README exists without a link or import from its parent. | Both documents cover that folder, and lint reports `handoff_absent`. |
| An ignored generated file changes. | No review is required for that file. |
| A local include restores a Memoria-excluded fixture. | The fixture appears in the inputs of the documents whose scope contains it. |
| A tested filter sees a supported formatting-only edit. | The documentation fingerprint stays unchanged. |
| A filter fails or sees unsupported syntax. | Raw hashing is used and the fallback is visible. |
| A reviewer finds no documentation change necessary. | A note records the review without forcing prose edits. |
| A guidance entry changes. | Existing READMEs do not become stale automatically. The new entry appears in future review context, and status reports an advisory. |
| The whole project is explicitly invalidated with a reason. | Every document in scope becomes pending and receives the same semantic review reason. |
| Only one subtree is explicitly invalidated. | Documents outside that scope remain current unless another rule affects them. |
| A document is reviewed against an explicit invalidation. | Acknowledgement clears that invalidation for that document without requiring a source change. |
| A new invalidation is added after a review artifact is created. | The older acknowledgement does not clear the new invalidation. |
| Inputs change after the review artifact is created. | Acknowledgement is rejected. |
| A rebase changes commits but not reviewed content. | The review remains current. |
| An exported summary changes. | Only its actual consumers become affected. |
| Unrelated prose changes outside that export. | Consumers of that export stay current. |
| Imports are rendered twice. | The second run changes nothing; authored text is preserved. |
| An import is missing or cyclic. | The tool reports the exact reference or cycle. |
| A document has no navigation path from the root. | It remains visible and receives a warning. |
| A normal link has no explicit import. | It remains a link, or a handoff when it targets a tracked document in a subfolder; any hint is non-blocking. |
| An installed skill was edited locally. | Uninstall preserves the edit and reports a conflict. |
| The workflow has no unresolved required work. | The deterministic CI check passes without an LLM. |

### 6.5 Deferred scope

These items are outside this release:

- The README graph explorer and its localhost server.
- Automatic documentation authorship and automatic semantic invalidation from guidance text.
- Historical event logs and trained compression dictionaries.
- Changes to the Git configuration of a user. The user registers the merge driver.
- Automatic migration of version 1 review state and alternate fingerprint algorithms.
- Hooks for agent clients, and other agents.

These platform items are also outside this release:

- Windows support, network filesystem durability, and Unicode or case normalization of paths.
- Automatic client trust, permission changes, and plugin installation.
- Automatic cleanup of persistent installation locks or legacy skill directories.

Keep these choices separate from the main invariant:

> **A document needs review when its review inputs change or when it is explicitly invalidated with a reason. Review must not spread to consumers because of unrelated changes upstream.**

## 7. Compatibility with 0.6

Memoria 0.7 is a breaking release with one clean cutover.

| Layer | 0.6 | 0.7 |
| --- | --- | --- |
| `memoria.toml` `version` | 2 | 3 only |
| Review manifest `manifest_version` | 1 | 2 |
| Full export `packet_version` | 3 | 4 |
| `packet view` `view_version` | 1 | 2 |
| Review context | v1, selection version 1 | v2, selection version 2, policy `section-review-v2` |
| `memoria.lock` frame | format 2 | format 3 written, formats 2 and 3 read; document identities may name opted-in Markdown; each record carries coverage evidence |

Disposable review artifacts from 0.6 are refused with regeneration text. There is no converter and no legacy reader.

Committed review history is read as-is. Reading never writes. The first ordinary state write (`ack`, `invalidate`, or `init --apply` on an empty project) rewrites the lock as format 3. Every record keeps its stored values and is marked as having no coverage evidence until its document's next acknowledgement. There is no conversion command, no reset, no pruning, no backfill, and no fabricated acknowledgement.

A README that links or imports every tracked document directly below it keeps its 0.6 scope and policy, so it stays current. A README with an unhanded nested README now also covers that folder, so it is pending. When the exact proof holds, the fallback is `handoff_changed`. Otherwise it is `coverage_unrecorded` with a reason. A README that 0.6 reviewed more than once usually gets `coverage_unrecorded` (`revision_not_first`).

Memoria 0.6 refuses configuration version 3. After the first 0.7 write, its read-only `state inspect` and `state diff` report `state_unsupported_schema` (exit status 4) for the format 3 lock. That lock is valid: keep it.

## 8. Compatibility with 0.8

Memoria 0.9 adds section guides. The token, the review context, the lock format, and configuration `version = 3` are unchanged.

| Layer | 0.8 | 0.9 |
| --- | --- | --- |
| `[documentation] section_guidance_files` | Refused as an unknown field | Accepted in the root `memoria.toml` only |
| Review manifest `manifest_version` | 2 | 3: `review.sections[].guidance` and `section` guidance references |
| Full export `packet_version` | 4 | 5: section guide entries with their exact text and sections |
| `packet view` `view_version` | 2 | 3: the authority rule in the guidance view |
| Guidance digest | `memoria.guidance.v1` | Unchanged for a document that names no guide |

Disposable review artifacts from 0.8 are refused with regeneration text. There is no converter and no legacy reader.

Memoria 0.8 refuses a configuration with `section_guidance_files` and names the field. Upgrade every executable, including setup-action version pins, before a project registers a guide.
