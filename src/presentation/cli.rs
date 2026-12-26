//! Command-line grammar.

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Human,
    Json,
}

/// When human output uses color. `auto` colors a terminal unless NO_COLOR is
/// set or TERM is dumb; `always` also colors a pipe; `never` never colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

/// A topic of `memoria onboard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OnboardTopic {
    /// The review cycle, step by step.
    Review,
    /// The agent skill and the Stop hook.
    Agent,
    /// The GitHub Actions check.
    Ci,
}

#[derive(Debug, Parser)]
#[command(name = "memoria", version, about = "Keep a project's documented mental model connected to its code.", long_about = None)]
pub struct Cli {
    /// Project root. Must be the Git worktree root. Defaults to discovery from the current directory.
    #[arg(long, global = true, value_name = "DIRECTORY")]
    pub root: Option<String>,
    /// Output format.
    #[arg(long, global = true, value_enum, default_value_t = Format::Human)]
    pub format: Format,
    /// Also report advisory hints, and print progress notes.
    #[arg(long, global = true)]
    pub verbose: bool,
    /// Color human output on a terminal (auto), always, or never. NO_COLOR turns auto off. JSON is never colored.
    #[arg(long, global = true, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Start here: what Memoria is, where this project stands, and the next step.
    Onboard {
        /// Go deeper into one topic.
        #[arg(value_enum)]
        topic: Option<OnboardTopic>,
    },
    /// Print a shell completion script without project discovery or installation.
    Completions { shell: CompletionShell },
    /// Explain why one document is current, pending, or waiting, with verified local Git evidence.
    Explain {
        /// Project-relative document path: a README.md or an opted-in Markdown file.
        #[arg(value_name = "DOCUMENT")]
        document: String,
        #[arg(long)]
        full: bool,
    },
    /// Read exact sections from a saved full export without project discovery.
    Packet {
        #[command(subcommand)]
        command: PacketCommand,
    },
    /// Validate root setup inputs, or create missing configuration and state with --apply.
    Init {
        /// Create the missing memoria.toml and memoria.lock files.
        #[arg(long)]
        apply: bool,
    },
    /// Show coverage, input size, and review state.
    Status {
        /// Explain why one project-relative path is selected or excluded, and which documents cover it.
        #[arg(long, value_name = "PATH")]
        explain: Option<String>,
        /// Emit bounded counts only. Cannot be combined with --explain.
        #[arg(long)]
        summary: bool,
    },
    /// Show the guidance for one document, or list documents whose guidance changed since review.
    Guidance {
        /// Project-relative document path. Defaults to the root README.
        #[arg(value_name = "DOCUMENT")]
        document: Option<String>,
        /// List the reviewed documents whose guidance changed since their review. Records nothing.
        #[arg(long, conflicts_with = "document")]
        changed: bool,
    },
    /// Inspect, compare, or merge committed state.
    #[command(after_help = format!(
        "Resolve a conflict in memoria.lock: {}",
        super::onboard::docs("state.md#recover-from-a-merge-conflict")
    ))]
    State {
        #[command(subcommand)]
        command: StateCommand,
    },
    /// Check structure, configuration, markers, and link hints.
    Lint,
    /// Show the ordered review plan, or the review requirements for one document.
    Review {
        /// Project-relative document path for one document's review requirements.
        #[arg(value_name = "DOCUMENT")]
        document: Option<String>,
        /// Raw input budget in bytes for the reviewed inputs (default 8 MiB, at most 32 MiB).
        #[arg(long, value_name = "BYTES")]
        max_bytes: Option<u64>,
        /// Export the complete content packet instead of the default manifest.
        #[arg(long)]
        full: bool,
        /// Save the JSON artifact into DIR, a directory outside the Git worktree. A missing DIR is created.
        #[arg(long, value_name = "DIR")]
        save: Option<String>,
        /// Add tokens, digests, and per-input sizes and hashes to the human view.
        #[arg(long)]
        details: bool,
    },
    /// Refresh declared import blocks only.
    Render {
        /// Project-relative document path. Defaults to every document.
        #[arg(value_name = "DOCUMENT")]
        document: Option<String>,
        /// Show planned changes without writing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Record a review result against the exact reviewed snapshot.
    Ack(AckArgs),
    /// Mark one document, a subtree, or the whole project for semantic review.
    Invalidate {
        /// `all`, `doc:<DOCUMENT>`, or `subtree:<directory>`.
        scope: String,
        /// Why the documentation needs review (at least three words).
        #[arg(long, value_name = "TEXT")]
        reason: String,
    },
    /// Run read-only validation for CI.
    Check,
    /// Show document scopes, handoffs, imports, navigation, and status.
    Graph,
    /// Install or remove the managed Memoria skill and hooks for an agent.
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// Manage the agent skill, the agent hook, and the GitHub workflow.
    Integrations {
        #[command(subcommand)]
        command: IntegrationsCommand,
    },
}

