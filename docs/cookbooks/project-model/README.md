# Cookbook: a project model page

Some explanations belong to no single folder, for example why two parts of a system have the limits that they have. This cookbook keeps such reasons on one page, the project model. Each area README exports two or three sentences that state what its code promises, and the model page imports them and explains why they fit together. As a result, an ordinary code change costs one short review, and a changed promise shows the model page's reviewer the old and the new sentence.

Choose this pattern when a decision in one area depends on a limit in another. Every output below comes from a real, tested run of one small project. Read [Memoria concepts](../../concepts.md) first if scopes, handoffs, and imports are new to you, and the [cookbook index](../README.md) to compare the other patterns.

## The problem

A page that explains a whole system usually repeats the limits of each part. When a limit changes, the person who changes it updates the README beside the code. The page keeps the old number, and nobody asks whether its reasons still hold.

The reasons are the harder half. A number can be compared with the code. A sentence such as "the shelf time still includes a weekend" can only be judged by a person who sees that the time changed.

**Limits.** Memoria shows which sentence changed and asks for a review. It does not know that a reason depends on that sentence, and a passing `memoria check` does not prove that the reason is right.

## The project

Stacks lends the books of a small library. Two areas decide who has a book, and one page explains how they work together:

```text
project/
├── memoria.toml
├── README.md              # links the three documents below
├── Cargo.toml
├── docs/
│   └── model.md           # tracked: imports both promises, explains the reasons
└── src/
    ├── lib.rs
    ├── loans/
    │   ├── README.md      # tracked: exports the loan promise
    │   └── loan.rs
    └── holds/
        ├── README.md      # tracked: exports the hold promise
        └── hold.rs
```

The test fixture is [`tests/fixtures/project-model`](../../../tests/fixtures/project-model/), where the README files carry placeholder names.

## The pattern

Each fact has one home. An area README owns what its code promises, and the model page owns the reasons that connect the promises. The import carries a promise from the first to the second, so nobody writes it twice.

![Only a changed promise reaches the model page: any edit to loan.rs or hold.rs makes the README beside it pending, and only an edit to an exported promise crosses to docs/model.md and makes it pending. The reasons on the model page belong to that page alone.](promises.svg)

### An area states its promise

The code holds the exact limit:

<!-- cookbook-file: src/holds/hold.rs -->
```rust
/// Days that a returned book stays on the hold shelf.
pub const SHELF_DAYS: u32 = 7;

/// The member who can collect the book, `days` after its return.
pub fn next_member(waiting: &[String], days: u32) -> Option<&String> {
    waiting.get((days / SHELF_DAYS) as usize)
}
```

The README beside it covers the code and exports the promise. Write what a caller or a user can rely on, not how the code does it, because each edit to these sentences also asks for a review of the model page:

<!-- cookbook-file: src/holds/README.md -->
```markdown
# Holds

`hold.rs` holds the shelf time and the order of the members who wait.

<!-- memoria:export id="promise" -->
A returned book stays on the hold shelf for 7 days for the first member who waits. After that, it goes to the next member.
<!-- /memoria:export -->
```

### The model page adds the reasons

The page imports both promises. The text around them says only what no single area can say:

<!-- cookbook-file: docs/model.md -->
```markdown
# How members share one copy

The library owns one copy of most books. Two areas decide who has it.

## What each area promises

<!-- memoria:import src="../src/loans/README.md#promise" -->
A member keeps a book for 21 days and can renew it once. Stacks refuses the renewal while another member waits for the book.
<!-- /memoria:import -->

<!-- memoria:import src="../src/holds/README.md#promise" -->
A returned book stays on the hold shelf for 7 days for the first member who waits. After that, it goes to the next member.
<!-- /memoria:import -->

## Why the promises fit together

A member who waits gets the book when the current loan ends, because a hold stops the renewal.

Nobody reads a book while it is on the hold shelf, so the shelf time is short. It still includes a weekend, because many members can visit only then.
```

The text between the import markers belongs to Memoria: `memoria render` writes it. The project guidance in `memoria.toml` tells reviewers to repeat no limit in their own words, so that a number has only one place to go wrong.

Run `memoria graph`. The model page covers no file, and it depends on exactly two exports:

<!-- cookbook-output: graph -->
```text
Nodes:
  current          README.md (2 file(s))
  current          docs/model.md (0 file(s))
  current          src/holds/README.md (1 file(s))
  current          src/loans/README.md (1 file(s))
Edges:
  handoff README.md -> docs/model.md
  handoff README.md -> src/holds/README.md
  handoff README.md -> src/loans/README.md
  link    README.md -> docs/model.md
  link    README.md -> src/loans/README.md
  link    README.md -> src/holds/README.md
  import  docs/model.md -> src/loans/README.md#promise
  import  docs/model.md -> src/holds/README.md#promise
```

## A code change that keeps the promise

A new function in `src/loans/loan.rs` uses the existing loan period:

```diff
+/// The day a loan ends, counted from the day it starts.
+pub fn due_day(start: u32) -> u32 {
+    start + LOAN_DAYS
+}
```

Run `memoria review`:

