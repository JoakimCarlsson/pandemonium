//! What a client asks of the server.

use serde::{Deserialize, Serialize};

/// A file the reader attached to a prompt, carried whole so the server needs no access to the client's disk.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    /// The file's name, without a folder.
    pub name: String,
    /// What the file holds.
    #[serde(with = "crate::bytes")]
    pub data: Vec<u8>,
}

/// A tool server every agent is started with.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct McpServer {
    /// What a row calls it.
    pub name: String,
    /// The command that starts it, or the address it listens at when that begins with `http://` or `https://`.
    pub target: String,
    /// The environment it is started with, or the headers it is sent when it is an address.
    pub env: Vec<(String, String)>,
    /// What it is for, where its publisher says.
    #[serde(default)]
    pub description: String,
    /// Where its publisher describes it, when they say.
    #[serde(default)]
    pub website: String,
    /// Whether agents are given it; a server switched off stays listed.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// The extension that brings it, by folder name, when one does; such a server is listed but is not kept with the others, and goes when the extension does.
    #[serde(default)]
    pub extension: Option<String>,
}

/// Servers are given to agents unless they were switched off.
fn enabled() -> bool {
    true
}

/// A tool server the public registry offers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolListing {
    /// What the registry knows it by.
    pub id: String,
    /// What a row calls it.
    pub title: String,
    /// What it does, as its publisher says.
    pub description: String,
    /// What it is called once installed.
    pub name: String,
    /// The command that starts it, or the address it listens at.
    pub target: String,
    /// The environment it is started with, or the headers it is sent, still to be filled in.
    pub env: Vec<(String, String)>,
    /// What it lists as taking, whether or not it runs without.
    pub inputs: Vec<String>,
    /// Whether installing it has to ask for something first.
    pub asks: bool,
    /// Where its publisher describes it, when they say.
    #[serde(default)]
    pub website: String,
}

/// A named login of an agent: which agent, its id and what the reader calls it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Login {
    /// The agent, by its id.
    pub agent: String,
    /// The login's id, which names its folder.
    pub id: String,
    /// What the reader calls it.
    pub name: String,
}

