# Integrations

**Takeaway:** `memoria integrations` groups the two things Memoria can install for you: an agent skill and a GitHub Actions workflow. Every operation is explicit, reversible, and local. No operation reviews your documentation.

## Contents

1. [Mental model](#1-mental-model)
2. [Command map](#2-command-map)
3. [Compatible command names](#3-compatible-command-names)
4. [What each integration changes](#4-what-each-integration-changes)
5. [Limits](#5-limits)

## 1. Mental model

Memoria has two integration branches. Each one connects Memoria to a different tool:

- The **skill** teaches an agent the review procedure. The agent reads a Markdown package.
- The **github** branch creates and maintains one continuous-integration workflow file.

Both are optional. Memoria works completely without them.

The GitHub branch has a second part that lives outside your project. The workflow file that Memoria writes calls the first-party setup Action. The Action downloads a verified prebuilt Memoria executable on the runner. The two parts are complementary:

| Component | Owner | What it does |
| --- | --- | --- |
| `memoria integrations github` | Your project | Creates and maintains the workflow file and its ownership record. |
| `viktordanov/rs-memoria` setup Action | The runner | Downloads, verifies, and installs the executable, then puts it on `PATH`. |

Neither component initializes a project, and neither one reviews documentation.

## 2. Command map

```sh
memoria integrations skill  install|status|upgrade|uninstall
memoria integrations github install|status|upgrade|uninstall
```

The [agent integrations guide](agents.md) describes the skill branch in full. The [GitHub Actions guide](github-actions.md) describes the workflow branch and the setup Action.

A concrete example:

```sh
memoria integrations skill install --target codex
```

## 3. Compatible command names

The older `memoria agent ...` names remain supported. They take the same arguments, produce the same data, return the same diagnostics, and exit with the same status.

| Older name | Preferred name |
| --- | --- |
| `memoria agent install` | `memoria integrations skill install` |
| `memoria agent status` | `memoria integrations skill status` |
| `memoria agent upgrade` | `memoria integrations skill upgrade` |
| `memoria agent uninstall` | `memoria integrations skill uninstall` |

The JSON envelope of an equivalent command reports the established `agent ...` label under both spellings. A script that matches on `command` keeps working. There is no `memoria integrations agent` level.

Versions up to 0.9.2 also had a `hook` branch. [A Stop hook from an older version](agents.md#5-a-stop-hook-from-an-older-version) says how to remove one.

## 4. What each integration changes

| Branch | Files it owns | Effect on review state |
| --- | --- | --- |
| skill | The package directory, its record, its backups, and its lock | None. The package is agent context. |
| github | The workflow file and its ownership record | The two new files are ordinary documentation inputs. |

Install and upgrade in the `github` branch need an initialized project, because the generated job runs `memoria check`. The skill branch needs none.

The skill stays outside the documentation inputs, so its installation never changes freshness. The workflow file and its ownership record belong in your Git history, so they are ordinary inputs. A new workflow makes pending every document whose scope contains it. Review follows the change, as it does for any other new file.

No integration command acknowledges a review. Only `memoria ack` does that.

## 5. Limits

These items are outside this release:

- Other continuous-integration systems.
- Other agents, and agent hooks.
- Automatic adoption of a workflow file that Memoria does not own.
- Automatic acknowledgement after a workflow change.

**Next:** invoke `memoria integrations github status` to see the workflow state without changing anything.
