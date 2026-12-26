//! Inward-facing ports implemented by infrastructure adapters.

use std::fmt;

use memoria_domain::{DocumentId, Export, Hash64, ReviewState, SourceLocation, Timestamp};

use crate::config::{RootConfig, SidecarConfig};
use crate::packet::FocusedReviewPacket;

/// An adapter failure that keeps operation, path, and source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterError {
    pub operation: String,
    pub path: Option<String>,
    pub message: String,
}

impl AdapterError {
    pub fn new(operation: &str, path: Option<String>, message: impl Into<String>) -> AdapterError {
        AdapterError {
            operation: operation.to_string(),
            path,
            message: message.into(),
        }
    }
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{} failed for {path}: {}", self.operation, self.message),
            None => write!(f, "{} failed: {}", self.operation, self.message),
        }
    }
}

impl std::error::Error for AdapterError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Regular,
    Directory,
    Symlink,
    Other,
    Missing,
}

/// Bounded reads of files inside the project root.
pub trait ProjectFiles {
    /// The kind of the path without following symlinks.
    fn kind(&self, path: &str) -> Result<FileKind, AdapterError>;
    /// Read a regular file completely.
    fn read(&self, path: &str) -> Result<Vec<u8>, AdapterError>;
    /// Whether a directory contains a `.git` entry (nested repository).
    fn has_git_entry(&self, directory: &str) -> bool;
    /// Names of the immediate subdirectories of a root-relative directory,
    /// excluding symlinks, in sorted order.
    fn subdirectories(&self, directory: &str) -> Result<Vec<String>, AdapterError>;
    /// The absolute root path for display.
    fn root_display(&self) -> String;
}

/// Facts from the Git worktree.
pub trait GitRepository {
    /// Tracked paths plus untracked, non-ignored paths, as raw bytes.
    fn eligible_paths(&self) -> Result<Vec<Vec<u8>>, AdapterError>;
    /// The untracked, non-ignored part of [`Self::eligible_paths`].
    fn untracked_paths(&self) -> Result<Vec<Vec<u8>>, AdapterError>;
    /// Paths with unmerged index entries.
    fn unmerged_paths(&self) -> Result<Vec<String>, AdapterError>;
    fn sparse_checkout_enabled(&self) -> Result<bool, AdapterError>;
    fn head_commit(&self) -> Result<Option<String>, AdapterError>;
    fn worktree_dirty(&self) -> Result<bool, AdapterError>;
    /// Bytes of `path` at `commit`, or `None` when unavailable.
    fn read_blob(&self, commit: &str, path: &str) -> Result<Option<Vec<u8>>, AdapterError>;
    /// Bounded raw historical read. No filters, replacement objects, or network fetches.
    fn historical_blob(
        &self,
        commit: &str,
        path: &str,
        limit: u64,
        deadline: std::time::Instant,
    ) -> Result<Option<Vec<u8>>, AdapterError> {
        if std::time::Instant::now() >= deadline {
            return Err(AdapterError::new(
                "history_limit",
                None,
                "Historical deadline exhausted.",
            ));
        }
        let bytes = self.read_blob(commit, path)?;
        if bytes.as_ref().is_some_and(|b| b.len() as u64 > limit) {
            return Err(AdapterError::new(
                "history_limit",
                None,
                "Historical byte budget exhausted.",
            ));
        }
        Ok(bytes)
    }
    /// Local HEAD ancestry only. The caller requests one extra item to detect exhaustion.
    fn recent_commits(
        &self,
        _limit: usize,
        _deadline: std::time::Instant,
    ) -> Result<Vec<String>, AdapterError> {
        Ok(vec![])
    }
    /// Why Git ignores a path, when it does. Reporting only: this answer
    /// includes host rules and never enters deterministic policy.
    fn explain_ignore(&self, path: &str) -> Result<Option<String>, AdapterError>;
    /// The absolute per-worktree Git metadata directory. Linked worktrees
    /// have their own. This is the containment boundary for every private
    /// path Memoria creates.
    fn git_dir(&self) -> Result<String, AdapterError>;
    /// The worktree-private path for `relative` under Git metadata.
    ///
    /// The path is built from [`GitRepository::git_dir`] rather than from
    /// `git rev-parse --git-path`, which resolves symlinked components and
    /// would hand back a location outside the metadata directory.
    fn private_path(&self, relative: &str) -> Result<String, AdapterError>;
    /// The absolute main-checkout worktree root of this repository family.
    /// A linked worktree resolves to the checkout that owns the common
    /// Git directory.
    fn main_worktree(&self) -> Result<String, AdapterError>;
}