<!-- cookbook-output: kept-plan -->
```text
Review plan: 1 pending document (dependency order)
  3. src/loans/README.md  README · input changed: src/loans/loan.rs · ready
     current  docs/model.md  waiting on src/loans/README.md
Next: memoria review src/loans/README.md
```

Only the loans README is pending. The model page waits, because the promise can still change during that review. The reviewer finds that the promise holds and records `no-update`. Then `memoria review` prints:

<!-- cookbook-output: kept-done -->
```text
No document needs review.
```

One code change cost one review of a README with two sentences to compare.

## A code change that breaks a reason

The library shortens the shelf time to three days:

```diff
-pub const SHELF_DAYS: u32 = 7;
+pub const SHELF_DAYS: u32 = 3;
```

1. Edit the promise in `src/holds/README.md` from 7 days to 3 days, and run `memoria review`. The model page is now pending too, and the area comes first:

<!-- cookbook-output: changed-plan -->
```text
warning [imports_outdated]
  Path: docs/model.md
  Line: 11
  Column: 1
  import of src/holds/README.md#promise differs from the current export; run `memoria render`

Review plan: 2 pending documents (dependency order)
  2. src/holds/README.md  README · input changed: src/holds/hold.rs · own text changed · ready
  4. docs/model.md  opted-in document · input changed: src/holds/README.md#promise · waiting on src/holds/README.md  (run `memoria render` first)
Next: memoria review src/holds/README.md
```

2. Review and acknowledge `src/holds/README.md`, then run `memoria render`. It copies the new promise into the model page.

3. Run `memoria review docs/model.md`:

<!-- cookbook-output: review-model -->
```text
Review docs/model.md — opted-in document, pending since revision 1
Scope: 0 sources in docs/ and below
Handed docs/ by README.md (link, line 5)
Baseline: revision 1 by fixture (no-update)
What changed since that review:
  changed  this document's own text
      @@ -9,6 +9,6 @@
       <!-- /memoria:import -->

       <!-- memoria:import src="../src/holds/README.md#promise" -->
      -A returned book stays on the hold shelf for 7 days for the first member who waits. After that, it goes to the next member.
      +A returned book stays on the hold shelf for 3 days for the first member who waits. After that, it goes to the next member.
       <!-- /memoria:import -->

  changed  import of src/holds/README.md#promise
      @@ -1,1 +1,1 @@
      -A returned book stays on the hold shelf for 7 days for the first member who waits. After that, it goes to the next member.
      +A returned book stays on the hold shelf for 3 days for the first member who waits. After that, it goes to the next member.
How to read:
  Mode: full baseline. Review the whole document against its complete current scope, not only the changes.
  imports_changed [src/holds/README.md#promise]: an imported contract changed; review the provider first, render, then review this document against its current scope
  Read first:
    docs/model.md (whole_document)
    src/holds/README.md#promise (current_import)
  Then read the rest of the scope: 1 unchanged import. List the sources: memoria status --explain docs/model.md
  Whole document pass: required
  Guidance: memoria guidance docs/model.md
Next:
  1. Read the whole document and the listed inputs, then the rest of the scope; edit docs/model.md if it is wrong.
  2. After any edit, save a fresh artifact: dir=$(mktemp -d); memoria review docs/model.md --save "$dir"
  3. Record the result: memoria ack docs/model.md --packet <saved file> --reviewer <you> --result <updated|no-update> --note "<why>"
```

The view shows the old and the new sentence. The import is already right, so the question that remains is about the page's own text. It says that the shelf time "still includes a weekend", and three days can miss one. No search for the number 7 would find that sentence.

4. Correct the reason:

```diff
-It still includes a weekend, because many members can visit only then.
+It can miss a weekend, so a member who can visit only then can lose the hold.
```

5. Save a fresh artifact, because the page changed after the first one, and acknowledge the page with the reason in the note:

```sh
dir=$(mktemp -d)
memoria review docs/model.md --save "$dir"
memoria ack docs/model.md --packet "$dir"/memoria-manifest-docs_model.md-<id>.json \
  --reviewer docs-agent --result updated \
  --note "Three days can miss a weekend, so the reason for the shelf time changed."
```

<!-- cookbook-output: ack-model -->
```text
Recorded docs/model.md revision 2 (updated) by docs-agent
```

6. Run `memoria check`:

<!-- cookbook-output: check -->
```text
OK: 4 document(s) current, imports rendered, no coverage or structure errors.
```

Writing down the new consequence can also show that the change itself was wrong. That is a decision for the team, and the review is the moment when somebody sees it.

## Costs and limits

A changed promise costs two reviews and one render, so the pattern pays only while promises are more stable than code. If a promise changes with most commits, it describes the implementation. Shorten it until it states only what others rely on.

The model page sees nothing but its imports. When a reason depends on a detail that no area exports, a change to that detail makes only the area README pending. Export the detail, or move the reason beside the code.

An edit to the reasons makes only the model page pending, because no document imports them. The areas stay current.

## When not to use this pattern

- One area holds the whole explanation. Put the reasons in its README, or in a page [beside the code](../beside-code/README.md).
- The page tells users how to operate the product and gives no reasons. Use the [central docs/ site](../central-docs/README.md) pattern, which imports a summary in the same way.
- The page is a record of a past decision that nobody will update. Leave it untracked, because a review of a record has nothing to correct.