/// One thing a client asks, answered by one [`crate::Response`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum Request {
    /// What the agent lets the reader change and offers behind a slash.
    Discover {
        /// The agent, by its id.
        agent: String,
    },
    /// How much of its allowance the account of the agent, signed in under the login, has used, asked of the provider.
    Allowance {
        /// The agent, by its id.
        agent: String,
        /// The added account to ask about, by id, or nothing for the agent's own login.
        #[serde(default)]
        login: Option<String>,
    },
    /// What the sessions of this server used over the last days: tokens, requests and cost for each day, each model and each session.
    UsageReport {
        /// How many days the report covers, today included; none reads as one.
        days: u32,
    },
    /// The files of a folder, including ignored entries and the immediate contents of expanded ignored folders.
    Files {
        /// The folder.
        directory: String,
        /// The most base paths; expanded ignored folders are listed separately.
        limit: usize,
        /// Repository-relative ignored folders whose immediate entries should also be listed.
        #[serde(default)]
        expanded: Vec<String>,
    },
    /// The local branches of the repository a folder is in.
    Branches {
        /// The folder.
        directory: String,
    },
    /// The submodules of the repository a folder is, nested ones included.
    Submodules {
        /// The folder.
        directory: String,
    },
    /// Whether a folder holds a `devcontainer.json`, so that a session in it can run in a dev container.
    DevContainer {
        /// The folder.
        directory: String,
    },
    /// What each checked out submodule of the repository a folder is has checked out.
    SubmoduleHeads {
        /// The folder.
        directory: String,
    },
    /// Who the agent is signed in as, by default and under the login in use.
    Identity {
        /// The agent, by its id.
        agent: String,
        /// The login whose folder answers `selected`, instead of the one in use; nothing for the one in use.
        #[serde(default)]
        login: Option<String>,
    },
    /// Saves the logins and points each agent at the folder of the login in use for it.
    SetAccounts {
        /// The logins there are.
        logins: Vec<Login>,
        /// The login in use for each agent, as agent and login id.
        in_use: Vec<(String, String)>,
        /// The agents whose default account the reader removed, by id.
        #[serde(default)]
        removed_defaults: Vec<String>,
    },
    /// Has one session run as a login, leaving every other session and the login new sessions start with as they are.
    SetSessionAccount {
        /// The session's number.
        session: u64,
        /// The login's id, or nothing for the agent's own.
        login: Option<String>,
    },
    /// Signs the agent in under the login `login`, or under its own default login when there is none, whichever login is in use.
    SignIn {
        /// The agent, by its id.
        agent: String,
        /// The login's id; its own folder is signed in to whatever else is set.
        #[serde(default)]
        login: Option<String>,
    },
    /// Signs in again as the account of an existing session, on its server.
    SignInSession {
        /// The session's number.
        session: u64,
    },
    /// Starts a session: makes its worktree when asked, or its scratch folder for a chat, starts its agent and hands it the first prompt.
    StartSession {
        /// The agent, by its id.
        agent: String,
        /// The folder of the project.
        repository: String,
        /// The folder the agent works in when no worktree is made.
        directory: String,
        /// What the session is called, which names its worktree folder.
        title: String,
        /// The branch or commit to check out in a worktree of its own, detached, when the session works in one.
        base: Option<String>,
        /// The settings the reader changed before starting, as the agent names them and their values.
        settings: Vec<(String, String)>,
        /// What the reader wrote.
        text: String,
        /// The files attached.
        attachments: Vec<Attachment>,
        /// The submodule the agent works in, from the root of the project, or nothing for the project itself.
        #[serde(default)]
        submodule: Option<String>,
        /// Whether the agent runs in the dev container of the folder it works in, which is built and started first.
        #[serde(default)]
        container: bool,
        /// Whether the session is a chat that belongs to no project: the server makes a scratch folder of its own for the agent to work in, and `repository`, `directory`, `base`, `submodule` and `container` are not used.
        #[serde(default)]
        scratch: bool,
    },
    /// Closes a session: stops its agent and marks it finished. Its log is kept; a worktree it made is removed, and without `discard` that is refused while the worktree has changes that are not committed. The scratch folder of a chat is kept, and removed with what is in it when `discard` is set.
    CloseSession {
        /// The session.
        session: u64,
        /// Whether to remove the worktree even though it has changes that are not committed, and the scratch folder of a chat.
        #[serde(default)]
        discard: bool,
    },
    /// Deletes a session for good: closes it as `CloseSession` does with `discard` set, then deletes the conversation the harness saved for it and the folder the server kept it in, and forgets it. It cannot be undone; every other client is told with `SessionDeleted`.
    DeleteSession {
        /// The session.
        session: u64,
    },
    /// Gives a session a new title, which every client watching it is told of as a `Titled` event.
    RenameSession {
        /// The session.
        session: u64,
        /// What it is called now.
        title: String,
    },
    /// Hands a session's agent its next turn, or queues it while the agent is on one.
    Prompt {
        /// The session.
        session: u64,
        /// What the reader wrote.
        text: String,
        /// The files attached.
        attachments: Vec<Attachment>,
        /// Whether to stop the turn the agent is on and hand it this one next, ahead of the queue.
        #[serde(default)]
        now: bool,
    },
    /// Stops the turn a session's agent is on and hands it a queued prompt next.
    Hurry {
        /// The session.
        session: u64,
        /// The queued prompt, by the id its `Queued` event gave it.
        queued: u64,
    },
    /// Removes a waiting prompt and its attached files without sending it.
    RemoveQueued {
        /// The session.
        session: u64,
        /// The queued prompt, by the id its `Queued` event gave it.
        queued: u64,
    },
    /// Replaces the text of a waiting prompt, keeping its place in the queue, its id and its attached files. Does nothing when the prompt has already left the queue.
    EditQueued {
        /// The session.
        session: u64,
        /// The queued prompt, by the id its `Queued` event gave it.
        queued: u64,
        /// What the prompt says from now on.
        text: String,
    },
    /// Holds a session's queue while a client edits a waiting prompt, so that no waiting prompt is handed to the agent when its turn ends, or lets it go on. The hold ends by itself when the client that asked for it goes away.
    HoldQueue {
        /// The session.
        session: u64,
        /// Whether to hold the queue, or let it go on.
        held: bool,
    },
    /// Takes a session's conversation back to before the reader's turn `turn`: the turn and all after it are dropped, and the agent carries on from the conversation the harness saved up to before it.
    Rewind {
        /// The session.
        session: u64,
        /// The turn, by how many of the reader's turns came before it.
        turn: u64,
    },
    /// Puts the files of a session's folder back as they were before the reader's turn `turn`.
    Restore {
        /// The session.
        session: u64,
        /// The turn, by how many of the reader's turns came before it.
        turn: u64,
    },
    /// The files a session's agent changed during the reader's turn `turn`, with their diffs: what the folder held when the turn ended set against what it held before it, or against what it holds now for a turn that has not ended.
    TurnChanges {
        /// The session.
        session: u64,
        /// The turn, by how many of the reader's turns came before it.
        turn: u64,
    },
    /// Takes what the reader's turn `turn` changed back out of the files of a session's folder, leaving what was done to them since.
    UndoTurn {
        /// The session.
        session: u64,
        /// The turn, by how many of the reader's turns came before it.
        turn: u64,
        /// The files to take the turn's changes out of, from the root of the repository, or every file it changed when there are none.
        #[serde(default)]
        paths: Vec<String>,
    },
    /// Starts a session that branches off a session's conversation after the reader's turn `turn` and its reply. It works in the same folder, and its agent carries on from a copy of the conversation the harness saved up to that point.
    ForkSession {
        /// The session branched off.
        session: u64,
        /// The turn, by how many of the reader's turns came before it.
        turn: u64,
    },
    /// Continues a chat as a session in a project: the chat's agent is asked, as a turn of the chat, for a handoff summary, and when it has written one the server starts a session in a worktree of `repository` with the summary as its first prompt. The server does all of it, whether or not the client stays; the client that asked is told how it went with `chat_continued`.
    ContinueChat {
        /// The chat.
        session: u64,
        /// The folder of the project the session starts in, on the chat's machine.
        repository: String,
        /// The branch or commit the session's worktree is made from.
        base: String,
        /// What the session is called, which names its worktree folder.
        title: String,
    },
    /// Answers the question a session's agent asked.
    Choose {
        /// The session.
        session: u64,
        /// The question, by the number the agent put it under.
        ticket: u64,
        /// The choice made.
        option: String,
    },
    /// Answers the form of questions a session's agent asked, or abandons it.
    Answer {
        /// The session.
        session: u64,
        /// The form, by the number the agent put it under.
        ticket: u64,
        /// What was answered to each question, in order, or nothing to abandon the form.
        replies: Option<Vec<pm_harness::Reply>>,
    },
    /// Stops the turn a session's agent is on and drops the prompts queued behind it.
    Cancel {
        /// The session.
        session: u64,
    },
    /// Stops one subagent of a session's agent, and the subagents it started, while the turn and the other subagents go on.
    StopSubagent {
        /// The session.
        session: u64,
        /// The subagent, by the id its `Subagent` event gave it.
        subagent: String,
    },
    /// Makes a shell belong to a session, so that closing the session ends it, as when the shell was opened on the page for starting work and the session started there took it over.
    ClaimTerminal {
        /// The shell.
        terminal: u64,
        /// The session.
        session: u64,
    },
    /// Stops one command or task a session's agent left running in the background, while any turn goes on.
    StopBackground {
        /// The session.
        session: u64,
        /// The command or task, by the id its `Background` event gave it.
        background: String,
    },
    /// Gives a setting of a session's agent a value.
    Set {
        /// The session.
        session: u64,
        /// The setting.
        setting: String,
        /// The value.
        value: String,
    },
    /// Subscribes the connection to a session's events and replays those after `after`.
    Attach {
        /// The session.
        session: u64,
        /// The sequence number of the last event the client has.
        after: u64,
        /// With `after` nought, how many of the newest items of the conversation to replay instead of all of it, answered with `attached`; a server that predates it replays all and answers `done`.
        #[serde(default)]
        recent: Option<usize>,
    },
    /// The items of a session's conversation before the page that starts at an event; answered with `earlier`.
    Earlier {
        /// The session.
        session: u64,
        /// The sequence number of the event the page after them starts at.
        before: u64,
        /// How many items: a prompt, a reply, a thought, a plan, a tool call or a note each.
        items: usize,
    },
    /// What a session's folder holds that differs from the last commit, and its own commits.
    Inspect {
        /// The folder.
        directory: String,
        /// The branch the session's worktree was made from, when it has one.
        base: Option<String>,
    },
    /// Where a folder stands: its branch, head, what the branch follows and the operation it is stopped in, answered without looking at its files.
    Standing {
        /// The folder.
        directory: String,
    },
    /// The diffs of some files of a folder that `inspect` listed without them.
    Diffs {
        /// The folder.
        directory: String,
        /// The files, each as `inspect` named it.
        paths: Vec<String>,
    },
    /// Stages or unstages files in a folder.
    Stage {
        /// The folder.
        directory: String,
        /// The paths, from the root of the repository.
        paths: Vec<String>,
        /// Whether to stage them, or unstage them.
        stage: bool,
    },
    /// Puts files back as they are in the last commit, deleting those that are new.
    Discard {
        /// The folder.
        directory: String,
        /// The paths, from the root of the repository.
        paths: Vec<String>,
    },
    /// Adds files to the `.gitignore` at the root of the repository.
    Ignore {
        /// The folder.
        directory: String,
        /// The paths, from the root of the repository.
        paths: Vec<String>,
    },
    /// Checks out a branch of the repository a folder is in.
    Checkout {
        /// The folder.
        directory: String,
        /// The branch, local or a remote's.
        branch: String,
    },
    /// Makes a branch at the commit a folder is at and checks it out.
    CreateBranch {
        /// The folder.
        directory: String,
        /// What the branch is called.
        name: String,
    },
    /// Makes an empty file or a folder, and the folders above it, inside a folder.
    CreateEntry {
        /// The folder.
        directory: String,
        /// The path of the new entry, from the root of the folder.
        path: String,
        /// Whether to make a folder rather than a file.
        folder: bool,
    },
    /// Renames or moves a file or folder inside a folder, refusing a name that is taken.
    RenameEntry {
        /// The folder.
        directory: String,
        /// Where the entry is, from the root of the folder.
        from: String,
        /// Where it goes, from the root of the folder.
        to: String,
    },
    /// Copies a file or folder into another folder inside a folder, under a free name when its own is taken.
    CopyEntry {
        /// The folder.
        directory: String,
        /// Where the entry is, from the root of the folder.
        from: String,
        /// The folder the copy goes into, from the root of the folder; empty for the root itself.
        into: String,
    },
    /// Takes a file or folder, and everything in it, off the disk.
    RemoveEntry {
        /// The folder.
        directory: String,
        /// Where the entry is, from the root of the folder.
        path: String,
    },
    /// Writes a file brought from the client's machine into a folder, with the folders above it, refusing a name that is taken.
    ImportFile {
        /// The folder.
        directory: String,
        /// Where the file goes, from the root of the folder.
        path: String,
        /// What the file holds.
        #[serde(with = "crate::bytes")]
        data: Vec<u8>,
    },
    /// Reads a file of a folder, as it is in the working folder or in the last commit.
    ReadFile {
        /// The folder.
        directory: String,
        /// The path, from the root of the repository.
        path: String,
        /// Whether to read it from the last commit rather than from the working folder.
        head: bool,
        /// The commit to read it from, by object name, in place of the working folder or the last commit.
        #[serde(default)]
        revision: Option<String>,
    },
    /// Reads a file of a folder whole, as bytes, as it is in the working folder or in the last commit, such as a picture to be shown.
    ReadBytes {
        /// The folder.
        directory: String,
        /// The path, from the root of the repository.
        path: String,
        /// Whether to read it from the last commit rather than from the working folder.
        head: bool,
    },
    /// Fetches what a web address holds, as bytes, such as a picture markdown shows.
    FetchBytes {
        /// The address, `http` or `https`.
        url: String,
    },
    /// The commits that changed a file of a folder, newest first.
    FileHistory {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
    },
    /// The states a file of a folder was kept in each time it was saved, newest first.
    LocalHistory {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
    },
    /// Reads one of the states a file of a folder was kept in.
    ReadVersion {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
        /// The state, by the number the history gave it.
        version: u64,
    },
    /// The versions of a file of a folder that a merge, a rebase or a cherry-pick stopped on.
    ReadConflict {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
    },
    /// Writes `text` as what a conflicted file of a folder is resolved to, and stages the file.
    ResolveConflict {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
        /// What the file holds afterwards.
        text: String,
    },
    /// The files a commit changed, or that a branch changed since it left another, with their diffs.
    RevisionChanges {
        /// The folder.
        directory: String,
        /// The branch or commit to count from; the commit's own parent when nothing.
        #[serde(default)]
        from: Option<String>,
        /// The commit or branch.
        to: String,
    },
    /// The web address of a file of a folder, or of a line of it, on the host of its repository, at the commit checked out.
    Permalink {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
        /// The line, counted from 1, or nothing for the whole file.
        #[serde(default)]
        line: Option<usize>,
        /// The last line of a range that starts at `line`, counted from 1, or nothing for the one line.
        #[serde(default)]
        end_line: Option<usize>,
    },
    /// Replaces the contents of a file of a folder with text, making the file when it is not there.
    WriteFile {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
        /// What the file holds afterwards.
        text: String,
    },
    /// The projects the reader has added on the server's machine.
    Projects,
    /// Replaces the projects the reader has added.
    SaveProjects {
        /// Their addresses, oldest first.
        paths: Vec<String>,
    },
    /// What the reader chose for each agent's settings.
    Choices,
    /// Replaces what the reader chose for each agent's settings.
    SaveChoices {
        /// Each choice as agent, setting and value.
        choices: Vec<(String, String, String)>,
    },
    /// The tool servers of the public registry that match `query`, or the well known ones when it is blank.
    SearchTools {
        /// What to look for.
        query: String,
    },
    /// The tool servers every agent is started with.
    McpServers,
    /// Replaces the tool servers every agent is started with.
    SaveMcpServers {
        /// Every server, in the order they are kept.
        servers: Vec<McpServer>,
    },
    /// The skills, instructions, agent definitions and hooks the agent is given in the project folder.
    Library {
        /// The agent, by its id.
        agent: String,
        /// The project's folder on the server's machine.
        directory: String,
    },
    /// The tools the agent is given, in sets by where they come from: its own and each tool server's.
    ToolSets {
        /// The agent, by its id.
        agent: String,
    },
    /// Replaces what the server leaves out of what agents are given, by the keys of the customizations, tool sets and tools turned off.
    SaveWithheld {
        /// Every key turned off.
        keys: Vec<String>,
    },
    /// Writes a new skill, instruction file or agent definition from a template, in the project's folder or the reader's own, and answers with the file written.
    CreateCustomization {
        /// What it is: a skill, an instruction file or an agent definition.
        kind: crate::library::Kind,
        /// Whether it goes in the project's folder or the reader's own.
        scope: crate::library::Scope,
        /// Its name: lowercase letters, digits and hyphens.
        name: String,
        /// What it is for.
        #[serde(default)]
        description: String,
        /// The project's folder on the server's machine.
        directory: String,
    },
    /// Makes one of the files that shape the harness's prompt, empty, in the project's folder or the reader's own, when it is not there yet, and answers with its path.
    CreatePromptFile {
        /// Which file.
        file: crate::library::PromptFile,
        /// Whether it goes in the project's folder or the reader's own.
        scope: crate::library::Scope,
        /// The project's folder on the server's machine, or empty when no project is open.
        directory: String,
    },
    /// Has the server tell this connection whenever the files of one of `directories`, or what git keeps about them, change, in place of the folders it watched before.
    WatchFolders {
        /// The folders, as their sessions name them; none to watch nothing.
        directories: Vec<String>,
    },
    /// What the reader set up for the work the server does on its machine.
    MachineSettings,
    /// Replaces what the reader set up for the work the server does on its machine, and puts it to work.
    SaveMachineSettings {
        /// The settings, whole.
        settings: Box<crate::MachineSettings>,
    },
    /// The newest release of the app on `channel`, as its project publishes them.
    LatestRelease {
        /// `stable` for the releases made for everyone, `preview` for the pre-releases; `nightly`, which a client from before the rename sends, means `preview`.
        channel: String,
    },
    /// Downloads the build of the release `version` on `channel` made for the server's platform, checks it against the release's `SHA256SUMS` and unpacks it into the server's cache folder; answered with `update_staged` once it is ready, with `done` when [`Request::CancelUpdate`] stopped it, and with progress told as `update_progress` messages meanwhile.
    DownloadUpdate {
        /// `stable` or `preview`, which decides the names of the files.
        channel: String,
        /// The version to fetch, as `0.14.0` or `0.15.0-rc.1`.
        version: String,
    },
    /// Stops the download of an update, leaving nothing of it behind.
    CancelUpdate,
    /// The named logins and the one in use for each agent.
    Accounts,
    /// Every session the server holds, running or not.
    Sessions,
    /// Commits what is staged in a folder.
    Commit {
        /// The folder.
        directory: String,
        /// The commit message.
        message: String,
        /// Whether, with nothing staged, to take the changes of every tracked file.
        #[serde(default)]
        tracked: bool,
        /// Whether to rewrite the last commit in place of making another.
        #[serde(default)]
        amend: bool,
    },
    /// The most recent commits of the repository a folder is in, with the lanes of the graph they are drawn in.
    Log {
        /// The folder.
        directory: String,
        /// The most commits to return.
        limit: usize,
        /// Whether to list what every reference reaches, rather than what the checked out branch reaches.
        all: bool,
    },
    /// What the controls over branches and remotes need to know about the repository a folder is in.
    BranchInfo {
        /// The folder.
        directory: String,
        /// The local branch to count unmerged and unpushed commits of and to find out whether another worktree has it, or nothing for the remotes alone.
        branch: Option<String>,
    },
    /// Publishes, sets or unsets the upstream of, renames, deletes, merges or rebases a branch of the repository a folder is in.
    BranchOperation {
        /// The folder.
        directory: String,
        /// `publish`, `set_upstream`, `unset_upstream`, `rename`, `delete`, `merge` or `rebase`.
        action: String,
        /// The local branch acted on; for `merge` and `rebase` the one taken into the checked out branch. Unused by `publish`, `set_upstream` and `unset_upstream`, which act on the checked out branch.
        branch: String,
        /// The new name for `rename`, the branch name on the remote for `publish`, and the remote branch, such as `origin/main`, for `set_upstream`.
        #[serde(default)]
        target: Option<String>,
        /// The remote `publish` publishes to.
        #[serde(default)]
        remote: Option<String>,
        /// Whether `rename` and `delete` also act on the branch the local one follows on its remote.
        #[serde(default)]
        with_remote: bool,
    },
    /// Fetches, pulls or pushes the repository a folder is in, or syncs it by pulling and then pushing.
    Sync {
        /// The folder.
        directory: String,
        /// `fetch`, `pull`, `pull_rebase`, `push`, `force_push` or `sync`.
        operation: String,
    },
    /// Applies a commit to the branch a folder has checked out.
    CherryPick {
        /// The folder.
        directory: String,
        /// The commit, by its abbreviated or full name.
        commit: String,
    },
    /// The stashes of the repository a folder is in.
    Stashes {
        /// The folder.
        directory: String,
    },
    /// Saves a folder's changes in a stash, or applies, pops or drops one.
    Stash {
        /// The folder.
        directory: String,
        /// `push`, `apply`, `pop` or `drop`.
        action: String,
        /// The stash for `apply`, `pop` and `drop`, by its index in the list.
        index: Option<usize>,
        /// What to call the stash `push` makes.
        message: Option<String>,
    },
    /// Takes the next step of the merge, rebase or cherry-pick a folder is stopped in.
    Step {
        /// The folder.
        directory: String,
        /// `continue`, `skip` or `abort`.
        action: String,
        /// The message to finish a merge or a cherry-pick with, in place of the one git prepared.
        #[serde(default)]
        message: Option<String>,
    },
    /// Starts a shell in a folder, which keeps running until it exits or is closed, whoever is connected.
    OpenTerminal {
        /// The folder the shell starts in.
        directory: String,
        /// How many characters wide the window of the shell is.
        columns: u16,
        /// How many lines tall the window of the shell is.
        rows: u16,
        /// The session the shell belongs to, whose closing ends it; nothing for a shell of no session.
        #[serde(default)]
        session: Option<u64>,
    },
    /// Types into a shell.
    TerminalInput {
        /// The shell.
        terminal: u64,
        /// The bytes the shell reads, as the keys the reader pressed come out.
        #[serde(with = "crate::bytes")]
        data: Vec<u8>,
    },
    /// Tells a shell how large its window now is.
    ResizeTerminal {
        /// The shell.
        terminal: u64,
        /// How many characters wide.
        columns: u16,
        /// How many lines tall.
        rows: u16,
    },
    /// Ends a shell and forgets it.
    CloseTerminal {
        /// The shell.
        terminal: u64,
    },
    /// Subscribes the connection to what a shell prints and replays what it printed after the byte `after`.
    AttachTerminal {
        /// The shell.
        terminal: u64,
        /// How many bytes of its output the client has.
        after: u64,
    },
    /// Pins a shell so that closing the session it belongs to, or removing the folder it runs in, leaves it running, or unpins it.
    PinTerminal {
        /// The shell.
        terminal: u64,
        /// The folder of the project the window keeps the pinned shell with; nothing unpins it.
        #[serde(default)]
        project: Option<String>,
    },
    /// Every shell the server holds.
    Terminals,
    /// What a folder can be built, tested and run with: the tasks its manifests imply and those it writes in its own file.
    Tasks {
        /// The folder.
        directory: String,
    },
    /// Runs a task in a shell in the task's folder, which keeps running until it exits or is closed, whoever is connected; the connection is sent what it prints, as for `open_terminal`.
    RunTask {
        /// The folder the task belongs to.
        directory: String,
        /// The project the folder is part of, whose choice of toolchains the task runs with; the folder itself when nothing.
        #[serde(default)]
        project: Option<String>,
        /// The task, as `tasks` listed it.
        task: Box<crate::Task>,
        /// How many characters wide the window of the shell is.
        columns: u16,
        /// How many lines tall the window of the shell is.
        rows: u16,
        /// The session the shell belongs to, as for `open_terminal`.
        #[serde(default)]
        session: Option<u64>,
    },
    /// Runs the thing a language marks as runnable in a file, such as a test function, in a shell as `run_task` does.
    RunRunnable {
        /// The folder.
        directory: String,
        /// The project the folder is part of, as for `run_task`.
        #[serde(default)]
        project: Option<String>,
        /// The file, from the root of the folder.
        path: String,
        /// What the language calls it: `main`, `test` or `module`. A client that sends `tags` may leave it empty; one that does not is taken to mean this tag.
        #[serde(default)]
        kind: String,
        /// Its name in the file. A client that sends `variables` may leave it empty; one that does not is taken to mean the variable `name`.
        #[serde(default)]
        name: String,
        /// Every tag its language marked the place with; the tasks tied to any of them can run it.
        #[serde(default)]
        tags: Vec<String>,
        /// What each capture of its place matched, by the capture's name, which a task reads as `$PM_CUSTOM_<name>`.
        #[serde(default)]
        variables: std::collections::BTreeMap<String, String>,
        /// The line of the place, from zero, and the column of its start.
        #[serde(default)]
        position: Option<(usize, usize)>,
        /// The name of the one task tied to the place that is run, when it is not the first.
        #[serde(default)]
        task: Option<String>,
        /// How many characters wide the window of the shell is.
        columns: u16,
        /// How many lines tall the window of the shell is.
        rows: u16,
        /// The session the shell belongs to, as for `open_terminal`.
        #[serde(default)]
        session: Option<u64>,
    },
    /// The tasks that can run a place of a file that a language marks as runnable, the one `run_runnable` runs by default first.
    RunnableTasks {
        /// The folder.
        directory: String,
        /// The project the folder is part of, as for `run_task`.
        #[serde(default)]
        project: Option<String>,
        /// The file, from the root of the folder.
        path: String,
        /// Every tag its language marked the place with.
        tags: Vec<String>,
        /// What each capture of its place matched, by the capture's name.
        #[serde(default)]
        variables: std::collections::BTreeMap<String, String>,
        /// The line of the place, from zero, and the column of its start.
        #[serde(default)]
        position: Option<(usize, usize)>,
    },
    /// The toolchains installed on the server's machine and those the project keeps, and which each language of the project is set to use.
    Toolchains {
        /// The folder.
        directory: String,
        /// The project the folder is part of; the folder itself when nothing.
        #[serde(default)]
        project: Option<String>,
    },
    /// Chooses the toolchain a language of a project starts its tasks and tools with, or lets the machine's own path decide when nothing is chosen.
    SelectToolchain {
        /// The project.
        project: String,
        /// The language, by family: `rust`, `javascript`, `python` or `go`.
        language: String,
        /// The toolchain, by the id `toolchains` gave it.
        #[serde(default)]
        toolchain: Option<String>,
    },
    /// The GitHub accounts and organizations whose repositories the account `gh` is signed in to on the server's machine can list.
    Owners,
    /// The GitHub repositories of an account or organization.
    Repositories {
        /// The account's login.
        owner: String,
        /// Whether it is an organization.
        organization: bool,
    },
    /// The folders inside a folder of the server's machine, for choosing one.
    Folders {
        /// The folder; a leading `~` is the home folder, and nothing is the home folder itself.
        path: String,
    },
    /// The extensions there are to install and those installed on the server's machine.
    Extensions,
    /// Installs extensions, with the extensions they need and, for a language, its language server, on the server's machine; every client is told how it goes with `extensions_changed`.
    InstallExtensions {
        /// The extensions, by folder name.
        ids: Vec<String>,
    },
    /// Installs the extension in a folder of the server's machine: copies the folder into the server's own folder of extensions, replacing one of the same name, and installs it; every client is told how it goes with `extensions_changed`.
    InstallExtension {
        /// The folder.
        path: String,
        /// What the reader allows an extension package to do, by the names of capabilities; ignored for a language folder.
        #[serde(default)]
        grants: Vec<String>,
    },
    /// What the extension package in a folder of the server's machine carries and asks to be allowed, without installing it.
    InspectExtension {
        /// The folder.
        path: String,
    },
    /// Allows an installed extension a capability, or takes it back; every client is told with `extensions_changed`.
    GrantExtension {
        /// The extension, by folder name.
        id: String,
        /// The capability, by name.
        capability: String,
        /// Whether it is allowed.
        granted: bool,
    },
    /// What the installed extensions bring that a window uses itself: themes, icon themes and commands.
    ExtensionAssets,
    /// Runs a command an extension brings.
    RunExtensionCommand {
        /// The extension, by folder name.
        extension: String,
        /// The command.
        command: String,
        /// What was typed after the command's name.
        #[serde(default)]
        argument: String,
        /// The project folder it runs in, when it runs in one.
        #[serde(default)]
        directory: Option<String>,
    },
    /// Takes an extension off the server's machine.
    RemoveExtension {
        /// The extension, by folder name.
        id: String,
    },
    /// The grammar and queries of an installed language, found by its folder name or by a name a code fence calls it.
    Grammar {
        /// The language.
        language: String,
    },
    /// Opens a file of a folder for its language server, starting the server for the folder when it is not running; the connection is told what the server finds wrong with the file.
    OpenDocument {
        /// The folder, which the server treats as the project.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The installed language it is written in, by folder name.
        language: String,
        /// The version of the text, counted by the client.
        version: i32,
        /// What the file holds in the client.
        text: String,
    },
    /// Edits an open file the way the client did, taking it to `version`, one more than the version before; edits that arrive out of order are put back in order by their versions.
    ChangeDocument {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version the edits take the text to.
        version: i32,
        /// The stretches replaced, in order.
        changes: Vec<pm_lsp::TextChange>,
    },
    /// Closes an open file, stopping its language server when no other open file of the folder uses it.
    CloseDocument {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
    },
    /// What the language server of an open file adds to one of the completions it offered: the item as it was listed in `resolve`, answered with the same item with its documentation, detail and the edits choosing it makes.
    ResolveCompletion {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// What the item's `resolve` held.
        item: String,
    },
    /// What could be written at a place of an open file, once the file reaches `version`.
    Completion {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
        /// The character typed that asked for completions, when one did.
        #[serde(default)]
        trigger: Option<String>,
        /// The name of the scope of the language the place is in, when it is in one, which limits the servers that read the file besides its own to those that offer completions there.
        #[serde(default)]
        scope: Option<String>,
    },
    /// The edits that format an open file as its language says, or only a stretch of it, once the file reaches `version`.
    Format {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the edits are made to.
        version: i32,
        /// The stretch to format; the whole file when there is none.
        #[serde(default)]
        range: Option<pm_buffer::Span>,
    },
    /// The edits that format what was just typed in an open file, once the file reaches `version`.
    FormatOnType {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place the caret is at after the character.
        position: pm_buffer::Position,
        /// The character typed.
        character: String,
    },
    /// The blocks of lines of an open file that can be folded, once the file reaches `version`.
    FoldingRanges {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the blocks are about.
        version: i32,
    },
    /// The stretches of an open file that are edited together with the one at a place, once the file reaches `version`.
    LinkedRanges {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
    },
    /// The places looked for from a place of an open file, once the file reaches `version`: where the thing there is defined, unless `seek` names something else.
    Definition {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
        /// What is looked for.
        #[serde(default)]
        seek: pm_lsp::Seek,
    },
    /// Who last changed a line of a file of a folder, and in which commit.
    Blame {
        /// The folder.
        directory: String,
        /// The path, from the root of the folder.
        path: String,
        /// The line, counted from 1.
        line: usize,
    },
    /// What the language servers last said is wrong with the files of a folder, open or not.
    Problems {
        /// The folder.
        directory: String,
    },
    /// The lines of the files of a folder's repository that hold some text, tracked or not but not ignored.
    SearchFiles {
        /// The folder.
        directory: String,
        /// What is looked for.
        query: String,
        /// Whether the query is a regular expression.
        #[serde(default)]
        regex: bool,
        /// Whether upper and lower case must match.
        #[serde(default)]
        case: bool,
    },
    /// The symbols of a folder whose names match a query, as the language server of an open file finds them.
    WorkspaceSymbols {
        /// The folder.
        directory: String,
        /// The open file whose language server is asked, from the root of the folder.
        path: String,
        /// What the names are matched against.
        query: String,
    },
    /// The stretches of an open file where the thing at a place is used, once the file reaches `version`.
    Highlights {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
    },
    /// The signature of the call a place of an open file is in, once the file reaches `version`.
    Signature {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
    },
    /// What can be renamed at a place of an open file, once the file reaches `version`.
    PrepareRename {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
    },
    /// Renames the thing at a place of an open file across its project, once the file reaches `version`.
    Rename {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
        /// The new name.
        name: String,
    },
    /// The changes the language server offers for a stretch of an open file, once the file reaches `version`.
    CodeActions {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the stretch is in.
        version: i32,
        /// The stretch.
        span: pm_buffer::Span,
        /// The kinds of change wanted, such as `source.organizeImports`; every kind when empty or not given.
        #[serde(default)]
        only: Option<Vec<String>>,
    },
    /// What each name of an open file is, once the file reaches `version`.
    SemanticTokens {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the names are in.
        version: i32,
        /// The reader's own rules for what the types of tokens look like, which come before the language's.
        #[serde(default)]
        rules: Vec<pm_lsp::TokenRule>,
        /// The stretch the names are wanted for first; the whole file when not given.
        #[serde(default)]
        range: Option<pm_buffer::Span>,
    },
    /// What to show inside the lines of an open file within a stretch, once the file reaches `version`.
    InlayHints {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the hints are about.
        version: i32,
        /// The stretch the hints are wanted for.
        span: pm_buffer::Span,
    },
    /// Which stretches of an open file lead somewhere when pressed, once the file reaches `version`.
    DocumentLinks {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the links are about.
        version: i32,
    },
    /// Where a link of an open file that the language server gave without an address leads.
    ResolveLink {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The link as the server wrote it, from the target `unresolved`.
        link: String,
    },
    /// The ways the language server offers to write a colour in place of a stretch of an open file, once the file reaches `version`.
    ColorPresentations {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the stretch is in.
        version: i32,
        /// The stretch the colour is written in.
        span: pm_buffer::Span,
        /// The colour, as red, green, blue and opacity from 0 to 255.
        color: [u8; 4],
    },
    /// Which stretches of an open file spell a colour, once the file reaches `version`.
    Colors {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the colours are about.
        version: i32,
    },
    /// Which stretches of an open file to show the values of while a program is paused, once the file reaches `version`.
    InlineValues {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the stretches are about.
        version: i32,
        /// The stretch the values are wanted for.
        span: pm_buffer::Span,
        /// The frame of the stack the debugger is looking at, by the number the adapter gave it.
        frame: i64,
        /// Where the program is paused.
        stopped: pm_buffer::Span,
    },
    /// What to show above the lines of an open file, once the file reaches `version`.
    CodeLenses {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the lenses are about.
        version: i32,
        /// Whether the newest versions of the dependencies the file lists are looked up in their registry, and offered as lenses.
        #[serde(default)]
        dependencies: bool,
    },
    /// Presses one of the lenses last offered for an open file.
    PressCodeLens {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The lens, by its place in the list offered.
        index: usize,
    },
    /// Takes one of the changes last offered for an open file.
    TakeCodeAction {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The change, by its place in the list offered.
        index: usize,
    },
    /// What the language server says about the thing at a place of an open file, once the file reaches `version`.
    Hover {
        /// The folder.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the place is in.
        version: i32,
        /// The place.
        position: pm_buffer::Position,
    },
    /// What a folder can be debugged as, read from the debug files editors write there and from the file in front.
    DebugScenarios {
        /// The folder.
        directory: String,
        /// The file in front, from the root of the folder, when there is one.
        #[serde(default)]
        file: Option<String>,
    },
    /// The programs running on the server's machine that a debugger can attach to.
    DebugProcesses,
    /// Starts debugging a folder as one of the things `debug_scenarios` listed; the connection is told how it goes with `debug` messages.
    DebugStart {
        /// The folder.
        directory: String,
        /// The file in front, as it was when the list was asked for.
        #[serde(default)]
        file: Option<String>,
        /// The scenario, by its place in the list.
        scenario: usize,
        /// The breakpoints to stop at, file by file.
        #[serde(default)]
        files: Vec<crate::DebugFile>,
        /// The project the folder is part of, whose toolchains the scenario's task runs with; the folder itself when nothing.
        #[serde(default)]
        project: Option<String>,
    },
    /// Starts debugging a program that is running, with the adapter that is named.
    DebugAttach {
        /// The folder.
        directory: String,
        /// The adapter, by the name `debug_scenarios` gives it.
        adapter: String,
        /// The program's process number.
        pid: u32,
        /// The breakpoints to stop at, file by file.
        #[serde(default)]
        files: Vec<crate::DebugFile>,
    },
    /// Does something to a debugging session.
    DebugDo {
        /// The session.
        debug: u64,
        /// What is done.
        action: crate::DebugAction,
    },
    /// Subscribes the connection to a debugging session and answers what it looks like now.
    DebugWatch {
        /// The session.
        debug: u64,
    },
    /// The debugging sessions the server holds.
    Debugs,
    /// Fetches a repository into a folder of its own, named after it.
    Clone {
        /// Where to fetch it from.
        url: String,
        /// The folder to put it in, made when it is not there; the usual folder for clones when nothing.
        #[serde(default)]
        under: Option<String>,
    },
    /// Tells the server whether this client can run the browser's tools for agents; the server sends an agent's call to a client that can.
    BrowserAvailable {
        /// Whether it can.
        available: bool,
    },
    /// What a call the server sent with `browser_call` came to.
    BrowserResult {
        /// The call.
        call: u64,
        /// Whether the tool worked.
        ok: bool,
        /// What it says: the result, or why it failed.
        text: String,
        /// A picture the tool took as PNG, or nothing when it took none.
        #[serde(default, with = "crate::bytes")]
        image: Vec<u8>,
    },
    /// Keeps `key` as the API key of the agent, for an agent signed in with one, or forgets the saved key when `key` is nothing.
    SaveKey {
        /// The agent, by its id.
        agent: String,
        /// The key, or nothing to forget the one saved.
        #[serde(default)]
        key: Option<String>,
        /// The added account the key belongs to, by id, or nothing for the agent's own login.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<String>,
    },
    /// Signs the agent out of its default login, forgetting the login or key kept for it in the harness's own folder.
    SignOut {
        /// The agent, by its id.
        agent: String,
    },
    /// Answers the trust request a session's agent made. A verdict that is recorded for the repository, `Always` or `Reject`, also answers the requests the server's other sessions of the same repository are waiting on.
    Trust {
        /// The session.
        session: u64,
        /// The request, by the number the agent put it under.
        ticket: u64,
        /// What the reader decided.
        verdict: pm_harness::Verdict,
    },
    /// The sessions the server holds whose titles or conversations hold every word of a query, best first.
    SearchChats {
        /// What is looked for: words that must each be found, ignoring case.
        query: String,
        /// How many sessions to answer at most; a default the server picks when nothing.
        #[serde(default)]
        limit: Option<usize>,
    },
    /// The newest pull request of a branch, open or not, with its checks and review, from the code host the repository the folder is a clone of is on, and which host that is.
    PullRequest {
        /// The folder.
        directory: String,
        /// The branch.
        branch: String,
    },
    /// Pushes a branch or acts on its pull request: `push`, `create`, `create_draft`, `update`, `ready`, `merge`, `squash`, `rebase`, `reopen` or `delete_branch`.
    PullRequestAction {
        /// The folder, which has the branch checked out.
        directory: String,
        /// The branch.
        branch: String,
        /// The branch it was made from, which a new pull request is to be merged into; the repository's default branch when nothing.
        #[serde(default)]
        base: Option<String>,
        /// What to do.
        action: String,
        /// The title a new pull request is given; the first commit's subject when empty.
        #[serde(default)]
        title: String,
        /// The steps of the session's plan, listed in the body drafted for `create`, `create_draft` and `update`.
        #[serde(default)]
        plan: Vec<String>,
    },
    /// The model servers declared on the server's machine: OpenAI-compatible servers each offered as an agent of its own, without their keys.
    ModelServers,
    /// Adds a model server, or replaces the one with the same id, on the server's machine; answered with the servers as they then stand.
    SaveModelServer {
        /// The server. Without `api_key` it keeps the key saved for its id, and with an empty one it has none.
        server: pm_harness::ModelServer,
    },
    /// Takes the model server `id` off the server's machine; answered with the servers left.
    RemoveModelServer {
        /// The id of the server.
        id: String,
    },
    /// The models a model server offers, saved or not, asked of it now: those it was given, or those it lists.
    FindModels {
        /// The server to ask. Without `api_key` it is asked with the key saved for its id.
        server: pm_harness::ModelServer,
    },
    /// Makes `change` to the model slots, when there is one, then reads the slots and the presets; answered with `model_slots`. With a `session` whose agent runs, it goes through that agent's conversation, which also sees the trusted project's file; otherwise only the user's file and the environment are seen, and a change to the project's file fails.
    ModelSlots {
        /// The session whose conversation is asked, when there is one.
        #[serde(default)]
        session: Option<u64>,
        /// The change to make first.
        #[serde(default)]
        change: Option<pm_harness::SlotChange>,
    },
    /// What the browser remembers of sites, kept by this server for the reader's windows; answered with `browser_sites`.
    BrowserSites,
    /// Records a visit to the web address `url`, called `title`; answered with `done`. Other clients hear of it with `browser_sites_changed`. A visit sent again with the same `id` is counted once.
    BrowserVisited {
        /// The address.
        url: String,
        /// The title the page had, or nothing to keep the one remembered.
        #[serde(default)]
        title: String,
        /// The client's name for this visit, unique to it, so that sending it again after a lost connection does not count it twice; nothing counts every request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Gives the remembered visit to `url` the title `title`, which the page reported after it loaded; answered with `done`.
    BrowserTitled {
        /// The address.
        url: String,
        /// The title.
        title: String,
    },
    /// Remembers the zoom the reader gave the origin of the web address `url`, in percent, 100 forgetting it; answered with `done`.
    SetSiteZoom {
        /// An address on the site.
        url: String,
        /// The zoom, in percent.
        percent: u32,
    },
    /// The files the server keeps about its own health, for a bug report: the facts about its build and machine, and its crash log when it has one; answered with `diagnostics`.
    Diagnostics,
    /// How the sessions of the project in a folder went, and what keeps going wrong in them; answered with `insights`.
    Insights {
        /// The project's folder.
        directory: String,
    },
    /// How every session the server holds went, across all projects; answered with `insights`.
    AllInsights,
    /// The sessions whose traces the server keeps; answered with `trace_sessions`.
    TraceSessions,
    /// The spans of the trace of one session; answered with `trace_spans`.
    TraceSpans {
        /// The session's number.
        session: u64,
    },
    /// The traces of some sessions as one file of JSON lines, one span a line, each with its session; answered with `exported_traces`.
    ExportTraces {
        /// The sessions' numbers; every session with a trace when empty.
        sessions: Vec<u64>,
    },
    /// Deletes the traces of some sessions, leaving their histories; answered with `done`.
    DeleteTraces {
        /// The sessions' numbers; every session with a trace when empty.
        sessions: Vec<u64>,
    },
    /// Says what the reader thought of the reply to the reader's turn `turn` of a session, kept in the session's trace; answered with `done`.
    RateTurn {
        /// The session.
        session: u64,
        /// The turn, by how many of the reader's turns came before it.
        turn: u64,
        /// Whether the reply was good.
        good: bool,
        /// What the reader said about it.
        #[serde(default)]
        note: Option<String>,
    },
    /// What the last audit of a folder's dependencies found; answered with `dependency_audit`.
    DependencyAudit {
        /// The folder.
        directory: String,
    },
    /// Whether phones may connect, and the ones paired; answered with `phones`. This and the other requests about phones fail when a phone asks them.
    Phones,
    /// Lets phones connect, or stops listening for them and hangs up on those connected; answered with `phones`.
    AllowPhones {
        /// Whether they may.
        allowed: bool,
    },
    /// Lets phones connect and makes a code that pairs one phone, in place of the code before; answered with `phone_pairing`.
    PairPhone,
    /// Forgets a paired phone, which is hung up on and not let in again; answered with `phones`.
    ForgetPhone {
        /// Its number.
        phone: u64,
    },
    /// Sets the relay phones on other networks find the server at, which connected phones are told of; answered with `phones`.
    SetPhoneRelay {
        /// Its address, such as `relay.example.com`; empty keeps phones to the server's own networks.
        address: String,
        /// The password it asks for, empty when it asks for none.
        #[serde(default)]
        password: String,
    },
}