/// One repository ignore source: a project-relative `.gitignore` path and
/// its exact bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoreScope {
    /// Project-relative path, for example `.gitignore` or `src/.gitignore`.
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Repository-only ignore matching for the deterministic policy inventory.
///
/// This port answers with repository rule bytes alone. It reads no host
/// configuration, no `core.excludesFile`, no XDG fallback, and no
/// `.git/info/exclude`, so an irrelevant host rule cannot hide a nested
/// `.gitignore` and change a project's policy hash.
pub trait RepositoryIgnoreMatcher {
    /// The subset of `directories` that `scopes` exclude as directories.
    /// Paths are project-relative without a trailing slash. The adapter
    /// performs no filesystem or Git access.
    fn ignored_directories(
        &self,
        scopes: &[IgnoreScope],
        directories: &[String],
    ) -> Result<Vec<String>, AdapterError>;
}

/// Strict configuration parsing.
pub trait ConfigurationReader {
    fn parse_root(&self, bytes: &[u8]) -> Result<RootConfig, String>;
    fn parse_sidecar(&self, bytes: &[u8])
    -> Result<SidecarConfig, crate::config::SidecarRejection>;
}

/// A parsed import marker before reference resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedImport {
    pub source_text: String,
    pub body: memoria_domain::ByteRange,
    pub location: SourceLocation,
}

/// A Markdown problem with a location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownIssue {
    pub code: &'static str,
    pub message: String,
    pub location: Option<SourceLocation>,
}

/// One normal Markdown link outside code, before resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLink {
    /// The destination exactly as authored.
    pub destination: String,
    /// Where the link starts.
    pub location: SourceLocation,
}

/// One advisory section mapping exactly as authored.
///
/// The parser validates only the grammar. Resolving `files` against the
/// document's directory, and checking selection and scope, belong to the
/// application, which knows the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSection {
    /// The `id` attribute, before identifier validation.
    pub id: String,
    /// The `files` rules in authored order, each already parsed as a literal
    /// path, a pattern, or a `!` exclusion. Empty for a guide-only section.
    pub files: memoria_domain::SectionFiles,
    /// The `guidance` token exactly as authored, already checked against the
    /// guide path grammar.
    pub guidance: Option<String>,
    /// Text of the first heading in the body. A hint, never an identity.
    pub heading: String,
    /// Authored body, excluding both marker lines.
    pub body: memoria_domain::ByteRange,
    /// 1-based inclusive body line range, excluding both marker lines.
    pub first_line: usize,
    pub last_line: usize,
    /// Location of the opening marker.
    pub location: SourceLocation,
}

/// One section guide reference exactly as authored.
///
/// A reference is kept whenever its `guidance` token parsed, even when the
/// section's `id` or `files` are invalid: the guide still applies to the
/// document while the section's advice is withdrawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGuide {
    /// The `guidance` token, already checked against the guide path grammar.
    pub token: String,
    /// The section's `id` attribute as authored. Empty when it was unreadable.
    pub section: String,
    /// The section's first heading text. Empty when the body was unusable.
    pub heading: String,
    /// 1-based inclusive body line range, or the marker line when the
    /// section never closed properly.
    pub first_line: usize,
    pub last_line: usize,
    /// Location of the opening marker.
    pub location: SourceLocation,
}

