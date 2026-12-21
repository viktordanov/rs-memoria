# From a changed file to a review

<!-- memoria:import src="../design/model.md#purpose" -->
Memoria records which inputs a reviewer checked. When those inputs
change, it identifies the explanations that need another review.
The reviewer decides whether the words are right.
<!-- /memoria:import -->

For example, a change to an imported summary can put two documents in
the queue. The provider goes first. A link that only hands off a folder
does not create that wait.

| Question | Where to start | Evidence |
|---|---|---|
| Which files and documents exist? | The [infrastructure adapters](../../crates/memoria-infrastructure/README.md) read Git and Markdown. The [snapshot](../../crates/memoria-application/src/snapshot.rs) collects the inputs. | [Document cases](../../tests/integration/documents.rs) |
| Who owns the changed file? | The [domain](../../crates/memoria-domain/README.md) resolves [scope](../../crates/memoria-domain/src/scope.rs) and handoffs. | [Handoff cases](../../tests/integration/handoffs.rs) |
| What can a reviewer do next? | The [application](../../crates/memoria-application/README.md) builds the [plan](../../crates/memoria-application/src/usecases/plan.rs). The [executable](../../src/README.md) presents it. | [Workflow cases](../../tests/integration/workflow.rs) |
| Can this review still count? | [Acknowledgement](../../crates/memoria-application/src/usecases/ack.rs) checks the saved artifact against current inputs before the state write. | [Save and acknowledge cases](../../tests/integration/save_ack.rs) |

The [project model](../design/model.md) explains why these checks matter.
The [workspace map](../../README.md#repository-map) shows the dependency direction.