impl Request {
    /// The revision of the protocol this request came with; a server at an earlier one does not know it.
    pub fn revision(&self) -> u32 {
        match self {
            Self::Earlier { .. }
            | Self::Phones
            | Self::AllowPhones { .. }
            | Self::PairPhone
            | Self::ForgetPhone { .. }
            | Self::SetPhoneRelay { .. } => 1,
            _ => 0,
        }
    }
}

#[cfg(test)]
/// Tests for how requests are written.
mod tests {
    use super::*;

    /// A server described with every field of the requests about model servers.
    fn gateway() -> pm_harness::ModelServer {
        pm_harness::ModelServer {
            id: "gateway".to_owned(),
            label: Some("Gateway".to_owned()),
            base_url: "http://localhost:8000/v1".to_owned(),
            wire: pm_harness::ServerWire::Responses,
            api_key_env: vec!["GATEWAY_KEY".to_owned()],
            api_key: Some("secret".to_owned()),
            has_api_key: false,
            headers: Vec::new(),
            default_model: None,
            models: vec!["qwen3-coder".to_owned()],
            replay_reasoning: false,
        }
    }

    /// Every request about model servers is written under its own name and read back as it was.
    #[test]
    fn model_server_requests_round_trip() {
        for (request, name) in [
            (Request::ModelServers, "model_servers"),
            (
                Request::SaveModelServer { server: gateway() },
                "save_model_server",
            ),
            (
                Request::RemoveModelServer {
                    id: "gateway".to_owned(),
                },
                "remove_model_server",
            ),
            (Request::FindModels { server: gateway() }, "find_models"),
        ] {
            let text = serde_json::to_string(&request).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(value["request"], name);
            assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        }
        let saved = serde_json::to_value(Request::SaveModelServer { server: gateway() }).unwrap();
        assert_eq!(saved["server"]["wire"], "responses");
    }