/// Declarations and links found in a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedDocument {
    pub exports: Vec<Export>,
    pub imports: Vec<ParsedImport>,
    /// Advisory section mappings, in authored order. Empty when the README
    /// authored none or when `section_issues` is not empty.
    pub sections: Vec<ParsedSection>,
    /// Normal link destinations outside code, in authored order.
    pub links: Vec<ParsedLink>,
    /// Validation issues. Errors make the document invalid.
    pub issues: Vec<MarkdownIssue>,
    /// Section problems. These are advisory: they never make a document
    /// structurally invalid, they only withdraw its focused-review advice.
    pub section_issues: Vec<MarkdownIssue>,
    /// Every section guide reference whose token parsed, in authored order.
    /// Unlike `sections`, these survive a section problem.
    pub guides: Vec<ParsedGuide>,
}

/// Structural marker codes that still opt a Markdown file in: a malformed
/// marker never drops the obligation to review the file.
pub const OPT_IN_ISSUE_CODES: [&str; 7] = [
    "marker_malformed",
    "marker_nested",
    "marker_mismatch",
    "marker_unclosed",
    "export_invalid",
    "export_duplicate",
    "section_guidance_invalid",
];

impl ParsedDocument {
    /// Whether the parse found a recognized Memoria marker outside code: an
    /// export, an import, a section, a structural marker error, or a section
    /// problem. Links never count.
    pub fn has_markers(&self) -> bool {
        !self.exports.is_empty()
            || !self.imports.is_empty()
            || !self.sections.is_empty()
            || !self.section_issues.is_empty()
            || !self.guides.is_empty()
            || self
                .issues
                .iter()
                .any(|issue| OPT_IN_ISSUE_CODES.contains(&issue.code))
    }

    /// The first line that carries a recognized marker, if any.
    pub fn first_marker_line(&self) -> Option<usize> {
        let exports = self.exports.iter().map(|e| e.location.line);
        let imports = self.imports.iter().map(|i| i.location.line);
        let sections = self.sections.iter().map(|s| s.location.line);
        let guides = self.guides.iter().map(|g| g.location.line);
        let issues = self
            .issues
            .iter()
            .filter(|issue| OPT_IN_ISSUE_CODES.contains(&issue.code))
            .chain(self.section_issues.iter())
            .filter_map(|issue| issue.location.map(|l| l.line));
        exports
            .chain(imports)
            .chain(sections)
            .chain(guides)
            .chain(issues)
            .min()
    }
}

/// Markdown parsing with exact byte offsets.
pub trait MarkdownCodec {
    fn parse(&self, document: &DocumentId, bytes: &[u8]) -> ParsedDocument;

    /// Every inline code span, with its line, in authored order. Only `lint`
    /// reads it, so ordinary commands never pay for a second parse.
    fn code_spans(&self, _bytes: &[u8]) -> Vec<(String, usize)> {
        Vec::new()
    }

    /// Whether a Markdown candidate opts in: valid UTF-8 with at least one
    /// recognized marker outside code. Returns the first marker line.
    fn recognizes_markers(&self, document: &DocumentId, bytes: &[u8]) -> Option<usize> {
        let text = std::str::from_utf8(bytes).ok()?;
        if !text.contains("memoria:") {
            return None;
        }
        let parsed = self.parse(document, bytes);
        if parsed.has_markers() {
            Some(parsed.first_marker_line().unwrap_or(1))
        } else {
            None
        }
    }
}

/// Streaming hash accumulator.
pub trait HashStream {
    fn update(&mut self, bytes: &[u8]);
    fn finish(self: Box<Self>) -> Hash64;
}

