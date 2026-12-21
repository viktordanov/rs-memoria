# What a current document means

<!-- memoria:export id="purpose" -->
Memoria records which inputs a reviewer checked. When those inputs
change, it identifies the explanations that need another review.
The reviewer decides whether the words are right.
<!-- /memoria:export -->

## What a change must preserve

| Choice | Reason | Evidence |
|---|---|---|
| Let the author choose scope. | A document can explain a whole project or hand a folder to another document. A nested README alone does not transfer ownership. | [Scopes and handoffs](../concepts.md) |
| Propagate only declared imports. | A provider can change unrelated prose without forcing its consumers to change. | [Review contract](../specification.md#48-propagate-only-relevant-changes) |
| Bind an acknowledgement to the reviewed snapshot. | Another edit between review and acknowledgement can invalidate the result. | [Snapshot rule](../specification.md#47-review-a-fixed-snapshot) |
| Keep guidance separate from freshness. | An editorial change calls for judgment about which explanations to revisit. It cannot grant permission or prove correctness. | [Guidance assessment](../workflow.md#assess-a-guidance-change) |

## Limits and open choices

The [specification](../specification.md#22-find-the-project) leaves support
outside Git open. The [deferred scope](../specification.md#65-deferred-scope)
records possibilities without scheduling them. The [review study](../development/review-context.md)
did not establish token savings. A smaller artifact alone cannot prove
that a reviewer understood the same material.
