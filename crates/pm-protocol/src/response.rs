//! What the server answers.

use pm_git::{Change, Owner, Repository};
use pm_harness::Discovery;
use serde::{Deserialize, Serialize};

/// How a session stands, as a list of sessions shows it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStanding {
    /// Its agent is not on a turn.
    Idle,
    /// Its agent is on a turn.
    Working,
    /// Its agent is on a turn and waits for the reader to answer something.
    Waiting,
}

/// What the server knows about one session, enough to list it and open it again.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    /// The session's number.
    pub session: u64,
    /// The agent that runs it, by its id.
    pub agent: String,
    /// The folder of the project it belongs to.
    pub repository: String,
    /// The folder its agent works in.
    pub directory: String,
    /// The branch its worktree has, when it was given one of its own.
    pub branch: Option<String>,
    /// The abbreviated commit its worktree has checked out on a detached head.
    #[serde(default)]
    pub head: Option<String>,
    /// The branch its worktree was made from, when it has one of its own.
    pub base: Option<String>,
    /// What it is called.
    pub title: String,
    /// When it last changed, in milliseconds since the epoch.
    pub updated: u64,
    /// The number of its latest event.
    pub last_seq: u64,
    /// Whether the reader closed it: its agent is stopped and it is left out of the lists of what is going on, but it can be opened again.
    #[serde(default)]
    pub closed: bool,
    /// Whether its agent is running now.
    pub running: bool,
    /// The id of the login it runs as, or nothing for the agent's own.
    #[serde(default)]
    pub login: Option<String>,
    /// The submodule its agent works in, from the root of the project, or nothing for the project itself.
    #[serde(default)]
    pub submodule: Option<String>,
    /// Whether it is a chat that belongs to no project: `directory` is a scratch folder the server made for it, and `repository` is empty.
    #[serde(default)]
    pub chat: bool,
    /// The working tree its agent works in, as a canonical path on its server: two sessions with the same one write to the same checkout. Nothing when the server could not resolve it.
    #[serde(default)]
    pub tree: Option<String>,
    /// How it stands. Nothing from a server that predates it.
    #[serde(default)]
    pub standing: Option<SessionStanding>,
}

/// What the server knows about one shell.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalInfo {
    /// The shell's number.
    pub terminal: u64,
    /// The folder it was started in.
    pub directory: String,
    /// How many characters wide its window is.
    pub columns: u16,
    /// How many lines tall its window is.
    pub rows: u16,
    /// The folder of the project the shell is kept with while it is pinned, so that closing its session leaves it running; nothing while it is not pinned.
    #[serde(default)]
    pub pinned: Option<String>,
}