/// XXH3-64 with the default secret and seed zero.
pub trait FingerprintHasher {
    fn hash(&self, bytes: &[u8]) -> Hash64;
    fn stream(&self) -> Box<dyn HashStream>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedState {
    pub bytes: Vec<u8>,
    pub state: ReviewState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateFailure {
    /// The file is unreadable or the directory is inaccessible.
    Io(AdapterError),
    /// The file exists but is malformed, truncated, or fails its checksum.
    Corrupt(String),
    /// The stored bytes differ from the expected bytes.
    Conflict,
    /// Only the version 1 `.memoria/state.json` exists. The release has one
    /// clean cutover and no automatic migration.
    Legacy(String),
    /// Both the legacy state file and `memoria.lock` exist.
    Ambiguous(String),
    /// A read, payload, or expansion limit would be exceeded.
    LimitExceeded(String),
    /// The format version is outside this release's support.
    UnsupportedSchema(String),
    /// The codec identifier is outside this release's support.
    UnsupportedCodec(String),
    /// Inspection was asked for a file that does not exist.
    Missing(String),
}

impl StateFailure {
    /// The stable diagnostic code for this failure.
    pub fn code(&self) -> &'static str {
        match self {
            StateFailure::Io(_) => "state_unreadable",
            StateFailure::Corrupt(_) => "state_corrupt",
            StateFailure::Conflict => "state_conflict",
            StateFailure::Legacy(_) => "state_legacy",
            StateFailure::Ambiguous(_) => "state_ambiguous",
            StateFailure::LimitExceeded(_) => "state_limit_exceeded",
            StateFailure::UnsupportedSchema(_) => "state_unsupported_schema",
            StateFailure::UnsupportedCodec(_) => "state_unsupported_codec",
            StateFailure::Missing(_) => "state_missing",
        }
    }

    pub fn message(&self) -> String {
        match self {
            StateFailure::Io(err) => err.to_string(),
            StateFailure::Conflict => "state changed while loading".to_string(),
            StateFailure::Corrupt(m)
            | StateFailure::Legacy(m)
            | StateFailure::Ambiguous(m)
            | StateFailure::LimitExceeded(m)
            | StateFailure::UnsupportedSchema(m)
            | StateFailure::UnsupportedCodec(m)
            | StateFailure::Missing(m) => m.clone(),
        }
    }
}

/// Versioned state persistence with compare-and-swap.
pub trait StateStore {
    /// Load state; `None` when the file does not exist.
    fn load(&self) -> Result<Option<LoadedState>, StateFailure>;
    /// Encode state canonically without writing it.
    fn encode(&self, state: &ReviewState) -> Result<Vec<u8>, StateFailure>;
    /// Write state atomically when the stored bytes equal `expected`
    /// (`None` means the file must not exist). Returns the written bytes.
    fn save(&self, state: &ReviewState, expected: Option<&[u8]>) -> Result<Vec<u8>, StateFailure>;
}

/// Framing facts and typed state from one read-only inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedState {
    /// Original bounded frame, for exact file-to-file byte comparison only.
    pub encoded: Vec<u8>,
    /// The inspected path, as the caller named or the project resolved it.
    pub path: String,
    pub file_bytes: u64,
    pub payload_bytes: u64,
    pub format_version: u64,
    /// `raw` or `zstd-v1`.
    pub codec: &'static str,
    /// The XXH3-128 frame checksum, 32 lowercase hexadecimal characters.
    pub checksum: String,
    pub state: ReviewState,
    /// Guidance digest recorded with each review, by document path.
    pub guidance: Vec<(String, String)>,
}

/// Bounded, read-only decoding of a committed state artifact.
pub trait StateInspector {
    /// Inspect `memoria.lock` in the selected project.
    fn inspect_project(&self) -> Result<InspectedState, StateFailure>;
    /// Inspect an explicit path resolved against the invocation directory.
    /// This mode works outside Git and needs no configuration.
    fn inspect_file(&self, path: &str) -> Result<InspectedState, StateFailure>;
}

/// The state files that Git hands to a merge driver. Paths resolve against
/// the invocation directory, and no project is selected.
pub trait MergeFiles {
    /// Decode one version. `None` is an empty file: Git writes one for the
    /// ancestor when the two branches have no common version.
    fn read(&self, path: &str) -> Result<Option<ReviewState>, StateFailure>;
    /// Replace one version atomically with the canonical encoding of `state`.
    /// Every failure before the replacement leaves the file unchanged.
    fn replace(&self, path: &str, state: &ReviewState) -> Result<(), StateFailure>;
}

