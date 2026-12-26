# GitHub Actions

**Takeaway:** Memoria writes one small workflow file for your repository. That workflow calls the `setup-memoria` Action, which downloads a verified prebuilt executable on an Ubuntu runner. Nothing here compiles Memoria from source, and nothing here reviews your documentation.

The workflow uses commands of the Memoria version that writes it, so it must pin that version or a later one. `--version` refuses an older value.

CAUTION: A pinned version must be published before the generated job can install it. An install from an unreleased executable writes its own version into the workflow, and that reference cannot resolve until the maintainer publishes it. A release older than 0.7.0 cannot check a project on configuration version 3: it fails with `configuration_invalid`.

## Contents

1. [Mental model](#1-mental-model)
2. [First installation](#2-first-installation)
3. [The generated workflow](#3-the-generated-workflow)
4. [Ownership and your own edits](#4-ownership-and-your-own-edits)
5. [Versions and pins](#5-versions-and-pins)
6. [The setup Action](#6-the-setup-action)
7. [What the checksum proves](#7-what-the-checksum-proves)
8. [States and exit statuses](#8-states-and-exit-statuses)
9. [Limits](#9-limits)

## 1. Mental model

Two components do different work:

- The **CLI** creates and maintains the workflow file in your project. It needs no network and no GitHub credentials.
- The **Action** runs on the GitHub runner. It downloads one release archive, verifies it, and puts the executable on `PATH`.

The CLI never initializes a project, never reviews documentation, and never commits, pushes, or starts a workflow. You commit the generated files through your own Git process.

## 2. First installation

A first-time consumer does these steps in order:

1. Write the root `README.md` of the project.
2. Invoke `memoria init --apply` to create the configuration and the state file.
3. Complete the documented review with `memoria review` and `memoria ack`.
4. Invoke `memoria integrations github install` and read the preview.
5. If the preview is correct, invoke `memoria integrations github install --apply`.

Steps 1 to 3 are prerequisites, not advice. Install and upgrade refuse to write while the root README, `memoria.toml`, or `memoria.lock` is missing or invalid, because the generated job runs `memoria check`. A preview works before initialization and names each missing item. A pending review is permitted: review follows the workflow change. Status and uninstall work in any project, even an uninitialized one.

The fifth command writes two files: the workflow and its ownership record. Examine that difference, review the documentation that the new files affect, then commit the workflow, the record, the configuration, and the reviewed lock.

**The check blocks a merge only when you make it a required check.** Memoria writes the workflow, but only the repository settings on GitHub decide what a merge needs. Until you require the status check `memoria`, the name of the job, a red result reports pending documents and stops nobody. To require it, add a branch ruleset or a branch protection rule for your default branch, turn on "Require status checks to pass", and select `memoria`. GitHub offers the name after the job has run once.

Install, upgrade, and uninstall show a preview and write nothing without `--apply`. The option `--dry-run` selects the same preview explicitly. `--apply` and `--dry-run` together are an argument error.

An apply recomputes its plan from the bytes on disk at that moment. An earlier preview never permits an overwrite of a later edit.

## 3. The generated workflow

The default destination is `.github/workflows/memoria.yml`. A custom `--path` must name one direct `.yml` or `.yaml` child of `.github/workflows`.

The workflow body comes from one embedded template. The `--version` and
`--action-ref` values decide the two references. They default to the version
of the executable that writes the file. The example that follows shows the
0.10.0 references, which require the published 0.10.0 release:

```yaml
name: Memoria documentation
on: [push, pull_request]
permissions:
  contents: read
jobs:
  memoria:
    runs-on: ubuntu-24.04
    timeout-minutes: 10
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
          fetch-depth: 0
      - name: Set up Memoria
        id: memoria
        uses: viktordanov/rs-memoria@v0.10.0
        with:
          version: '0.10.0'
      - run: memoria --version
      - name: Check the documentation
        env:
          DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}
        run: |
          # A pull request and a branch fail only for their own change.
          # The default branch and a tag need every review.
          if [ "$GITHUB_EVENT_NAME" = pull_request ]; then
            set -- --base HEAD^1
          elif [ "$GITHUB_REF_TYPE" = branch ] && [ "$GITHUB_REF_NAME" != "$DEFAULT_BRANCH" ]; then
            set -- --base "origin/$DEFAULT_BRANCH"
          fi
          result="$RUNNER_TEMP/memoria-check.txt"
          memoria check "$@" > "$result" 2>&1 && status=0 || status=$?
          cat "$result"
          if [ "$status" -ne 0 ]; then
            {
              echo '### `memoria check` failed'
              echo
              echo 'Run `memoria review` locally, follow it, and commit `memoria.lock` with your change. CI never records a review.'
              echo
              tr '\r' '\n' < "$result" | sed 's/^/    /'
            } >> "$GITHUB_STEP_SUMMARY"
          fi
          exit "$status"
```

The check depends on what started the job:

| Event | Command | What fails |
| --- | --- | --- |
| A pull request | `memoria check --base HEAD^1` | Only documents that the pull request touched. The log lists the older pending ones. |
| A push to another branch | `memoria check --base origin/<default branch>` | Only documents that the branch touched. |
| A push to the default branch, or a tag | `memoria check` | Every pending document. |

A contributor is therefore not asked for a review that somebody else left open, and the default branch stays red until that review is done. GitHub checks a pull request out as a merge commit, so `HEAD^1` is the branch that receives it. The [command reference](cli.md#memoria-check---base-commit) has the exact rule.

The checkout fetches the whole history, because a branch needs the commit where it started. In a repository with a very large history this can take most of the time of the job.

The job asks for read permission only. It does not use `pull_request_target`, it needs no secret, and it never acknowledges a review. A pending `memoria check` means that a person must review the documentation locally.

When the check fails, the step writes the same output to the summary page of the job. A contributor then sees which documents are pending and which command comes next, without the log. A structural error, such as an unclosed marker, appears there too.

To show the result of the last run in your README, add this badge with your own `OWNER/REPO`. It links to the runs, so a reader can check the claim:

```md
[![Docs](https://github.com/OWNER/REPO/actions/workflows/memoria.yml/badge.svg)](https://github.com/OWNER/REPO/actions/workflows/memoria.yml)
```

Without a branch, the badge shows the default branch. Add `?branch=NAME` after `badge.svg` for another one.

The preview lists the other workflow files that already exist beside the destination. Memoria reads none of them. A new Memoria job can therefore duplicate a documentation check that one of those workflows already runs.

## 4. Ownership and your own edits

Memoria records what it wrote in `.github/memoria-workflows/<filename>.json`. Both files belong in your Git history. The record holds these fields:

- The schema version and the template version.
- The exact workflow path.
- The installer version and the binary version.
- The Action reference and the runner label.
- The expected workflow bytes.

The template version is 2 since the job compares a pull request with its target and writes a summary. A workflow with template 1 keeps working: it runs the full check on every event, and its state is `outdated`. To replace it, run `memoria integrations github upgrade --apply`. After that, use the same or a later Memoria for this command: an older one cannot rebuild template 2, so it reports `conflict` and changes nothing.

Memoria owns a workflow only when a valid record names it. Memoria never adopts a file without that record, even when the bytes match the current template exactly.

| State | What Memoria found | What a mutation does |
| --- | --- | --- |
| `absent` | No workflow and no record | Install creates both. Uninstall succeeds with no change. |
| `current` | A managed file that matches the target | Install and upgrade succeed with no change. |
| `outdated` | A managed file with other recorded values | Upgrade rewrites it. Install asks you to upgrade. |
| `modified` | A managed file that changed after Memoria wrote it | Every mutation preserves it and fails. |
| `unmanaged` | A workflow without a valid record | Every mutation preserves it and fails. |
| `conflict` | An inconsistent or unreadable pair | Every mutation preserves both files and fails. |

To keep your own edits, manage that workflow yourself, or choose another `--path` for the managed one. Memoria has no `--force` option, writes no automatic backup over your file, and merges no YAML.

A mutation moves the file it replaces into private Git metadata before the replacement appears. If the bytes changed between the plan and the move, Memoria puts them back and reports a conflict. The displaced copies stay as recovery files, and this release removes none of them automatically.

The advisory lock serializes Memoria writers only. It does not stop an arbitrary editor. Memoria therefore compares the bytes again immediately before every write.

## 5. Versions and pins

Two pins are separate. The `version` input selects the Memoria executable. The Action reference selects the Action code.

```sh
memoria integrations github install --version 0.10.0 --action-ref v0.10.0 --runner ubuntu-24.04
```

| Option | Default | Accepted values |
| --- | --- | --- |
| `--version` | The running Memoria version | An exact stable version, not older than the running one, with an optional leading `v` |
| `--action-ref` | `v<version>` | A full 40-character commit SHA, or an exact `vX.Y.Z` tag |
| `--runner` | `ubuntu-24.04` | `ubuntu-24.04`, `ubuntu-latest`, `ubuntu-24.04-arm` |

An upgrade keeps the recorded runner unless you give `--runner`. If the recorded Action reference is a release tag, an upgrade advances it to the new version tag. If the recorded reference is a commit SHA, an upgrade keeps that SHA and says so in the preview. Memoria refuses a downgrade of the binary version.

GitHub recommends a full commit SHA for an Action reference. The generated workflow uses a version tag by default, because a release cannot contain its own final commit SHA. To pin the Action by commit, give a reviewed SHA with `--action-ref`.

If you give `--runner ubuntu-24.04-arm`, the job runs on ARM64 and the Action selects the ARM64 archive automatically. You do not select an architecture yourself.

Memoria does not contact GitHub during a preview or an apply. The preview reports that it does not establish whether release assets exist.
A recorded older pin, such as 0.5.0 or 0.6.0, stays readable: `memoria integrations github upgrade --version 0.10.0 --action-ref v0.10.0 --apply` replaces it after 0.10.0 is published.

## 6. The setup Action

```yaml
# This reference selects the v0.10.0 release after it is published.
- uses: viktordanov/rs-memoria@v0.10.0
  with:
    version: '0.10.0'
    sha256: ''   # optional, for the runner's own architecture
```

The Action is a composite Action. One Bash step runs `scripts/setup-memoria.py` with Python 3 and `curl`. It installs no Rust toolchain, no Python package, and no agent integration.

| Runner label | Architecture | Release target |
| --- | --- | --- |
| `ubuntu-24.04` | x64 | `x86_64-unknown-linux-gnu` |
| `ubuntu-latest` | x64 | `x86_64-unknown-linux-gnu` |
| `ubuntu-24.04-arm` | ARM64 | `aarch64-unknown-linux-gnu` |

The Action selects the target from the actual process architecture and compares that with `RUNNER_ARCH`. A disagreement is a refusal. The Action supports Ubuntu 24.04 and 26.04, and it refuses another release rather than warning about it. GitHub moves the `ubuntu-latest` alias to a new image from time to time. 0.10.0 accepts 26.04, and an earlier release refuses it with `platform_unsupported`: use `ubuntu-24.04` there. Ubuntu 22.04, container jobs, Windows, and macOS are outside this release.

The installer does this work in order:

1. It validates the version, the optional digest, the operating system, and the architecture.
2. It downloads the checksum sidecar, then the archive, from the fixed publisher URL.
3. It compares the archive bytes with the sidecar digest, and with your `sha256` input when you give one.
4. It inspects every archive member, then copies only the executable into a new private directory at mode 0755.
5. It examines the ELF machine identity and requires exact equality from `memoria --version`.
6. Only then it appends the directory to `GITHUB_PATH` and writes the `version` and `path` outputs.

Every validation failure stops before step 6, so no `PATH` entry and no output exists for an archive, an executable, or a version that did not pass. Step 6 itself writes two runner files in order. If the second write fails, `PATH` can already hold the entry while the step still fails with `runner_incomplete`. The Action reports that failure; it does not roll the first write back. There is no Cargo fallback and no Cargo input.

The step outputs are `version` and `path`. The `path` output is the absolute executable path. The current step must use that path. Later steps get the executable on `PATH`.

Bounds: 32 MiB for the download, 64 MiB for the expansion, 16 archive members, 1 KiB for the sidecar, and 30 seconds for archive processing. Transfers use a 10-second connection limit and a 60-second limit for each attempt. A transient network error, a 429 response, and a 5xx response get at most four attempts. A 404 response and every validation error get one.

## 7. What the checksum proves

HTTPS and a same-release checksum find corruption in transfer. They do not authenticate a publisher, and they do not prevent replacement of the archive and the sidecar together. A `sha256` input that you reviewed gives an independent expected value. The Action claims no signature and no attestation.

The `sha256` input applies to the archive for the runner's own architecture. No digest from x64 can validate ARM64 bytes. A matrix over architectures must give one digest for each architecture.

## 8. States and exit statuses

| Exit | Meaning for `memoria integrations github` |
| --- | --- |
| 0 | The preview, the status, or the change succeeded. |
| 1 | No managed workflow exists, or an install found values that need an upgrade. |
| 2 | The arguments are invalid, or the request is a downgrade. |
| 3 | Ownership, modification, a lock, or an interrupted transaction prevents the change. |
| 4 | A filesystem error prevents the operation. |

`status` is always read-only. A readable status exits 0 for every state, a conflict included. The JSON envelope uses the command labels `integrations github install`, `status`, `upgrade`, and `uninstall`, and it holds the `applied`, `dry_run`, and `plan` fields.

## 9. Limits

These items are outside this release:

- A persistent executable cache on the runner.
- A custom repository, a mirror, or an arbitrary download URL.
- Automatic adoption, merge, or repair of a workflow that Memoria does not own.
- Automatic removal of the displaced recovery files.
- Ubuntu 22.04, every release other than 24.04 and 26.04, container jobs, self-hosted runners, Windows, and macOS.
- A rollback of the `PATH` entry when the output file rejects a write.

**Next:** invoke `memoria integrations github install` to read the preview for your project.