/// The answer to one [`crate::Request`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "response", rename_all = "snake_case")]
pub enum Response {
    /// The request was carried out and has nothing to report.
    Done,
    /// The request could not be carried out, for this reason.
    Failed {
        /// What went wrong.
        message: String,
    },
    /// What an agent said about itself.
    Discovery(Discovery),
    /// How much of its allowance an account has used; nothing when the provider meters none that can be read or does not say.
    Allowance {
        /// What the account has used, when the provider said.
        limits: Option<pm_harness::Allowance>,
    },
    /// What the sessions of the server used over the days asked for.
    UsageReport {
        /// The usage, for each day, each model and each session.
        report: crate::UsageReport,
    },
    /// The files of a folder.
    Files {
        /// Their paths, from the root of the repository.
        paths: Vec<String>,
        /// The folders that hold no tracked file, including ignored folders and the immediate subfolders of expanded ones.
        #[serde(default)]
        folders: Vec<String>,
        /// Which of `paths` and `folders` git ignores, which are listed so the tree can show them dimmed.
        #[serde(default)]
        ignored: Vec<String>,
    },
    /// The branches of a repository.
    Branches {
        /// Their names, the current one first.
        names: Vec<String>,
    },
    /// What the controls over branches and remotes need to know about a repository.
    BranchInfo {
        /// The remotes it has.
        remotes: Vec<String>,
        /// The branches of those remotes, each with its remote's name in front.
        remote_branches: Vec<String>,
        /// The commits the asked branch has that the checked out one has not.
        unmerged: usize,
        /// The commits the asked branch has that the branch it follows, or any remote, has not.
        unpushed: usize,
        /// The other worktree the asked branch is checked out in, when it is.
        elsewhere: Option<String>,
        /// The remote branch the asked branch follows, when it follows one.
        #[serde(default)]
        follows: Option<String>,
    },
    /// The submodules of a repository.
    Submodules {
        /// Where each is, nested ones included, from the root of the repository.
        paths: Vec<String>,
    },
    /// Whether a folder holds a `devcontainer.json`.
    DevContainer {
        /// Whether it does.
        configured: bool,
    },
    /// What the checked out submodules of a repository have checked out.
    SubmoduleHeads {
        /// Each submodule's path from the root and its branch, or `@` and the commit on a detached head.
        heads: Vec<(String, String)>,
        /// Whether the folder is no repository itself but holds repositories side by side, each of which `heads` names first.
        #[serde(default)]
        folder: bool,
    },
    /// The history of a repository.
    Log {
        /// The commits, newest first.
        commits: Vec<pm_git::Commit>,
    },
    /// The stashes of a repository.
    Stashes {
        /// The stashes, newest first.
        stashes: Vec<pm_git::Stash>,
    },
    /// What a file holds.
    File {
        /// Its text, cut short when it was longer than could be shown; nothing when it is not text.
        text: Option<String>,
        /// Whether the text was cut short.
        truncated: bool,
        /// The installed language the file is written in, by folder name, when one is.
        #[serde(default)]
        language: Option<String>,
    },
    /// The bytes a file holds.
    Bytes {
        /// What it holds, cut short when it was longer than can be carried.
        #[serde(with = "crate::bytes")]
        bytes: Vec<u8>,
        /// Whether the bytes were cut short.
        truncated: bool,
    },
    /// Who an agent is signed in as.
    Identity {
        /// Who it is signed in as in its own folder.
        default: Option<String>,
        /// Who it is signed in as under the login in use.
        selected: Option<String>,
    },
    /// A session was started.
    Started {
        /// The session.
        session: u64,
        /// The folder its agent works in.
        directory: String,
        /// The branch its worktree has, when it was given one of its own.
        branch: Option<String>,
        /// The abbreviated commit its worktree has checked out on a detached head.
        #[serde(default)]
        head: Option<String>,
        /// The submodules its worktree could not check out, each as its path and why; the session started without them.
        #[serde(default)]
        skipped: Vec<(String, String)>,
        /// The working tree its agent works in, as a canonical path on the server, or nothing when it could not be resolved.
        #[serde(default)]
        tree: Option<String>,
    },
    /// The projects the reader has added.
    Projects {
        /// Their addresses, oldest first.
        paths: Vec<String>,
        /// Whether they were ever saved; when not, the app has not been set up yet.
        saved: bool,
    },
    /// What the reader chose for each agent's settings.
    Choices {
        /// Each choice as agent, setting and value.
        choices: Vec<(String, String, String)>,
    },
    /// The tool servers the public registry offers for a search.
    ToolListings {
        /// The best match first.
        listings: Vec<crate::ToolListing>,
    },
    /// The tool servers every agent is started with.
    McpServers {
        /// Every server, in the order they are kept.
        servers: Vec<crate::McpServer>,
    },
    /// The customizations an agent is given in a project.
    Library {
        /// The product the agent runs, when it is one the server knows the files of.
        product: Option<crate::library::Product>,
        /// What was found, kind by kind.
        items: Vec<crate::library::Item>,
        /// The keys of what is turned off.
        withheld: Vec<String>,
    },
    /// The tools an agent is given.
    ToolSets {
        /// The product the agent runs, when it is one the server knows the files of.
        product: Option<crate::library::Product>,
        /// Its own tools first, then each tool server's.
        sets: Vec<crate::library::ToolSet>,
        /// The keys of what is turned off.
        withheld: Vec<String>,
    },
    /// What the reader set up for the work the server does on its machine.
    MachineSettings {
        /// The settings, whole.
        settings: crate::MachineSettings,
    },
    /// The newest release on a channel.
    LatestRelease {
        /// Its version, as `0.14.0` or `0.15.0-rc.1`; nothing when none could be found.
        version: Option<String>,
        /// The page it is published on.
        url: String,
        /// What the release is called, when it is given a name.
        #[serde(default)]
        name: Option<String>,
        /// When it was published, as the releases API writes it.
        #[serde(default)]
        published: Option<String>,
        /// The notes of the release, in markdown, as its page shows them; nothing when it has none.
        #[serde(default)]
        body: Option<String>,
        /// The files attached to it.
        #[serde(default)]
        assets: Vec<crate::ReleaseAsset>,
    },
    /// An update was downloaded, checked and unpacked, ready to be installed.
    UpdateStaged {
        /// What is installed from: the program, or the app bundle on macOS, as a path on the server's machine.
        path: String,
    },
    /// The named logins and the one in use for each agent.
    Accounts {
        /// The logins there are.
        logins: Vec<crate::Login>,
        /// The login in use for each agent, as agent and login id.
        in_use: Vec<(String, String)>,
        /// The agents whose default account the reader removed, by id.
        #[serde(default)]
        removed_defaults: Vec<String>,
    },
    /// The sessions the server holds.
    Sessions {
        /// Each one, oldest first.
        sessions: Vec<SessionInfo>,
    },
    /// What a folder holds that differs from the last commit.
    Inspected {
        /// The changed files.
        changes: Vec<Change>,
        /// The commits of the session's own branch, when it has one.
        commits: Option<Vec<String>>,
        /// The branch the folder has checked out, when it is a repository and on one.
        #[serde(default)]
        branch: Option<String>,
        /// The commit the folder is at, abbreviated, when it is a repository with one.
        #[serde(default)]
        head: Option<String>,
        /// What the checked out branch follows and how far apart they are.
        #[serde(default)]
        tracking: pm_git::Tracking,
        /// The merge, rebase or cherry-pick the folder is stopped in, if it is in one.
        #[serde(default)]
        operation: Option<pm_git::Operation>,
        /// Where each repository stands when the folder holds several repositories side by side, and nothing when it is one; `branch`, `head` and `tracking` then sum them up.
        #[serde(default)]
        repositories: Vec<pm_git::Standing>,
    },
    /// Where a folder stands.
    Standing {
        /// The branch the folder has checked out, when it is a repository and on one.
        branch: Option<String>,
        /// The commit the folder is at, abbreviated, when it is a repository with one.
        head: Option<String>,
        /// What the checked out branch follows and how far apart they are.
        tracking: pm_git::Tracking,
        /// The merge, rebase or cherry-pick the folder is stopped in, if it is in one.
        operation: Option<pm_git::Operation>,
        /// Where each repository stands when the folder holds several repositories side by side, and nothing when it is one.
        repositories: Vec<pm_git::Standing>,
        /// Whether the folder is a repository, or holds some, at all.
        repository: bool,
    },
    /// The diffs of the files asked for, those the folder has none of left out.
    Diffs {
        /// Each file's.
        files: Vec<pm_git::FileDiff>,
    },
    /// A shell was started.
    Terminal {
        /// The shell.
        terminal: u64,
    },
    /// The shells the server holds.
    Terminals {
        /// Each one, oldest first.
        terminals: Vec<TerminalInfo>,
    },
    /// What a folder can be built, tested and run with.
    Tasks {
        /// Each one, those the project writes first.
        tasks: Vec<crate::Task>,
        /// Why the project's own file could not be read, when it could not.
        #[serde(default)]
        problem: Option<String>,
    },
    /// The tasks that can run a place of a file.
    RunnableTasks {
        /// Each one, the one that runs by default first.
        tasks: Vec<crate::RunnableTask>,
    },
    /// The toolchains a project can start its tasks and tools with.
    Toolchains {
        /// Each one, grouped by language.
        toolchains: Vec<crate::ToolchainInfo>,
    },
    /// The GitHub accounts and organizations whose repositories can be listed.
    Owners {
        /// The signed-in account first, then its organizations.
        owners: Vec<Owner>,
    },
    /// The GitHub repositories of one account or organization.
    Repositories {
        /// Each one, by name.
        repositories: Vec<Repository>,
    },
    /// The folders inside a folder.
    Folders {
        /// The folder, as an absolute path.
        path: String,
        /// The names of the folders inside it, in order, hidden ones left out.
        names: Vec<String>,
    },
    /// The extensions there are to install and those installed.
    Extensions {
        /// Each one, by name; hidden ones included.
        extensions: Vec<crate::ExtensionInfo>,
    },
    /// What an extension package in a folder carries and asks for, not installed.
    ExtensionPreview {
        /// The extension; `provides` and `requests` say what it carries and what it asks.
        extension: crate::ExtensionInfo,
    },
    /// What the installed extensions bring that a window uses itself.
    ExtensionAssets(crate::ExtensionAssets),
    /// What a command an extension brings came to.
    ExtensionCommand {
        /// The text to put in the prompt box, when the command gives some.
        prompt: Option<String>,
        /// A line to tell the reader, when the command has one.
        message: Option<String>,
    },
    /// An installed language's grammar and queries.
    Grammar(crate::GrammarBundle),
    /// A file was opened for its language server.
    Opened {
        /// The characters after which the server offers completions without being asked; empty when the language has no server.
        triggers: Vec<String>,
        /// The characters after which the server tells what the call the caret is in looks like.
        #[serde(default)]
        signature: Vec<String>,
        /// The characters after which the server formats what was just typed.
        #[serde(default)]
        format: Vec<String>,
        /// Whether the server formats a stretch of a file.
        #[serde(default)]
        formats_ranges: bool,
        /// Whether the server says which blocks of a file can be folded.
        #[serde(default)]
        folds: bool,
        /// Whether the server says which stretches of a file are edited together.
        #[serde(default)]
        links: bool,
        /// Whether the server says what each name of a file is.
        #[serde(default)]
        semantic_tokens: bool,
        /// Whether the server says what to show inside a line.
        #[serde(default)]
        inlay_hints: bool,
        /// Whether the server says what to show above a line.
        #[serde(default)]
        code_lens: bool,
        /// Whether the server says which names to show the values of while a program is paused.
        #[serde(default)]
        inline_values: bool,
        /// Whether the server says which stretches of a file lead somewhere when pressed.
        #[serde(default)]
        document_links: bool,
        /// Whether the server says which stretches of a file spell a colour.
        #[serde(default)]
        colors: bool,
        /// Whether the server says what each name of a stretch of a file is, without the rest of the file.
        #[serde(default)]
        semantic_ranges: bool,
    },
    /// What could be written at a place.
    Completions {
        /// The best match for the word typed there first.
        items: Vec<pm_lsp::Completion>,
    },
    /// A completion with what its language server adds when asked, its `resolve` unchanged.
    CompletionResolved {
        /// The item.
        item: pm_lsp::Completion,
    },
    /// The edits that format a file, each a stretch of its text at the version asked for and what replaces it; none when its language server cannot format.
    Formatted {
        /// The edits, in any order; they do not overlap.
        edits: Vec<pm_lsp::TextChange>,
    },
    /// The blocks of lines of a file that can be folded.
    FoldingRanges {
        /// The blocks, as the server gives them.
        ranges: Vec<pm_lsp::FoldRange>,
    },
    /// What each name of a file is, one token to a stretch of a line; none when the language server does not say.
    SemanticTokens {
        /// The tokens, in the order of the file.
        tokens: Vec<pm_lsp::SemanticToken>,
        /// Whether the tokens are only those of the stretch asked for, because the language server says the names of a stretch; the whole file when not set.
        #[serde(default)]
        partial: bool,
    },
    /// What to show inside the lines of a file; none when the language server does not say.
    InlayHints {
        /// The hints, in the order of the file.
        hints: Vec<pm_lsp::InlayHint>,
    },
    /// Which stretches of a file lead somewhere when pressed; none when the language server does not say.
    DocumentLinks {
        /// The links, in the order the server gave them.
        links: Vec<pm_lsp::DocumentLink>,
    },
    /// Where a link leads.
    LinkResolved {
        /// Where it leads, or nothing when the server does not say or it leads outside the folder and the web.
        target: Option<pm_lsp::LinkTarget>,
    },
    /// The ways a colour can be written.
    ColorPresentations {
        /// The ways, in the order the server gave them.
        presentations: Vec<pm_lsp::ColorPresentation>,
    },
    /// Which stretches of a file spell a colour; none when the language server does not say.
    Colors {
        /// The colours, in the order the server gave them.
        colors: Vec<pm_lsp::ColorSwatch>,
    },
    /// Which stretches of a file to show the values of while a program is paused; none when the language server does not say.
    InlineValues {
        /// The stretches, with what each shows.
        values: Vec<pm_lsp::InlineValue>,
    },
    /// What to show above the lines of a file; none when the language server does not say.
    CodeLenses {
        /// The lenses, in the order the server gave them, which is the order they are pressed by.
        lenses: Vec<pm_lsp::CodeLens>,
    },
    /// What pressing a lens came to.
    LensPressed {
        /// The places it points to, to be shown, as the uses of a name are.
        places: Vec<pm_lsp::Location>,
        /// The changes it made to the open files, for the client to make.
        files: Vec<pm_lsp::FileEdit>,
    },
    /// The stretches of a file that are edited together with the one at a place; none when there are none.
    LinkedRanges {
        /// The stretches, the one at the place among them.
        spans: Vec<pm_buffer::Span>,
    },
    /// Where the thing at a place is defined.
    Definitions {
        /// Each place, the one the server names first first.
        locations: Vec<pm_lsp::Location>,
    },
    /// The commits that changed a file, newest first.
    FileHistory {
        /// The commits.
        commits: Vec<pm_git::FileCommit>,
    },
    /// The states a file was kept in, newest first.
    LocalHistory {
        /// The states.
        versions: Vec<crate::LocalVersion>,
    },
    /// The versions of a file left in conflict.
    Conflict {
        /// What each side holds, and what the working folder does.
        files: crate::ConflictFiles,
    },
    /// The files a commit or a branch changed.
    RevisionChanges {
        /// The files, with their diffs.
        changes: Vec<Change>,
    },
    /// A web address.
    Address {
        /// The address.
        url: String,
    },
    /// Who last changed a line of a file.
    Blamed {
        /// The commit and its author.
        blame: pm_git::Blame,
    },
    /// What the language servers say is wrong with the files of a folder.
    Problems {
        /// What is wrong, the worst first.
        problems: Vec<pm_lsp::Problem>,
    },
    /// The stretches of a file where the thing at a place is used.
    Highlights {
        /// The stretches.
        spans: Vec<pm_buffer::Span>,
    },
    /// The signature of the call a place is in.
    Signature {
        /// The signature, or nothing when the place is in no call.
        signature: Option<pm_lsp::Signature>,
    },
    /// What can be renamed at a place.
    RenameTarget {
        /// The thing that can be renamed, or nothing when nothing at the place can be.
        target: Option<pm_lsp::RenameTarget>,
    },
    /// The changes the language server offers for a stretch.
    CodeActions {
        /// Each change, in the order the server gave them.
        actions: Vec<pm_lsp::CodeAction>,
    },
    /// An edit across a project was made: files no client has open were changed on disk, and these are the changes to the open ones, for the client to make.
    Edited {
        /// The changes to each open file.
        files: Vec<pm_lsp::FileEdit>,
    },
    /// A change offered by the language server was taken, and the server asked for documents to be shown while it did: the changes to the open files, as in `edited`, and where to look.
    ActionTaken {
        /// The changes to each open file.
        files: Vec<pm_lsp::FileEdit>,
        /// The documents to show: web addresses to open and files to go to.
        shown: Vec<pm_lsp::LinkTarget>,
    },
    /// What the language server says about the thing at a place.
    Hovered {
        /// What it says, or nothing when it says nothing.
        hover: Option<pm_lsp::Hover>,
    },
    /// What a folder can be debugged as.
    DebugScenarios {
        /// Each one, in the order a client chooses by.
        scenarios: Vec<crate::DebugScenario>,
    },
    /// The programs a debugger can attach to, the newest first, and the adapters that can attach to them.
    DebugProcesses {
        /// The adapters installed on the machine.
        adapters: Vec<crate::DebugAdapter>,
        /// Each one.
        processes: Vec<crate::DebugProcess>,
    },
    /// A debugging session was started, or is being watched.
    Debug {
        /// The session.
        debug: u64,
        /// What it looks like now.
        view: crate::DebugView,
    },
    /// The debugging sessions the server holds.
    Debugs {
        /// Each one, oldest first.
        debugs: Vec<crate::DebugInfo>,
    },
    /// The folder a repository was cloned into.
    Directory {
        /// Its path on the server's machine.
        path: String,
    },
    /// A session was not closed because its worktree has changes that are not committed; closing it with `discard` removes them.
    Uncommitted,
    /// A file was written for the reader to fill in.
    Created {
        /// Its path on the server's machine.
        path: String,
    },
    /// The sessions whose titles or conversations hold what a `search_chats` looked for, best first.
    ChatsFound {
        /// The sessions found.
        hits: Vec<crate::ChatHit>,
    },
    /// The connection is subscribed to a session, and the newest page of its conversation was sent as events before this.
    Attached {
        /// The sequence number of the event the page starts at, or nothing when nothing came before it. Events numbered lower were sent because the page builds on them.
        start: Option<u64>,
        /// How many of the reader's turns came before the page.
        turns: u64,
        /// Whether the agent was on a turn where the page starts.
        working: bool,
    },
    /// A page of a session's conversation from before the one the client has.
    Earlier {
        /// Its events with their sequence numbers, in order. Those numbered lower than `start` are there because the page builds on them.
        events: Vec<(u64, pm_harness::Event)>,
        /// The sequence number of the event the page starts at, or nothing when nothing came before it.
        start: Option<u64>,
        /// How many of the reader's turns came before the page.
        turns: u64,
        /// Whether the agent was on a turn where the page starts.
        working: bool,
    },
    /// The newest pull request of the branch asked about, or nothing when it has none, its code host is not supported, or the host could not say.
    PullRequest {
        /// The pull request.
        request: Option<pm_git::PullRequestStatus>,
        /// The code host the repository's remote is on, so the client can name it and offer only what it supports; nothing from a server that does not say.
        #[serde(default)]
        host: Option<pm_git::CodeHost>,
    },
    /// What came of a `pull_request_action`.
    PullRequestActed {
        /// How the branch's pull request stands afterwards, or nothing when it has none.
        request: Option<pm_git::PullRequestStatus>,
        /// The code host's page for opening a new pull request, filled in with the drafted title and body, for the client to open when the host's program could not open it.
        compare: Option<String>,
    },
    /// The model servers declared on the server's machine, in the order they are offered, after a `model_servers`, `save_model_server` or `remove_model_server`; no key is sent back, only whether one is saved.
    ModelServers {
        /// Every server, in order.
        servers: Vec<pm_harness::ModelServer>,
    },
    /// The models a model server offers, in answer to a `find_models`.
    FoundModels {
        /// The model ids, in the order the server gave them; empty when it could not be asked.
        models: Vec<String>,
        /// Why the server could not be asked, or nothing when it was.
        #[serde(default)]
        error: Option<String>,
    },
    /// The model slots and the presets as they stand, after a `model_slots`.
    ModelSlots {
        /// Every slot, the built-in ones first, then the reader's by name.
        slots: Vec<pm_harness::SlotInfo>,
        /// Every preset, by name.
        presets: Vec<pm_harness::PresetInfo>,
    },
    /// What the browser remembers of sites, after a `browser_sites`.
    BrowserSites {
        /// The zoom of each origin and the addresses visited.
        sites: crate::BrowserSites,
    },
    /// The files the server keeps about its own health, after a `diagnostics`.
    Diagnostics {
        /// The files, in the order they go into the report.
        files: Vec<crate::DiagnosticFile>,
    },
    /// How the sessions of a project went, after an `insights`.
    Insights {
        /// What was found.
        report: crate::InsightsReport,
    },
    /// The sessions whose traces the server keeps, after a `trace_sessions`.
    TraceSessions {
        /// The sessions, the last active first.
        sessions: Vec<crate::TraceSession>,
    },
    /// The spans of one session's trace, after a `trace_spans`.
    TraceSpans {
        /// The session's number.
        session: u64,
        /// Its spans, in the order they ended.
        spans: Vec<crate::TraceSpan>,
    },
    /// Traces as one file of JSON lines, after an `export_traces`.
    ExportedTraces {
        /// The lines: each a span, with the number of its session as `session`.
        text: String,
    },
    /// What the last audit of a folder's dependencies found, after a `dependency_audit`.
    DependencyAudit {
        /// The audit; nothing while auditing is off or before the folder's first audit ended.
        audit: Option<crate::DependencyAudit>,
    },
    /// Whether phones may connect and the ones paired, after a `phones`, `allow_phones` or `forget_phone`.
    Phones {
        /// How things are now.
        access: crate::PhoneAccess,
    },
    /// What pairs a phone, after a `pair_phone`.
    PhonePairing {
        /// The link to show as a QR code: `pandemonium://pair` with the `code`, each address to try as `at`, and the `name` of the server's machine.
        link: String,
        /// How many seconds the code is good for.
        seconds: u64,
        /// How things are now.
        access: crate::PhoneAccess,
    },
}