pub trait Clock {
    fn now(&self) -> Timestamp;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockFailure {
    Busy,
    Io(AdapterError),
}

/// Held while a mutation runs. Dropping releases the lock.
pub trait WriteGuard {}

/// Exclusive advisory lock for project mutations.
pub trait WriteCoordinator {
    fn lock(&self) -> Result<Box<dyn WriteGuard + '_>, LockFailure>;
}

/// Durable, compare-then-replace file writes inside the project.
pub trait AtomicWriter {
    /// Replace `path` when its current bytes equal `expected`.
    fn replace(&self, path: &str, expected: &[u8], new: &[u8]) -> Result<(), AdapterError>;
    /// Create `path` only when it does not exist.
    fn create_new(&self, path: &str, bytes: &[u8]) -> Result<(), AdapterError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketSource {
    File(String),
    Stdin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketFailure {
    /// Transport failure: unreadable file, stdin error.
    Io(AdapterError),
    /// Schema, integrity, or limit failure with a stable code.
    Invalid { code: &'static str, message: String },
}

/// Bounded packet transport.
pub trait PacketInput {
    fn read(&self, source: &PacketSource) -> Result<Vec<u8>, PacketFailure>;
}

/// Strict envelope encoding and decoding for review artifacts.
pub trait ReviewPacketCodec {
    /// Encode the successful full-export `review` envelope, computing
    /// `packet_digest`.
    fn encode(
        &self,
        packet: &FocusedReviewPacket,
        diagnostics: &[crate::error::Diagnostic],
    ) -> Result<Vec<u8>, PacketFailure>;
    /// Encode the successful small-manifest `review` envelope, computing
    /// `artifact_digest`.
    fn encode_manifest(
        &self,
        manifest: &crate::review::ReviewManifest,
        diagnostics: &[crate::error::Diagnostic],
    ) -> Result<Vec<u8>, PacketFailure>;
    /// Decode and validate schema, limits, and the artifact digest. Only the
    /// current versions are accepted; an older one is refused with
    /// regeneration instructions.
    fn decode(&self, bytes: &[u8]) -> Result<crate::packet::ReviewArtifact, PacketFailure>;
    /// The complete-envelope record count (every array element across data
    /// and diagnostics) that `encode` would publish for this packet.
    fn complete_record_count(
        &self,
        packet: &FocusedReviewPacket,
        diagnostics: &[crate::error::Diagnostic],
    ) -> u64;
    /// Measure the complete generic envelope (`command`, `ok`, `data`,
    /// `diagnostics`) exactly as the JSON presentation would emit it, so a
    /// refusal can be bounded before any output exists.
    fn envelope_size(
        &self,
        command: &str,
        ok: bool,
        data: &crate::error::Detail,
        diagnostics: &[crate::error::Diagnostic],
    ) -> crate::packet::EnvelopeSize;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTarget {
    Codex,
    Claude,
}

impl AgentTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentTarget::Codex => "codex",
            AgentTarget::Claude => "claude",
        }
    }

    pub fn parse(raw: &str) -> Option<AgentTarget> {
        match raw {
            "codex" => Some(AgentTarget::Codex),
            "claude" => Some(AgentTarget::Claude),
            _ => None,
        }
    }

    /// Project-relative default skills parent.
    pub fn default_parent(self) -> &'static str {
        match self {
            AgentTarget::Codex => ".agents/skills",
            AgentTarget::Claude => ".claude/skills",
        }
    }

    /// Project-relative agent directory used for detection.
    pub fn detection_dir(self) -> &'static str {
        match self {
            AgentTarget::Codex => ".agents",
            AgentTarget::Claude => ".claude",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillOperation {
    Install,
    Status,
    Upgrade,
    Uninstall,
}

impl SkillOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            SkillOperation::Install => "install",
            SkillOperation::Status => "status",
            SkillOperation::Upgrade => "upgrade",
            SkillOperation::Uninstall => "uninstall",
        }
    }
}

/// A file the lifecycle leaves in place, with the reason it stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetainedArtifact {
    pub path: String,
    /// `synchronization_lock`, `user_backup`, or `unknown_content`.
    pub reason: &'static str,
    pub removable_by_uninstall: bool,
}

/// Another package with the same name, found in a different scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlappingPackage {
    /// `local`, `global`, or `legacy`.
    pub scope: String,
    pub destination: String,
    pub state: String,
    /// How the client resolves the overlap.
    pub note: String,
}