    /// The request to delete a session for good is written under its own name and read back as it was.
    #[test]
    fn deleting_a_session_round_trips() {
        let request = Request::DeleteSession { session: 7 };
        let text = serde_json::to_string(&request).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["request"], "delete_session");
        assert_eq!(value["session"], 7);
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    }

    /// A request about the model slots is written under its own name with its change, and read back as it was; one without a session or change reads as asking for the slots alone.
    #[test]
    fn model_slot_requests_round_trip() {
        let request = Request::ModelSlots {
            session: Some(4),
            change: Some(pm_harness::SlotChange::Set {
                name: "fast".to_owned(),
                scope: pm_harness::SlotScope::Project,
                model: Some("claude/haiku:low".to_owned()),
                backups: vec!["openai/gpt-5-mini".to_owned()],
                provider: Some("codex".to_owned()),
            }),
        };
        let text = serde_json::to_string(&request).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["request"], "model_slots");
        assert_eq!(value["change"]["set"]["scope"], "Project");
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        let bare: Request = serde_json::from_str(r#"{"request":"model_slots"}"#).unwrap();
        assert_eq!(
            bare,
            Request::ModelSlots {
                session: None,
                change: None
            }
        );
    }

    /// Every request about the browser's sites is written under its own name and read back as it was, and a visit without a title reads as one with an empty title.
    #[test]
    fn browser_site_requests_round_trip() {
        for (request, name) in [
            (Request::BrowserSites, "browser_sites"),
            (
                Request::BrowserVisited {
                    url: "https://docs.rs/".to_owned(),
                    title: "Docs.rs".to_owned(),
                    id: Some("v1".to_owned()),
                },
                "browser_visited",
            ),
            (
                Request::BrowserTitled {
                    url: "https://docs.rs/".to_owned(),
                    title: "Docs.rs".to_owned(),
                },
                "browser_titled",
            ),
            (
                Request::SetSiteZoom {
                    url: "https://docs.rs/".to_owned(),
                    percent: 125,
                },
                "set_site_zoom",
            ),
        ] {
            let text = serde_json::to_string(&request).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(value["request"], name);
            assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        }
        let bare: Request =
            serde_json::from_str(r#"{"request":"browser_visited","url":"https://a.example/"}"#)
                .unwrap();
        assert_eq!(
            bare,
            Request::BrowserVisited {
                url: "https://a.example/".to_owned(),
                title: String::new(),
                id: None,
            }
        );
    }
}
