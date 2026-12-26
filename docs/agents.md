# Agent integrations

**Takeaway:** Memoria can install a skill package for Codex or Claude. The installation is explicit, reversible, and local. It creates no review.

## Contents

1. [Mental model](#1-mental-model)
2. [Skill destinations](#2-skill-destinations)
3. [Skill lifecycle](#3-skill-lifecycle)
4. [Retained files](#4-retained-files)
5. [A Stop hook from an older version](#5-a-stop-hook-from-an-older-version)
6. [Limits](#6-limits)

## 1. Mental model

The **skill** teaches an agent the review procedure. It is a package of five Markdown files that the agent reads: `SKILL.md` with the five review stages, and four reference files that it loads only when it needs them (`review-details.md`, `saved-exports.md`, `integrations.md`, and `section-guidance.md`). One body serves Codex and Claude.

It is optional. Memoria works completely without it. An agent without the skill can start with `memoria onboard`: it prints what Memoria is, where the project stands, and the next command, in under about 1,000 tokens. `memoria onboard agent` describes the skill.

The preferred command name is `memoria integrations skill ...`. The `memoria agent ...` names in this guide remain supported, with the same arguments, data, diagnostics, and exit statuses. The [integrations guide](integrations.md) maps the two spellings and describes the other branch, `memoria integrations github`.

## 2. Skill destinations

The default scope is `local`, which means inside the selected Git worktree.

| Target | Local package | Global package |
| --- | --- | --- |
| Codex | `<worktree>/.agents/skills/memoria/` | `$HOME/.agents/skills/memoria/` |
| Claude | `<worktree>/.claude/skills/memoria/` | `$CLAUDE_CONFIG_DIR/skills/memoria/`, or `$HOME/.claude/skills/memoria/` |

The Codex user destination does not follow `CODEX_HOME`.

A global operation requires `--scope global` and an explicit `--target`. It works outside a Git repository and without `memoria.toml`. It rejects `--root`, which has no meaning for that scope.

`--path` names the skills parent directory, not the `memoria` package itself. It always requires `--target`. A local custom path must stay inside the selected worktree. A global custom path must be absolute.

CAUTION: A path outside the worktree never implies a global installation. Pass `--scope global` when you mean it.

## 3. Skill lifecycle

There are four operations:

```text
memoria agent install   [--target codex|claude] [--scope local|global] [--path DIR] [--replace-existing] [--dry-run]
memoria agent status    [--target codex|claude] [--scope local|global] [--path DIR]
memoria agent upgrade   [--target codex|claude] [--scope local|global] [--path DIR] [--dry-run]
memoria agent uninstall [--target codex|claude] [--scope local|global] [--path DIR] [--dry-run]
```

Each operation reports one of six states: `absent`, `current`, `outdated`, `modified`, `unmanaged`, or `conflict`.

This table gives the result of each operation against each state:

| Operation | Absent | Unchanged managed | Older managed | Modified or foreign |
| --- | --- | --- | --- | --- |
| `status` | Reports `absent`. | Reports `current`. | Reports `outdated`. | Reports the state and the paths. |
| `install` | Installs the package. | Exits 0 without writes. | `skill_upgrade_required`, exit 1. | Preserves files. Needs `--replace-existing` for an unmanaged package. |
| `upgrade` | `skill_not_installed`, exit 1. | Exits 0 without writes. | Replaces verified managed content. | `skill_conflict`, exit 3. |
| `uninstall` | Exits 0 with `no_change`. | Removes owned content, restores a user backup. | Applies the same removal. | `skill_conflict`, exit 3. |

A package is `current` only when its recorded version, its file names, and the bytes of all five files match this executable. An edited reference file, or an unknown file inside the package, makes it `modified`. An upgrade from a single-file 0.6 package replaces exactly the files its record names, and then writes all five.

`--replace-existing` applies only to an unmanaged directory during install. It creates a verified sibling backup first. It never overwrites another target's managed package, edited managed content, a symlink, or a special file.

`--dry-run` lists every proposed write, removal, replacement, backup, and retained file. It changes nothing.

Status exits 0 for any readable inspection, including an absent or modified package. A read failure exits 4. Status never repairs an installation.

### Backups

When install replaces an unmanaged directory, that original content moves to a sibling backup. Uninstall restores it once.

An upgrade keeps only that original backup. It removes the previous Memoria version after the new package reaches its durable state, so backups do not accumulate. Before any removal, Memoria follows the recorded chain and rejects cycles, escaped paths, changed hashes, and foreign targets.

Uninstall never restores an obsolete Memoria package. Unrelated backups stay untouched and appear as retained files.

## 4. Retained files

Uninstall leaves the zero-byte parent lock in place, named `memoria.install.lock`. This is deliberate. If Memoria deleted the lock pathname, a second process could lock a different inode during a concurrent operation.

The lifecycle report names the lock with reason `synchronization_lock` and `removable_by_uninstall: false`.

An absent uninstall creates no directory and no lock. An existing lock alone still produces a successful, idempotent uninstall. Automatic lock cleanup is outside this release.

The report also explains scope overlap. A global Claude skill can hide a local skill with the same name, and Codex can expose several same-name entries across its discovery paths. Memoria reports the copies it finds and preserves the other scope.

## 5. A Stop hook from an older version

Versions up to 0.9.2 could install a `Stop` hook, which printed the number of pending documents at the end of an agent turn. This version does not have it. In the sessions that were studied, none of its messages made an agent continue, and the review procedure of the skill does the same work at a better moment.

A hook that is still installed does no harm. Its command prints `{}` when Memoria refuses it, so the agent client sees an empty answer. To remove it, do one of these two things:

- Before you upgrade, run `memoria agent hook uninstall --target claude` or `--target codex` with the old version.
- After the upgrade, open the configuration file in the table. Delete the `Stop` entry whose command contains `agent hook run`, then delete the record file.

| Client | Configuration file | Record file |
| --- | --- | --- |
| Codex | `.codex/hooks.json` or `.codex/config.toml` | `.codex/memoria-hook.json` |
| Claude | `.claude/settings.local.json` in the main checkout | `.claude/memoria-hook.json` |

## 6. Limits

These integration paths are reserved context in every snapshot, whether installed or absent:

| Category | Paths |
| --- | --- |
| Codex configuration | `.codex/hooks.json`, `.codex/config.toml`, `.codex/memoria-hook.json` |
| Claude configuration | `.claude/settings.local.json`, `.claude/memoria-hook.json` |
| Skill packages | The package, its transaction files, its backups, and its lock |

Memoria labels these files as agent context, not product inputs, so installing an integration never changes documentation freshness. It does not ignore all of `.codex`, `.claude`, or `.agents`. Unrelated files in those directories stay ordinary inputs.

Installation does not modify `.gitignore`, host ignore files, or `.git/info/exclude`, and Memoria never stages these files.

These items are outside this release: agent hooks, other agents, plugin installation, and automatic cleanup of installation locks.

**Next:** invoke `memoria integrations skill status --target codex` to see the current state without changing anything.