/// What one lifecycle operation would do, or what `status` observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillPlan {
    pub operation: SkillOperation,
    pub target: AgentTarget,
    pub scope: AgentScope,
    /// Absolute destination package directory.
    pub destination: String,
    /// `absent`, `current`, `outdated`, `modified`, `unmanaged`, or
    /// `conflict`.
    pub state: String,
    /// The installed package version, when a record exists.
    pub package_version: Option<String>,
    /// The version this executable would install.
    pub embedded_version: String,
    /// Absolute backup directory used or restored, when any.
    pub backup: Option<String>,
    /// Files created or replaced, relative to the destination.
    pub writes: Vec<String>,
    /// Files removed, relative to the destination.
    pub removals: Vec<String>,
    /// Files replaced whose previous content is backed up.
    pub replaced: Vec<String>,
    /// Managed files whose bytes changed after installation.
    pub modified_paths: Vec<String>,
    /// Files inside the package that no record lists.
    pub unknown_paths: Vec<String>,
    /// Files the operation deliberately leaves in place.
    pub retained_artifacts: Vec<RetainedArtifact>,
    /// Same-name packages discovered in other scopes.
    pub overlapping: Vec<OverlappingPackage>,
    /// Nothing needs to change.
    pub no_change: bool,
    /// An interrupted transaction must be recovered first.
    pub recovery_needed: bool,
    /// Human-readable status of the existing destination.
    pub existing: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillFailure {
    /// User edits or unknown files prevent a safe change.
    Conflict {
        message: String,
        paths: Vec<String>,
    },
    Io(AdapterError),
    /// `upgrade` or an explicit removal found no managed package.
    NotInstalled(String),
    /// `install` found an older managed package. Upgrading is explicit.
    UpgradeRequired(String),
    /// `install` found unmanaged content and no `--replace-existing`.
    ReplacementRequired(String),
}

/// One lifecycle request against a resolved destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRequest {
    pub operation: SkillOperation,
    pub target: AgentTarget,
    pub scope: AgentScope,
    /// Absolute skills parent directory. The package sits inside it.
    pub parent: String,
    /// Permit replacing an unmanaged package after a verified backup.
    pub replace_existing: bool,
    /// Other absolute parents to report as overlapping installations,
    /// as `(scope label, absolute parent)`.
    pub other_parents: Vec<(String, String)>,
}

/// Managed skill package transactions.
pub trait SkillPackageStore {
    /// Whether the project-relative directory exists.
    fn directory_exists(&self, relative: &str) -> bool;
    /// Whether the project-relative directory holds a package with a valid
    /// Memoria installation record.
    fn is_managed_package(&self, relative: &str) -> bool;
    /// Inspect the destination and describe what the operation would do.
    /// This never writes and never creates a directory or lock.
    fn plan(&self, request: &SkillRequest) -> Result<SkillPlan, SkillFailure>;
    /// Apply a plan that `plan` produced for the same request.
    fn apply(&self, request: &SkillRequest, plan: &SkillPlan) -> Result<(), SkillFailure>;
}

/// Where a managed skill package is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentScope {
    Local,
    Global,
}

impl AgentScope {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentScope::Local => "local",
            AgentScope::Global => "global",
        }
    }
}

/// A destination that cannot be resolved, with an actionable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationError {
    pub code: &'static str,
    pub message: String,
}

/// Absolute skill destinations for one target and scope.
pub trait AgentLocations {
    /// The absolute skills parent directory.
    fn skills_parent(
        &self,
        target: AgentTarget,
        scope: AgentScope,
    ) -> Result<String, LocationError>;
    /// A recognized legacy user location, for reporting only.
    fn legacy_parent(&self, target: AgentTarget) -> Option<String>;
    /// Resolve an explicit `--path` for the selected scope.
    fn resolve_custom(&self, raw: &str, scope: AgentScope) -> Result<String, LocationError>;
    /// The selected worktree root, when the command runs inside one.
    fn worktree_root(&self) -> Option<String>;
}

