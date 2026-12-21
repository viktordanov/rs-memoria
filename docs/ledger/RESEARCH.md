# Investigate a review result

1. Read the [item](LEDGER.md), [model](../design/model.md) and [project rules](AGENT-RULES.md).
   State the expected result and the observation that can disprove it.
2. Use a disposable Git repository. Start from the closest
   [integration case](../../tests/README.md). Change one input at a time.
3. Record the revision, CLI version, file tree, command and exit status.
   Compare `memoria status --explain <PATH>` with `memoria review --format json`.
   Distinguish scope, import dependencies and review guidance.
4. For a state change, compare the state before and after the command.
   Keep experiments away from the real lock, installed skills and user configuration.
5. Return the observation, uncertainty and next check to the lead.
   For tracked research, write `NNN-shortname/research.md` here.
   A smaller packet does not establish a saving in review effort.