/// The skill lifecycle, without the hook level that `agent` nests inside it.
///
/// Hook operations have their own umbrella branch, so there is no
/// `integrations skill hook` path and no `integrations agent` level.
#[derive(Debug, Subcommand)]
pub enum SkillCommand {
    /// Install the managed skill package.
    Install(AgentArgs),
    /// Report the installed package without changing it.
    Status(AgentArgs),
    /// Replace an older managed package with the embedded one.
    Upgrade(AgentArgs),
    /// Remove the managed skill package and restore replaced content when safe.
    Uninstall(AgentArgs),
}

impl SkillCommand {
    /// The established `agent ...` request this spelling normalizes onto.
    pub fn into_agent(self) -> AgentCommand {
        match self {
            SkillCommand::Install(args) => AgentCommand::Install(args),
            SkillCommand::Status(args) => AgentCommand::Status(args),
            SkillCommand::Upgrade(args) => AgentCommand::Upgrade(args),
            SkillCommand::Uninstall(args) => AgentCommand::Uninstall(args),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            SkillCommand::Install(_) => "agent install",
            SkillCommand::Status(_) => "agent status",
            SkillCommand::Upgrade(_) => "agent upgrade",
            SkillCommand::Uninstall(_) => "agent uninstall",
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum IntegrationsCommand {
    /// Install or remove the managed Memoria skill package for an agent.
    Skill {
        #[command(subcommand)]
        command: SkillCommand,
    },
    /// Install, inspect, or remove the project-level agent Stop hook.
    Hook {
        #[command(subcommand)]
        command: HookCommand,
    },
    /// Create and maintain the consumer GitHub Actions workflow.
    ///
    /// The workflow calls the first-party setup Action, which installs a
    /// verified prebuilt Memoria executable on the runner. This command never
    /// downloads a binary, and the Action never changes a project.
    Github {
        #[command(subcommand)]
        command: GithubCommand,
    },
}

#[derive(Debug, Args)]
pub struct GithubArgs {
    /// Workflow file. One direct .yml or .yaml child of .github/workflows.
    #[arg(long, value_name = "FILE")]
    pub path: Option<String>,
    /// Exact stable Memoria version the workflow installs, 0.7.0 or later.
    #[arg(long, value_name = "VERSION")]
    pub version: Option<String>,
    /// Action code reference: a full 40-character commit SHA or an exact vX.Y.Z tag.
    #[arg(long, value_name = "REF")]
    pub action_ref: Option<String>,
    /// Runner label: ubuntu-24.04, ubuntu-latest, or ubuntu-24.04-arm.
    #[arg(long, value_name = "LABEL")]
    pub runner: Option<String>,
    /// Perform the change. Without it the command previews and writes nothing.
    #[arg(long)]
    pub apply: bool,
    /// Show the same preview explicitly. Cannot be combined with --apply.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub struct GithubRemovalArgs {
    /// Workflow file. One direct .yml or .yaml child of .github/workflows.
    #[arg(long, value_name = "FILE")]
    pub path: Option<String>,
    /// Perform the change. Without it the command previews and writes nothing.
    #[arg(long)]
    pub apply: bool,
    /// Show the same preview explicitly. Cannot be combined with --apply.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Subcommand)]
pub enum GithubCommand {
    /// Preview or create the managed workflow and its ownership record.
    Install(GithubArgs),
    /// Report the managed workflow without changing it.
    Status {
        /// Workflow file. One direct .yml or .yaml child of .github/workflows.
        #[arg(long, value_name = "FILE")]
        path: Option<String>,
    },
    /// Preview or apply new versions for the managed workflow.
    Upgrade(GithubArgs),
    /// Preview or remove the managed workflow and its ownership record.
    Uninstall(GithubRemovalArgs),
}

#[derive(Debug, Subcommand)]
pub enum PacketCommand {
    /// Produce a non-canonical reading view of a validated saved full export.
    View {
        packet: String,
        #[arg(long, default_value = "summary", conflicts_with = "file")]
        section: String,
        #[arg(long)]
        file: Option<String>,
        /// Opt into P1 preparation; this does not certify the prior review.
        #[arg(long)]
        trust_prior_review: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum StateCommand {
    /// Compare two explicit lock snapshots. Read-only; does not establish freshness.
    Diff { before: String, after: String },
    /// Decode and print committed state. Read-only.
    Inspect {
        /// Explicit state file, resolved from the current directory.
        /// Works outside a Git worktree and needs no configuration.
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
    },
    /// Merge three lock versions for Git and write the result to OURS. Git runs this command.
    MergeDriver {
        /// The common ancestor (`%O`). An empty file means there is none.
        base: String,
        /// This branch's version (`%A`). Replaced only after a complete merge.
        ours: String,
        /// The other branch's version (`%B`).
        theirs: String,
    },
}

#[derive(Debug, Args)]
pub struct AckArgs {
    /// Project-relative document path.
    #[arg(value_name = "DOCUMENT")]
    pub document: String,
    /// The token that `memoria review <DOCUMENT>` printed. With --packet, the token that artifact must carry.
    #[arg(long, value_name = "TOKEN", required_unless_present_any = ["cover", "packet"])]
    pub token: Option<String>,
    /// Instead of a token: the saved artifact from `memoria review <DOCUMENT> --save <DIR>` or
    /// from `--format json` output, or `-` for stdin.
    #[arg(long, value_name = "FILE|-")]
    pub packet: Option<String>,
    /// Who reviewed (1–128 characters). Overrides the opt-in MEMORIA_REVIEWER environment default.
    #[arg(long, value_name = "NAME")]
    pub reviewer: Option<String>,
    /// `updated` or `no-update`. Usually unnecessary: Memoria compares the document with its last
    /// review. State it when only a rendered import changed, or for a first review without an edit.
    #[arg(long, value_name = "RESULT")]
    pub result: Option<String>,
    /// Why this document is correct for this snapshot. After trim: 12–1000 Unicode characters,
    /// at least three words; CR/LF allowed, tabs and other controls forbidden. Generic notes are rejected.
    #[arg(long, value_name = "TEXT", required_unless_present = "cover")]
    pub note: Option<String>,
    /// Finish the history check of the stored review: verify every reviewed input at HEAD and
    /// record HEAD as its base commit. Changes nothing else in the review.
    #[arg(long, conflicts_with_all = ["packet", "token", "reviewer", "result", "note"])]
    pub cover: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Target {
    Codex,
    Claude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Scope {
    /// Inside the selected Git worktree.
    Local,
    /// The user's home skills directory.
    Global,
}

#[derive(Debug, Args)]
pub struct AgentArgs {
    /// Agent to install for. Detected when exactly one of .agents or .claude exists.
    #[arg(long, value_enum)]
    pub target: Option<Target>,
    /// Installation scope. Global requires an explicit --target.
    #[arg(long, value_enum, default_value_t = Scope::Local)]
    pub scope: Scope,
    /// Custom skills parent directory (requires --target).
    #[arg(long, value_name = "DIRECTORY")]
    pub path: Option<String>,
    /// Show the plan without changing files.
    #[arg(long)]
    pub dry_run: bool,
    /// Replace an existing unmanaged package after a verified backup.
    #[arg(long)]
    pub replace_existing: bool,
}

#[derive(Debug, Subcommand)]
pub enum AgentCommand {
    /// Install the managed skill package.
    Install(AgentArgs),
    /// Report the installed package without changing it.
    Status(AgentArgs),
    /// Replace an older managed package with the embedded one.
    Upgrade(AgentArgs),
    /// Remove the managed skill package and restore replaced content when safe.
    Uninstall(AgentArgs),
    /// Install, inspect, or remove the project-level Stop hook.
    Hook {
        #[command(subcommand)]
        command: HookCommand,
    },
}

#[derive(Debug, Args)]
pub struct HookArgs {
    /// Agent whose native hook configuration to change.
    #[arg(long, value_enum)]
    pub target: Target,
    /// Show the plan without changing files.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Subcommand)]
pub enum HookCommand {
    /// Add one owned Stop hook to the project client configuration.
    Install(HookArgs),
    /// Report the owned Stop hook and its activation state.
    Status {
        /// Agent whose native hook configuration to inspect.
        #[arg(long, value_enum)]
        target: Target,
    },
    /// Remove the owned Stop hook and any container Memoria created.
    Uninstall(HookArgs),
    /// The documented native hook endpoint. Reads event JSON on stdin.
    Run {
        /// Agent that invoked the hook.
        #[arg(long, value_enum)]
        target: Target,
        /// Native hook protocol version.
        #[arg(long, value_name = "VERSION")]
        protocol: u32,
        /// The canonical project root bound at installation.
        #[arg(long, value_name = "DIRECTORY")]
        configuration_root: String,
    },
}

impl Cli {
    /// Rewrite the new skill and hook spellings onto the established
    /// `agent ...` requests.
    ///
    /// Normalization happens once, before every dispatch path: global skill
    /// operations, the native hook endpoint, and ordinary commands all see the
    /// same request they saw before this release. Arguments, defaults, JSON
    /// data, command labels, diagnostic codes, exit behavior and side effects
    /// therefore stay identical for both spellings.
    pub fn normalized(self) -> Cli {
        let command = match self.command {
            Command::Integrations {
                command: IntegrationsCommand::Skill { command },
            } => Command::Agent {
                command: command.into_agent(),
            },
            Command::Integrations {
                command: IntegrationsCommand::Hook { command },
            } => Command::Agent {
                command: AgentCommand::Hook { command },
            },
            other => other,
        };
        Cli { command, ..self }
    }
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            // The new skill and hook spellings normalize onto these labels
            // before dispatch. The arms below keep the mapping total.
            Command::Integrations {
                command: IntegrationsCommand::Skill { command },
            } => command.name(),
            Command::Integrations {
                command: IntegrationsCommand::Hook { command },
            } => match command {
                HookCommand::Install(_) => "agent hook install",
                HookCommand::Status { .. } => "agent hook status",
                HookCommand::Uninstall(_) => "agent hook uninstall",
                HookCommand::Run { .. } => "agent hook run",
            },
            Command::Integrations {
                command: IntegrationsCommand::Github { command },
            } => match command {
                GithubCommand::Install(_) => "integrations github install",
                GithubCommand::Status { .. } => "integrations github status",
                GithubCommand::Upgrade(_) => "integrations github upgrade",
                GithubCommand::Uninstall(_) => "integrations github uninstall",
            },
            Command::Onboard { .. } => "onboard",
            Command::Completions { .. } => "completions",
            Command::Explain { .. } => "explain",
            Command::State {
                command: StateCommand::Diff { .. },
            } => "state diff",
            Command::Init { .. } => "init",
            Command::Status { .. } => "status",
            Command::Lint => "lint",
            Command::Review { .. } => "review",
            Command::Packet { .. } => "packet view",
            Command::Render { .. } => "render",
            Command::Ack(_) => "ack",
            Command::Invalidate { .. } => "invalidate",
            Command::Check => "check",
            Command::Graph => "graph",
            Command::Guidance { .. } => "guidance",
            Command::State {
                command: StateCommand::Inspect { .. },
            } => "state inspect",
            Command::State {
                command: StateCommand::MergeDriver { .. },
            } => "state merge-driver",
            Command::Agent { command } => match command {
                AgentCommand::Install(_) => "agent install",
                AgentCommand::Status(_) => "agent status",
                AgentCommand::Upgrade(_) => "agent upgrade",
                AgentCommand::Uninstall(_) => "agent uninstall",
                AgentCommand::Hook { command } => match command {
                    HookCommand::Install(_) => "agent hook install",
                    HookCommand::Status { .. } => "agent hook status",
                    HookCommand::Uninstall(_) => "agent hook uninstall",
                    HookCommand::Run { .. } => "agent hook run",
                },
            },
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
}

pub fn resolve_reviewer(
    explicit: Option<&str>,
    environment: Option<std::ffi::OsString>,
) -> Result<String, memoria_application::error::AppError> {
    use memoria_application::error::AppError;
    if let Some(label) = explicit {
        return Ok(label.to_string());
    }
    let label = environment
        .map(|value| {
            value.into_string().map_err(|_| {
                AppError::usage("reviewer_invalid", "MEMORIA_REVIEWER must be valid UTF-8")
            })
        })
        .transpose()?;
    label
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            AppError::usage(
                "reviewer_required",
                "Supply --reviewer NAME or set MEMORIA_REVIEWER to an explicit reviewer label.",
            )
        })
}