/// A native `Stop` hook that Memoria owns in a client configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookPlan {
    pub target: AgentTarget,
    /// Absolute configuration file that receives the owned group.
    pub configuration: String,
    /// Absolute ownership record path.
    pub record: String,
    /// `absent`, `installed`, `modified`, `unmanaged`, `ambiguous`, or
    /// `conflict`.
    pub state: String,
    /// Every planned write, removal, and retained artifact.
    pub writes: Vec<String>,
    pub removals: Vec<String>,
    pub no_change: bool,
    pub recovery_needed: bool,
    /// `requires-client-review` until the client itself approves the hook.
    pub activation: String,
    /// The exact shell command the owned handler runs.
    pub command: String,
    /// A digest of the client configuration's bytes when the plan was made.
    /// Application compares it again before it writes, so a concurrent edit
    /// is a conflict rather than a silent overwrite. `None` means the file
    /// did not exist.
    pub expected_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookFailure {
    Conflict { code: &'static str, message: String },
    Unsupported { code: &'static str, message: String },
    Io(AdapterError),
}

/// Reversible, project-level native hook configuration.
pub trait HookStore {
    fn plan_install(&self, target: AgentTarget) -> Result<HookPlan, HookFailure>;
    fn apply_install(&self, plan: &HookPlan) -> Result<(), HookFailure>;
    fn status(&self, target: AgentTarget) -> Result<HookPlan, HookFailure>;
    fn plan_uninstall(&self, target: AgentTarget) -> Result<HookPlan, HookFailure>;
    fn apply_uninstall(&self, plan: &HookPlan) -> Result<(), HookFailure>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowOperation {
    Install,
    Status,
    Upgrade,
    Uninstall,
}

impl WorkflowOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowOperation::Install => "install",
            WorkflowOperation::Status => "status",
            WorkflowOperation::Upgrade => "upgrade",
            WorkflowOperation::Uninstall => "uninstall",
        }
    }
}

/// One resolved request against the managed consumer workflow.
///
/// The application resolves and validates every field before the adapter sees
/// it. `apply` is false for a preview, which never writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowRequest {
    pub operation: WorkflowOperation,
    /// Project-relative workflow path, one direct child of `.github/workflows`.
    pub path: String,
    /// The Memoria version the generated workflow installs.
    pub version: Option<String>,
    /// The Action code reference the generated workflow uses.
    pub action_ref: Option<String>,
    /// The runner label the generated job requests.
    pub runner: Option<String>,
    pub apply: bool,
}

/// What one workflow operation would do, or what `status` observed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkflowPlan {
    /// Project-relative workflow path.
    pub path: String,
    /// Project-relative portable ownership record path.
    pub record_path: String,
    /// `absent`, `current`, `outdated`, `modified`, `unmanaged`, or `conflict`.
    pub state: String,
    /// The installed binary version, when a valid record exists.
    pub installed_version: Option<String>,
    pub installed_action_ref: Option<String>,
    pub installed_runner: Option<String>,
    pub installed_template: Option<u64>,
    /// The Memoria version that the workflow file itself installs. The same
    /// as `installed_version`, except after a manual edit that removed the
    /// recorded value: then only a reader of the file can tell.
    pub ci_version: Option<String>,
    /// The values the proposed plan would record.
    pub desired_version: String,
    pub desired_action_ref: String,
    pub desired_runner: String,
    pub desired_template: u64,
    /// The exact proposed workflow bytes, for install and upgrade.
    pub rendered: Option<String>,
    pub writes: Vec<String>,
    pub removals: Vec<String>,
    pub no_change: bool,
    /// An interrupted transaction must be inspected before another mutation.
    pub recovery_needed: bool,
    /// Files this operation deliberately leaves in place.
    pub retained_artifacts: Vec<RetainedArtifact>,
    /// Other workflow filenames that already exist beside the destination.
    pub siblings: Vec<String>,
    /// Facts the preview must show, such as a preserved commit pin.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowFailure {
    /// Ownership, modification, or validation prevents a safe change.
    Conflict {
        code: &'static str,
        message: String,
        paths: Vec<String>,
    },
    /// The request itself is invalid.
    Usage {
        code: &'static str,
        message: String,
    },
    /// `upgrade` or `status` found no managed workflow where one is required.
    NotInstalled(String),
    /// `install` found an older managed workflow. Upgrading is explicit.
    UpgradeRequired(String),
    Io(AdapterError),
}