#[cfg(test)]
/// Tests for how answers are written.
mod tests {
    use super::*;

    /// An answer about an allowance is written and read back whether or not the provider said anything.
    #[test]
    fn an_allowance_answer_round_trips() {
        let limits = pm_harness::Limits {
            provider: "claude".to_owned(),
            plan: None,
            fetched_at_ms: 1,
            limits: vec![pm_harness::Limit::new("5 hour")],
        };
        for answer in [
            Response::Allowance { limits: None },
            Response::Allowance {
                limits: Some(pm_harness::Allowance(limits)),
            },
        ] {
            let text = serde_json::to_string(&answer).unwrap();
            assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), answer);
        }
    }
    /// The answers about model servers are written under their own names and read back as they were, with a missing error read as none.
    #[test]
    fn model_server_answers_round_trip() {
        let server = pm_harness::ModelServer {
            id: "box".to_owned(),
            label: None,
            base_url: "http://localhost:1234/v1".to_owned(),
            wire: pm_harness::ServerWire::ChatCompletions,
            api_key_env: Vec::new(),
            api_key: None,
            has_api_key: true,
            headers: Vec::new(),
            default_model: None,
            models: Vec::new(),
            replay_reasoning: false,
        };
        for (answer, name) in [
            (
                Response::ModelServers {
                    servers: vec![server],
                },
                "model_servers",
            ),
            (
                Response::FoundModels {
                    models: vec!["a".to_owned(), "b".to_owned()],
                    error: None,
                },
                "found_models",
            ),
            (
                Response::FoundModels {
                    models: Vec::new(),
                    error: Some("refused".to_owned()),
                },
                "found_models",
            ),
        ] {
            let text = serde_json::to_string(&answer).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(value["response"], name);
            assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), answer);
        }
        let bare: Response =
            serde_json::from_str(r#"{"response":"found_models","models":["m"]}"#).unwrap();
        assert_eq!(
            bare,
            Response::FoundModels {
                models: vec!["m".to_owned()],
                error: None
            }
        );
    }

    /// The answer about the model slots is written under its own name, with each slot's source and recommendation, and read back as it was.
    #[test]
    fn model_slot_answers_round_trip() {
        let answer = Response::ModelSlots {
            slots: vec![pm_harness::SlotInfo {
                name: "vision".to_owned(),
                model: None,
                backups: Vec::new(),
                resolved: Some("claude-opus-4-5".to_owned()),
                source: pm_harness::SlotSource::Main,
                inherited: true,
                recommended: None,
                providers: Vec::new(),
            }],
            presets: vec![pm_harness::PresetInfo {
                name: "cheap".to_owned(),
                slots: vec![pm_harness::PresetSlot {
                    name: "fast".to_owned(),
                    model: Some("claude/haiku".to_owned()),
                    backups: Vec::new(),
                    providers: Vec::new(),
                }],
                effort: Some("low".to_owned()),
            }],
        };
        let text = serde_json::to_string(&answer).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["response"], "model_slots");
        assert_eq!(value["slots"][0]["source"], "Main");
        assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), answer);
    }
}