/// The managed consumer workflow file and its portable ownership record.
///
/// The adapter owns one deterministic template. It never merges YAML, never
/// adopts a file without a valid record, and never replaces a modified file.
pub trait WorkflowStore {
    /// The project-relative default destination.
    fn default_path(&self) -> &'static str;
    /// Inspect the destination and describe the operation. This never writes.
    fn plan(&self, request: &WorkflowRequest) -> Result<WorkflowPlan, WorkflowFailure>;
    /// Apply a plan that `plan` produced for the same request. The adapter
    /// recomputes the plan from current bytes before it writes anything.
    fn apply(
        &self,
        request: &WorkflowRequest,
        plan: &WorkflowPlan,
    ) -> Result<WorkflowPlan, WorkflowFailure>;
}

/// The result of one bounded child process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundedOutput {
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    /// The deadline elapsed before the child finished.
    pub timed_out: bool,
    /// The child produced more stdout than the caller allowed.
    pub output_truncated: bool,
}

/// Run this executable's own bounded status inspection without a shell.
pub trait BoundedStatusProcess {
    /// Invoke `memoria --root <root> status --summary --format json` with a
    /// deadline in milliseconds and a stdout byte limit.
    fn run_summary(
        &self,
        root: &str,
        deadline_ms: u64,
        stdout_limit: u64,
    ) -> Result<BoundedOutput, AdapterError>;
}

/// Progress messages shown before writes.
pub trait Progress {
    fn note(&self, message: &str);
}

/// Every port a use case can need.
/// Why a saved review artifact could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveFailure {
    /// A file with the name already exists; nothing was written.
    Exists,
    /// The write failed after or before creation. `leftover` names a created
    /// file that could not be removed again.
    Io {
        error: AdapterError,
        leftover: Option<String>,
    },
}

/// Saved review artifacts outside the project.
///
/// The store never writes into the project: the use case refuses any
/// destination inside the Git worktree before it calls `create_new`. The
/// containment check guards against accidental self-invalidation; it is not
/// a security boundary against a local user who can already write the
/// project.
pub trait ArtifactStore {
    /// The canonical absolute path that `path` has, or would have once it
    /// is created, as a directory. It resolves against the invocation
    /// directory and writes nothing. `None` when a directory cannot be
    /// there: a file or a dangling symlink is in the way, or `..` follows a
    /// folder that does not exist.
    fn canonical_directory(&self, path: &str) -> Result<Option<String>, AdapterError>;
    /// Create `directory` and its missing parents with mode 0700, and
    /// return its canonical path. An existing directory keeps its mode.
    fn create_directory(&self, directory: &str) -> Result<String, AdapterError>;
    /// The canonical absolute Git worktree root.
    fn worktree_root(&self) -> Result<String, AdapterError>;
    /// Create `directory/name` exclusively with mode 0600, without following
    /// a symlink at the final name, write `bytes`, sync, and close. Returns
    /// the absolute path. On a failure after creation the file is removed.
    fn create_new(&self, directory: &str, name: &str, bytes: &[u8]) -> Result<String, SaveFailure>;
}

pub struct Services<'a> {
    pub files: &'a dyn ProjectFiles,
    pub git: &'a dyn GitRepository,
    pub ignore: &'a dyn RepositoryIgnoreMatcher,
    pub config: &'a dyn ConfigurationReader,
    pub markdown: &'a dyn MarkdownCodec,
    pub hasher: &'a dyn FingerprintHasher,
    pub state: &'a dyn StateStore,
    pub inspector: &'a dyn StateInspector,
    pub clock: &'a dyn Clock,
    pub locks: &'a dyn WriteCoordinator,
    pub writer: &'a dyn AtomicWriter,
    pub packets: &'a dyn ReviewPacketCodec,
    pub packet_input: &'a dyn PacketInput,
    pub skills: &'a dyn SkillPackageStore,
    pub locations: &'a dyn AgentLocations,
    pub hooks: &'a dyn HookStore,
    pub workflows: &'a dyn WorkflowStore,
    pub artifacts: &'a dyn ArtifactStore,
    pub progress: &'a dyn Progress,
}
