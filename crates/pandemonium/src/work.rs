//! The work behind the screen: asking the servers to run the agents and the git operations, and taking in what they answer.

use pm_components::events::Event;
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::model::Model;
use pm_client::{Client, Incoming};
use pm_components::adder::{Found, Kind};
use pm_components::figures::Drawing;
use pm_components::git_controls::GRAPH_LIMIT;
use pm_components::settings_phones::PhoneOrder;
use pm_components::tree_actions::EntryChange;
use pm_harness::{Discovery, Event as HarnessEvent};
use pm_pages::{Outgoing, Screen, WorkspaceState};
use pm_protocol::{Attachment, Login, Request, Response, Target};
use rustle::ImageData;

use crate::view::View;

mod bug_report;
pub(crate) mod code;
mod debug;
mod import;
mod machine;
pub(crate) mod picture;
mod tasks;
mod traces;
mod watch;

/// The count of files asked for in a listing: more than any folder holds, so every file is listed, and small enough for a server of any word size to read.
const FILE_LIMIT: usize = u32::MAX as usize;

/// How long the agents' answer about what the reader can change, the models among it, is used before they are asked again.
const REDISCOVER_AFTER: Duration = Duration::from_secs(10 * 60);

/// What failing to carry out `change` is called.
fn entry_failure(change: &EntryChange) -> &'static str {
    match change {
        EntryChange::Create { folder: true, .. } => "make the folder",
        EntryChange::Create { folder: false, .. } => "make the file",
        EntryChange::Rename { .. } => "rename it",
        EntryChange::Copy { .. } => "copy it",
        EntryChange::Remove { .. } => "delete it",
        EntryChange::Import { .. } => "bring it in",
    }
}

/// The request that carries out `change` in `directory`.
fn entry_request(change: EntryChange, directory: String) -> Request {
    match change {
        EntryChange::Create { path, folder } => Request::CreateEntry {
            directory,
            path,
            folder,
        },
        EntryChange::Rename { from, to } => Request::RenameEntry {
            directory,
            from,
            to,
        },
        EntryChange::Copy { from, into } => Request::CopyEntry {
            directory,
            from,
            into,
        },
        EntryChange::Remove { path } => Request::RemoveEntry { directory, path },
        EntryChange::Import { path, data } => Request::ImportFile {
            directory,
            path,
            data,
        },
    }
}

/// A machine the servers run on: nothing for this one, or how a project's address names another.
pub(crate) type Host = Option<String>;

/// Whether `url` is what a server may say a shell serves: the root of a port of `localhost` over plain HTTP, nothing a server could use to send the browser elsewhere.
fn is_served_address(url: &str) -> bool {
    url.strip_prefix("http://localhost:")
        .and_then(|rest| rest.strip_suffix('/'))
        .is_some_and(|port| {
            port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|port| port != 0)
        })
}

/// What a thread that did some of the work reports back.
enum Job {
    /// The picture at this path was decoded, when it is one.
    Previewed(String, Option<ImageData>),
    /// The picture file of the session at this position, at this path, and whether it was read from the last commit, was decoded, or could not be.
    Pictured(usize, String, bool, Result<ImageData, String>),
    /// The text of the vector picture of the session at this position, at this path, and whether it was read from the last commit, was drawn, or could not be.
    Drawn(usize, String, bool, Result<ImageData, String>),
    /// The figure kept under this key was drawn or decoded, or could not be.
    Figure(u64, Result<Drawing, String>),
    /// The server on this machine was found or reached, or could not be.
    Server(Host, Result<Target, String>),
    /// The server of this machine is being brought up, and has got this far.
    Starting(Host, String),
    /// The grammar of the language with this folder name was compiled, or could not be.
    Grammar(String, Result<(), String>),
    /// The downloaded update was put in place and the new version started, or it could not be.
    Installed(Result<(), String>),
    /// The files and folders of this machine to bring into the folder of the session at this position were read.
    Gathered(usize, import::Gathered),
}

/// What is to be done with the answer to a request.
#[derive(Clone, Debug)]
enum Pending {
    /// Nothing: the answer only matters if it says the request failed.
    Nothing,
    /// Whether the server took on continuing the chat with this number in a project.
    Continue(u64),
    /// What the server on this machine keeps for the work the servers do.
    MachineSettings,
    /// The newest release on a channel.
    LatestRelease,
    /// The update the reader asked for, being downloaded.
    Update,
    /// The tool servers every agent is started with.
    McpServers,
    /// What the sessions of the server on this machine used over this many days.
    Usage(Host, u32),
    /// The phones paired with the server of one machine, or what came of changing them.
    Phones(Host),
    /// Which sessions keep a trace.
    TraceSessions,
    /// The spans of this session's trace.
    TraceSpans(u64),
    /// How every session went.
    AllInsights,
    /// Traces as one file, to save on this machine.
    ExportTraces,
    /// Whether traces were deleted.
    DeleteTraces,
    /// The files the server of this machine keeps about its own health, for the bug report being gathered.
    Diagnostics(Host),
    /// The model servers declared on this machine's server, as they stand after a change or as they were asked for.
    ModelServers,
    /// What the browser remembers of sites, kept by the server on this machine, from the fetch with this number.
    BrowserSites(u64),
    /// The change to sites with this number was sent, kept until the server acknowledges it.
    SiteChange(u64),
    /// The model slots and presets, after a change to them or not.
    ModelSlots,
    /// The models a model server offers, asked for under this ticket.
    FoundModels(u64),
    /// The tool servers the public registry offered for this search.
    Tools(String),
    /// The agent with this id told what it lets the reader change.
    Discover(Host, String),
    /// The provider of the agent at this position said how much of the account's allowance is used, or did not.
    Allowance(usize, Option<String>),
    /// The agent at this position was signed in, or could not be.
    SignIn(usize, Option<String>),
    /// A session's agent was signed in again, or could not be.
    SignInSession,
    /// What the agent at the second position is given in the project at the first.
    Library(Option<usize>, usize),
    /// The tools the agent at the second position is given on the machine of the project at the first.
    ToolSets(Option<usize>, usize),
    /// A new customization was written for the project at this position, or could not be.
    Created(Option<usize>),
    /// The sessions the server of this machine holds.
    Sessions(Host),
    /// The files listed for this key.
    Files(String),
    /// The branches of the project at this position.
    Branches(usize),
    /// How the sessions of the project at this position went.
    Insights(usize),
    /// The submodules of the project at this position.
    Submodules(usize),
    /// What the last audit of the dependencies of this folder found.
    DependencyAudit(String),
    /// Whether the folder of the project at this position holds a `devcontainer.json`.
    DevContainer(usize),
    /// What the submodules of the folder of the session at this position have checked out.
    SubmoduleHeads(usize),
    /// Who an agent is signed in as, and which login that names.
    Identity(usize, Option<String>),
    /// The session at this position was started.
    Start(usize),
    /// The session with this number on the server answering was asked to close.
    Close(u64),
    /// The session with this number on the server answering was asked to delete itself for good.
    Delete(u64),
    /// The folder of the session at this position was looked at.
    Inspect(usize),
    /// What the folder of the session at this position is, and where it stands.
    Standing(usize),
    /// The diffs of these files of the session at this position were asked for.
    Diffs(usize, Vec<String>),
    /// Files of the session at this position were staged or unstaged.
    Stage(usize),
    /// A commit was made in the folder of the session at this position.
    Commit(usize, bool),
    /// The remote answered the session at this position, which asked it to fetch, pull, push or sync.
    Remote(usize),
    /// The newest pull request of the branch of the session at this position.
    PullRequest(usize),
    /// The server acted on the pull request of the branch of the session at this position.
    PullRequestActed(usize),
    /// What the controls over branches and remotes asked about the repository of the session at this position, and the branch they asked about.
    BranchInfo(usize, Option<String>),
    /// The commits of the repository of the session at this position.
    Log(usize),
    /// The stashes of the repository of the session at this position.
    Stashes(usize),
    /// Something was done to the files or branches of the folder of the session at this position, with what failing at it is called.
    Git(usize, &'static str),
    /// A file or folder of the folder of the session at this position was made, renamed, copied or removed, with what failing at it is called.
    Entry(usize, &'static str),
    /// One of the files brought into the folder of the session at this position was written, or an empty folder among them made.
    Imported(usize),
    /// A file of the folder of the session at this position was written, at this path.
    Write(usize, String),
    /// The branches of the folder of the session at this position.
    SessionBranches(usize),
    /// The file of the session at this position, at this path, and whether it was read from the last commit.
    ReadFile(usize, String, bool),
    /// The bytes of the picture file of the session at this position, at this path, and whether they were read from the last commit.
    ReadPicture(usize, String, bool),
    /// The bytes of the figure of markdown kept under this key.
    Figure(u64),
    /// A session was branched off the session at this position.
    Fork(usize),
    /// The session at this position went back, with what its failing is called.
    Back(usize, &'static str),
    /// The shell of the tab with this name was started, or could not be.
    OpenTerminal(u64),
    /// The shells the server of this machine holds.
    Terminals(Host),
    /// The GitHub accounts the panel for adding a project is waiting to list.
    Owners,
    /// The GitHub repositories of this account the panel for adding a project is waiting to list.
    Repositories(String),
    /// The folders inside this folder, which the panel for adding a project waits to list.
    Folders(String),
    /// A repository the panel for adding a project asked to have cloned.
    Added,
    /// The grammar of a language, asked for by this name.
    Grammar(String),
    /// The file of the session at this position, at this path, was opened for its language server.
    Opened(usize, String),
    /// What could be written in the file of the session at this position, at this path, as asked at this version.
    Completions(usize, String, i32),
    /// What the language server adds to a completion of a file of a session, by position and path.
    CompletionResolved(usize, String),
    /// What the language server says about this place of the file of the session at this position, at this path.
    Hovered(usize, String, pm_protocol::Position),
    /// The extensions the server on this machine can install.
    Extensions,
    /// What the extension package in this folder carries and asks to be allowed.
    ExtensionPreview(String),
    /// What the extensions of the server of this machine bring that the window uses itself.
    ExtensionAssets(Host),
    /// What a command an extension brings came to, to tell in this session.
    ExtensionCommand(Option<usize>),
    /// The places looked for from a place in a file of the session at this position.
    Definitions(usize, pm_protocol::Seek),
    /// Who last changed this line of the file of the session at this position, at this path.
    Blame(usize, String, usize),
    /// What is wrong with the files of the project of the session at this position.
    Problems(usize),
    /// The symbols of the project of the session at this position matching this query.
    Symbols(usize, String),
    /// The sessions whose titles or conversations hold this query, as the server of one machine found them.
    Chats(String),
    /// The file of the session at this position, at this path, as the last commit holds it.
    Base(usize, String),
    /// Where the thing at a place of the file of the session at this position, at this path and version, is used.
    Highlights(usize, String, i32),
    /// The signature of the call a place of the file of the session at this position, at this path and version, is in.
    Signature(usize, String, i32),
    /// The hits of a search of the project of the session at this position for a text, matching case or not, as a regular expression or not.
    ProjectSearch(usize, String, bool, bool),
    /// What each name of the file of the session at this position, at this path and version, is.
    SemanticTokens(usize, String, i32, Option<pm_protocol::Span>),
    /// What to show inside the lines of the file of the session at this position, at this path and version.
    InlayHints(usize, String, i32),
    /// Which stretches of the file of the session at this position, at this path and version, lead somewhere when pressed.
    DocumentLinks(usize, String, i32),
    /// Where a link of the file of the session at this position leads.
    LinkResolved(usize),
    /// How the colour can be written in the file of the session at this position, at this path.
    ColorPresentations(usize, String, [u8; 4]),
    /// Which stretches of the file of the session at this position, at this path and version, spell a colour.
    Colors(usize, String, i32),
    /// Which names of the file of the session at this position, at this path and version, to show the values of while a program is paused.
    InlineValues(usize, String, i32),
    /// What to show at the end of the lines of the file of the session at this position, at this path and version.
    CodeLenses(usize, String, i32),
    /// What pressing a lens of a file of the session at this position came to.
    LensPressed(usize),
    /// What the language server says can be renamed at the place of the file of the session at this position.
    RenameTarget(usize),
    /// The edits that rename something across the project of the session at this position.
    Renamed(usize),
    /// The changes the language server offers for the file of the session at this position, at this path.
    CodeActions(usize, String),
    /// How many changes the language server offers at the caret of the file of the session at this position, at this path, version and line.
    Lightbulb(usize, String, i32, usize),
    /// A file of the session at this position, at the second path, as the folder holds it, to compare with the file at the first path, as saved when true.
    Compared(usize, String, String, bool),
    /// The edits a change the language server offered makes across the project of the session at this position.
    TookAction(usize),
    /// The changes of one kind the language server offers for a whole file, one step of a run of them.
    SourceOffered(pm_components::source_actions::SourceStep),
    /// The edits one of those changes makes across the project.
    SourceTaken(pm_components::source_actions::SourceStep),
    /// The web address of a file or a line, opened in the browser when true and copied otherwise.
    Permalink(bool),
    /// The commits that changed the file of the session at this position, at this path.
    FileHistory(usize, String),
    /// A file of the session at this position as a commit left it, shown under this name.
    Revision(usize, String),
    /// The states the file of the session at this position, at this path, was saved in.
    LocalHistory(usize, String),
    /// A state the file of the session at this position, at this path, was saved in, saved this long ago.
    Version(usize, String, String),
    /// The versions of the conflicted file of the session at this position, at this path.
    Conflict(usize, String),
    /// The files a commit or a branch changed in the folder of the session at this position, or its agent during the reader's turn given, shown under this name.
    Revisions(usize, String, Option<u64>),
    /// The edits that format the file of the session at this position, at this path and version, and whether it is written afterwards.
    Formatted(usize, String, i32, bool),
    /// What the folder of the session at this position can be debugged as.
    DebugScenarios(usize),
    /// The programs a debugger can attach to on the machine of the session at this position.
    DebugProcesses(usize),
    /// The program debugged for the session at this position was started.
    DebugStarted(usize),
    /// What the folder of the session at this position can be built, tested and run with.
    Tasks(usize),
    /// The tasks that can run the place of a file whose button was pressed in the session at this position.
    RunnableTasks(usize),
    /// The toolchains installed on the machine of the session at this position.
    Toolchains(usize),
    /// The programs the server of this machine debugs.
    Debugs(Host),
    /// A program the server still debugs, picked up for the session at this position.
    DebugWatched(usize),
    /// The program with this number, which the window shows, watched again after the connection was made anew.
    DebugRewatched(u64),
    /// Which blocks of the file of the session at this position, at this path and version, can be folded.
    FoldingRanges(usize, String, i32),
    /// Which stretches of the file of the session at this position, at this path and version, are edited together with the one at a place.
    LinkedRanges(usize, String, i32),
}

impl Pending {
    /// Whether a git operation should animate the source control controls; routine reads refresh their data quietly.
    fn is_git(&self) -> bool {
        matches!(
            self,
            Self::Stage(_) | Self::Commit(..) | Self::Git(..) | Self::Remote(_)
        )
    }
}

#[cfg(test)]
/// Regression checks for visible request progress.
mod tests {
    use super::{Pending, SiteChange, SitesCopy, settle_sites};
    use pm_protocol::{BrowserSites, Request};

    /// A zoom change to the site of `url`.
    fn zoom(url: &str, percent: u32) -> SiteChange {
        SiteChange::Zoom {
            url: url.to_owned(),
            percent,
        }
    }

    /// An answer to a fetch that a later one superseded is ignored, and the changes made meanwhile are kept for the latest answer.
    #[test]
    fn superseded_fetch_answers_are_ignored() {
        let mut copy = SitesCopy::default();
        let first = copy.fetch();
        assert_eq!(copy.change(zoom("https://a.com/", 150)), None);
        let second = copy.fetch();
        assert_ne!(first, second);
        assert_eq!(copy.change(zoom("https://b.com/", 80)), None);
        assert!(copy.fetched(first, BrowserSites::default()).is_none());
        assert!(!copy.loaded);
        assert_eq!(copy.sites.zoom_of("https://a.com/"), Some(150));
        let requests = copy.fetched(second, BrowserSites::default()).unwrap();
        assert!(copy.loaded);
        assert_eq!(requests.len(), 2);
        assert_eq!(copy.sites.zoom_of("https://a.com/"), Some(150));
        assert_eq!(copy.sites.zoom_of("https://b.com/"), Some(80));
    }

    /// A refetch on reconnect without a disconnect first still queues changes made while it is in flight, so its answer cannot erase them.
    #[test]
    fn refetch_while_loaded_keeps_newer_changes() {
        let mut copy = SitesCopy::default();
        let first = copy.fetch();
        assert_eq!(
            copy.fetched(first, BrowserSites::default()),
            Some(Vec::new())
        );
        assert!(copy.change(zoom("https://a.com/", 150)).is_some());
        let again = copy.fetch();
        assert!(!copy.loaded);
        assert_eq!(copy.change(zoom("https://b.com/", 80)), None);
        let mut stale = BrowserSites::default();
        stale.set_zoom("https://a.com/", 150);
        let requests = copy.fetched(again, stale).unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(copy.sites.zoom_of("https://a.com/"), Some(150));
        assert_eq!(copy.sites.zoom_of("https://b.com/"), Some(80));
    }

    /// Changes pushed by the server replace the copy only once it is loaded.
    #[test]
    fn pushed_sites_wait_for_the_copy_to_load() {
        let mut copy = SitesCopy::default();
        let mut pushed = BrowserSites::default();
        pushed.set_zoom("https://a.com/", 150);
        copy.pushed(pushed.clone());
        assert_eq!(copy.sites.zoom_of("https://a.com/"), None);
        let fetch = copy.fetch();
        copy.fetched(fetch, BrowserSites::default());
        copy.pushed(pushed);
        assert_eq!(copy.sites.zoom_of("https://a.com/"), Some(150));
        copy.lost();
        assert!(!copy.loaded);
    }

    /// Changes made before the server's copy of sites came are made again on top of it and sent, while those it already holds are not sent again.
    #[test]
    fn changes_made_while_waiting_survive_the_fetched_sites() {
        let mut fetched = BrowserSites::default();
        fetched.visited("https://docs.rs/", "Docs", 1);
        fetched.set_zoom("https://example.com/", 150);
        let queued = vec![
            SiteChange::Visited {
                url: "https://crates.io/".to_owned(),
                title: "Crates".to_owned(),
                at: 2,
                id: "v1".to_owned(),
            },
            SiteChange::Zoom {
                url: "https://example.com/a".to_owned(),
                percent: 150,
            },
            SiteChange::Zoom {
                url: "https://docs.rs/x".to_owned(),
                percent: 80,
            },
        ];
        let queued = queued.into_iter().map(|change| (change, 0)).collect();
        let (sites, changes) = settle_sites(fetched, queued);
        let requests: Vec<Request> = changes.iter().map(|(change, _)| change.request()).collect();
        assert_eq!(sites.visits.len(), 2);
        assert_eq!(sites.zoom_of("https://docs.rs/"), Some(80));
        assert_eq!(sites.zoom_of("https://example.com/"), Some(150));
        assert_eq!(requests.len(), 2);
        assert!(
            matches!(&requests[0], Request::BrowserVisited { url, id: Some(id), .. } if url == "https://crates.io/" && id == "v1")
        );
        assert!(matches!(
            requests[1],
            Request::SetSiteZoom { percent: 80, .. }
        ));
    }

    /// A change sent but never acknowledged is sent again, with the same visit id, after the next fetch, while an acknowledged one is not.
    #[test]
    fn unacknowledged_changes_are_sent_again_after_a_reconnect() {
        let mut copy = SitesCopy::default();
        let first = copy.fetch();
        copy.fetched(first, BrowserSites::default());
        let (acked, _) = copy
            .change(SiteChange::Visited {
                url: "https://a.com/".to_owned(),
                title: "A".to_owned(),
                at: 1,
                id: "a".to_owned(),
            })
            .unwrap();
        copy.acknowledged(acked);
        copy.change(SiteChange::Visited {
            url: "https://b.com/".to_owned(),
            title: "B".to_owned(),
            at: 2,
            id: "b".to_owned(),
        })
        .unwrap();
        copy.change(zoom("https://c.com/", 150)).unwrap();
        copy.lost();
        let again = copy.fetch();
        let mut server = BrowserSites::default();
        server.visited("https://a.com/", "A", 1);
        server.set_zoom("https://c.com/", 150);
        let resent = copy.fetched(again, server).unwrap();
        assert_eq!(resent.len(), 1);
        assert!(matches!(&resent[0].1, Request::BrowserVisited { id: Some(id), .. } if id == "b"));
        copy.acknowledged(resent[0].0);
        assert!(copy.sent.is_empty());
    }

    /// A visit the server recorded before its acknowledgement was lost shows once in the window's copy and is not sent again, since the server's copy holds its id.
    #[test]
    fn a_visit_the_server_already_holds_is_not_counted_again() {
        let mut copy = SitesCopy::default();
        let first = copy.fetch();
        copy.fetched(first, BrowserSites::default());
        copy.change(SiteChange::Visited {
            url: "https://a.com/".to_owned(),
            title: "A".to_owned(),
            at: 1,
            id: "a".to_owned(),
        })
        .unwrap();
        copy.lost();
        let again = copy.fetch();
        let mut server = BrowserSites::default();
        server.visited_as("https://a.com/", "A", 1, Some("a"));
        let resent = copy.fetched(again, server).unwrap();
        assert!(resent.is_empty());
        assert_eq!(copy.sites.visits[0].count, 1);
    }

    /// A change the server refuses is sent again after the next fetch, and dropped once it was refused as often as allowed.
    #[test]
    fn a_change_refused_too_often_is_dropped() {
        let mut copy = SitesCopy::default();
        let first = copy.fetch();
        copy.fetched(first, BrowserSites::default());
        let (mut sent, _) = copy.change(zoom("https://a.com/", 150)).unwrap();
        for _ in 1..super::SITE_CHANGE_TRIES {
            assert_eq!(copy.refused(sent), None);
            let again = copy.fetch();
            let resent = copy.fetched(again, BrowserSites::default()).unwrap();
            assert_eq!(resent.len(), 1);
            sent = resent[0].0;
        }
        assert_eq!(copy.refused(sent), Some(zoom("https://a.com/", 150)));
        assert!(copy.sent.is_empty());
        let again = copy.fetch();
        assert!(
            copy.fetched(again, BrowserSites::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(copy.refused(sent), None);
    }

    /// Background reads leave icons steady while operations still advertise their progress.
    #[test]
    fn git_progress_ignores_background_reads() {
        for pending in [
            Pending::Inspect(0),
            Pending::Standing(0),
            Pending::Diffs(0, Vec::new()),
            Pending::Log(0),
            Pending::Stashes(0),
            Pending::SessionBranches(0),
        ] {
            assert!(!pending.is_git());
        }
        for pending in [
            Pending::Stage(0),
            Pending::Commit(0, false),
            Pending::Git(0, "Switching branch…"),
            Pending::Remote(0),
        ] {
            assert!(pending.is_git());
        }
    }
}

/// Something done to a shell before the server said which shell it is, kept until it does.
#[derive(Clone, Debug)]
enum Held {
    /// Bytes typed.
    Input(Vec<u8>),
    /// The window's new size, as columns and rows.
    Resize(u16, u16),
    /// The tab was closed.
    Close,
    /// The shell was pinned to the project folder given, or unpinned when it is nothing.
    Pin(Option<String>),
}

/// A change the reader made to what the browser remembers of sites, kept while the window's copy waits for the server's so that it is made again on top of it and only then sent.
#[derive(Clone, Debug, PartialEq)]
enum SiteChange {
    /// A visit to `url`, called `title`, at `at` seconds since the Unix epoch, named `id` so that the server counts it once however often it is sent.
    Visited {
        /// The web address visited.
        url: String,
        /// The page's title.
        title: String,
        /// When, in seconds since the Unix epoch.
        at: u64,
        /// The window's name for this visit, unique to it.
        id: String,
    },
    /// The title `title` a page at `url` reported after it loaded.
    Titled {
        /// The web address.
        url: String,
        /// The page's title.
        title: String,
    },
    /// The zoom `percent` of the site of `url`.
    Zoom {
        /// An address on the site.
        url: String,
        /// The zoom, in percent.
        percent: u32,
    },
}

impl SiteChange {
    /// Makes the change to `sites`, saying whether it changed anything.
    fn apply(&self, sites: &mut pm_protocol::BrowserSites) -> bool {
        match self {
            Self::Visited { url, title, at, id } => sites.visited_as(url, title, *at, Some(id)),
            Self::Titled { url, title } => sites.titled(url, title),
            Self::Zoom { url, percent } => sites.set_zoom(url, *percent),
        }
    }

    /// The request that makes the change on the server.
    fn request(&self) -> Request {
        match self {
            Self::Visited { url, title, id, .. } => Request::BrowserVisited {
                url: url.clone(),
                title: title.clone(),
                id: Some(id.clone()),
            },
            Self::Titled { url, title } => Request::BrowserTitled {
                url: url.clone(),
                title: title.clone(),
            },
            Self::Zoom { url, percent } => Request::SetSiteZoom {
                url: url.clone(),
                percent: *percent,
            },
        }
    }
}

/// A name for a visit unique to it, from this process, the time and a counter, so that the server counts a visit sent again once.
fn visit_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{}-{nanos}-{next}", std::process::id())
}

/// How many times the server may refuse a change to sites before the window drops it.
const SITE_CHANGE_TRIES: u32 = 3;

/// Makes the changes `queued`, each with how many times the server refused it, again on top of `fetched`, what the server answered, giving the window's new copy and the changes that still change something, to send.
fn settle_sites(
    mut fetched: pm_protocol::BrowserSites,
    queued: Vec<(SiteChange, u32)>,
) -> (pm_protocol::BrowserSites, Vec<(SiteChange, u32)>) {
    let changes = queued
        .into_iter()
        .filter(|(change, _)| change.apply(&mut fetched))
        .collect();
    (fetched, changes)
}

/// The window's copy of what the browser remembers of sites, kept by the server on this machine, with the fetch in flight numbered so that only the latest answer is taken, and each change sent kept until the server acknowledges it.
#[derive(Debug, Default)]
struct SitesCopy {
    /// The copy, which the address bar suggests from as the reader types.
    sites: pm_protocol::BrowserSites,
    /// Whether the server was ever asked for its copy.
    asked: bool,
    /// Whether the copy holds the answer to the latest fetch.
    loaded: bool,
    /// The changes the reader made since the latest fetch was issued, made again on top of its answer and sent once it comes.
    queued: Vec<(SiteChange, u32)>,
    /// The number of the latest fetch; answers to earlier ones are ignored.
    fetching: u64,
    /// The changes sent that the server has not acknowledged yet, by their number, made again and sent again after the next fetch.
    sent: std::collections::BTreeMap<u64, (SiteChange, u32)>,
    /// The number of the latest change sent.
    sending: u64,
}

impl SitesCopy {
    /// Starts a new fetch, superseding any in flight, and gives its number; changes are queued until its answer comes, after the changes sent but not acknowledged.
    fn fetch(&mut self) -> u64 {
        self.asked = true;
        self.loaded = false;
        self.fetching += 1;
        let unacknowledged = std::mem::take(&mut self.sent).into_values();
        self.queued = unacknowledged
            .chain(std::mem::take(&mut self.queued))
            .collect();
        self.fetching
    }

    /// Keeps `change`, which the server refused `refusals` times, until the server acknowledges it, giving its number with the request that sends it.
    fn send(&mut self, change: SiteChange, refusals: u32) -> (u64, Request) {
        self.sending += 1;
        let request = change.request();
        self.sent.insert(self.sending, (change, refusals));
        (self.sending, request)
    }

    /// Makes `change` in the copy, giving the number and request to send now when the copy is loaded; otherwise it is queued for the latest fetch's answer.
    fn change(&mut self, change: SiteChange) -> Option<(u64, Request)> {
        if !change.apply(&mut self.sites) {
            return None;
        }
        if self.loaded {
            return Some(self.send(change, 0));
        }
        self.queued.push((change, 0));
        None
    }

    /// Forgets the change numbered `sent`, which the server acknowledged.
    fn acknowledged(&mut self, sent: u64) {
        self.sent.remove(&sent);
    }

    /// Counts a refusal of the change numbered `sent`, which is sent again after the next fetch until the server has refused it [`SITE_CHANGE_TRIES`] times, when it is dropped and given back.
    fn refused(&mut self, sent: u64) -> Option<SiteChange> {
        let (_, refusals) = self.sent.get_mut(&sent)?;
        *refusals += 1;
        if *refusals < SITE_CHANGE_TRIES {
            return None;
        }
        self.sent.remove(&sent).map(|(change, _)| change)
    }

    /// Takes `fetched`, the answer to fetch number `fetch`, giving the numbers and requests that send the queued changes, or nothing when a later fetch superseded it.
    fn fetched(
        &mut self,
        fetch: u64,
        fetched: pm_protocol::BrowserSites,
    ) -> Option<Vec<(u64, Request)>> {
        if fetch != self.fetching {
            return None;
        }
        let queued = std::mem::take(&mut self.queued);
        let (sites, changes) = settle_sites(fetched, queued);
        self.sites = sites;
        self.loaded = true;
        Some(
            changes
                .into_iter()
                .map(|(change, refusals)| self.send(change, refusals))
                .collect(),
        )
    }

    /// Takes `sites`, pushed by the server after another client changed them, when the copy is loaded.
    fn pushed(&mut self, sites: pm_protocol::BrowserSites) {
        if self.loaded {
            self.sites = sites;
        }
    }

    /// Marks the copy stale after the server went out of reach.
    fn lost(&mut self) {
        self.loaded = false;
    }
}

/// A browser tool an agent called, to be run on the tabs of its own session.
pub struct BrowserCall {
    /// The machine whose server the agent is on.
    pub host: Host,
    /// The server's number for the call.
    pub call: u64,
    /// The position of the session whose agent made it, or nothing when the window does not know the session, in which case the call is refused.
    pub session: Option<usize>,
    /// The tool, such as `browser_screenshot`.
    pub tool: String,
    /// What the agent gave it, as JSON text.
    pub arguments: String,
}

/// Where a session works and what it is made of.
struct Placement {
    /// The machine it is on.
    host: Host,
    /// The folder its agent works in.
    directory: String,
    /// Which agent runs it, by position.
    agent: usize,
    /// The branch its worktree was made from, when it has one of its own.
    base: Option<String>,
    /// The folder of the project it belongs to, empty for a chat, which belongs to none.
    repository: String,
    /// Whether it is a chat, which works in a scratch folder its server makes and has no git state to read.
    chat: bool,
    /// What it is called.
    title: String,
    /// The submodule its agent works in, or nothing for the project itself.
    submodule: Option<String>,
}

/// The folder `submodule` is in `directory`, or `directory` itself when there is none.
fn inside(directory: String, submodule: Option<&str>) -> String {
    match submodule {
        Some(submodule) => format!("{}/{submodule}", directory.trim_end_matches('/')),
        None => directory,
    }
}

/// The connection to the server of one machine, and what is waiting for its answers.
#[derive(Default)]
struct Link {
    /// The connection, once the server is reached.
    client: Option<Client>,
    /// Requests made before the server was reached.
    backlog: Vec<(Request, Pending)>,
    /// What to do with the answer to each request, by its id.
    waiting: HashMap<u64, Pending>,
}

/// The longest one look at what the servers reported may take, so a long history being replayed never stops the window from drawing and answering.
const HEARING_BUDGET: Duration = Duration::from_millis(8);

/// The servers and the threads doing work for them.
pub struct Work {
    /// The link to the server of each machine that has been asked something.
    links: HashMap<Host, Link>,
    /// What every server is to work by, once the server on this machine said.
    machine: Option<pm_protocol::MachineSettings>,
    /// The tokens of the servers reached straight at their address or through a tunnel, by address.
    tokens: HashMap<String, String>,
    /// The number of the last event each session had when the window first listed it, by machine and number; the events up to it are history, not news.
    history: HashMap<(Host, u64), u64>,
    /// The sessions whose history held something that moved their files, and so are read once when the history ends, by machine and number.
    moved_in_history: HashSet<(Host, u64)>,
    /// What the servers reported that the window has yet to act on, oldest first.
    unheard: VecDeque<(Host, Incoming)>,
    /// The folders each server was last asked to watch, by machine.
    watched: HashMap<Host, Vec<String>>,
    /// The sessions, by position, whose folders were asked to be read while a read of them was on its way, so they are read once more when it lands.
    read_again: HashSet<usize>,
    /// How many of the files being brought into each session's folder, by position, the server has not answered for yet.
    importing: HashMap<usize, usize>,
    /// The machine and the server's number of each session, by the session's position.
    numbers: HashMap<usize, (Host, u64)>,
    /// The session's position, by the machine and the server's number.
    positions: HashMap<(Host, u64), usize>,
    /// The sessions the window let go of with their project, whose events are not wanted until the project is added again.
    forgotten: HashSet<(Host, u64)>,
    /// The sessions, by position, that were closed while the server was still starting them, so the worktree is removed once it reports having made one.
    cancelled: HashSet<usize>,
    /// What agents did before their session was known by position, each with its number.
    early: HashMap<(Host, u64), Vec<(u64, HarnessEvent)>>,
    /// Whether this window can run the browser's tools, which each server is told as it connects.
    browser_available: bool,
    /// The window's copy of what the browser remembers of sites, which the server on this machine keeps, so that the address bar suggests as the reader types.
    browser_sites: SitesCopy,
    /// The browser tool calls agents made that the window has not taken yet, each with the machine, the call and the tool with its arguments.
    browser_calls: Vec<BrowserCall>,
    /// The web pages that programs started in shells serve and the window has not taken yet, each with the machine and the address on it.
    served: Vec<(Host, String, Option<usize>)>,
    /// The web links the reader followed, which the window sends to the embedded browser or the system browser.
    followed: Vec<String>,
    /// What the threads report.
    jobs: Receiver<Job>,
    /// Handed to each thread.
    reporter: Sender<Job>,
    /// When the agents on this machine were last asked what they let the reader change.
    discovered: Option<Instant>,
    /// The ids of the agents the server lists, in the order the window lists them.
    agents: Vec<String>,
    /// The machine and the server's number of the shell of each tab.
    tabs: HashMap<u64, (Host, u64)>,
    /// The tab, by the machine and the server's number of its shell.
    shells: HashMap<(Host, u64), u64>,
    /// What was done to the tabs whose shells are not known yet, in order.
    held: HashMap<u64, Vec<Held>>,
    /// What shells printed before their tab was known, by machine and number.
    unclaimed: HashMap<(Host, u64), Vec<u8>>,
    /// Where the window was left, to be finished once the server that holds its session has listed its sessions.
    resume: Option<View>,
    /// Saved read positions awaiting the sessions listed by each machine.
    read_receipts: Vec<crate::view::ReadReceipt>,
    /// The browsers the previous window left for sessions it has yet to list, by machine and number.
    saved_browsers: Vec<crate::view::SavedSessionBrowser>,
    /// How many threads have yet to report.
    pending: Cell<usize>,
    /// The grammars asked for of each machine, by the name they were asked by, so each is asked for once.
    grammars: HashSet<(Host, String)>,
    /// The colours diagrams are drawn in.
    palette: picture::Palette,
    /// What looking for a newer release last found, kept for a workspace that opens after it was answered.
    release: Option<pm_components::update::Update>,
    /// Tells the event loop that a connection has something to look at.
    wake: pm_client::Wake,
    /// What would have been sent to the servers, while the work reaches none.
    offline: Option<Vec<(Host, Request)>>,
    /// The bug report being gathered, while the servers have not all answered.
    gathering: Option<bug_report::Gathering>,
}

impl Work {
    /// No servers reached yet: they are looked for when something is first asked of them, and `wake` is called whenever a server connection has something to look at.
    pub fn new(wake: pm_client::Wake) -> Self {
        let (reporter, jobs) = mpsc::channel();
        Self {
            links: HashMap::new(),
            machine: None,
            tokens: HashMap::new(),
            history: HashMap::new(),
            moved_in_history: HashSet::new(),
            unheard: VecDeque::new(),
            watched: HashMap::new(),
            read_again: HashSet::new(),
            importing: HashMap::new(),
            gathering: None,
            numbers: HashMap::new(),
            positions: HashMap::new(),
            forgotten: HashSet::new(),
            browser_calls: Vec::new(),
            served: Vec::new(),
            followed: Vec::new(),
            browser_available: false,
            browser_sites: SitesCopy::default(),
            cancelled: HashSet::new(),
            early: HashMap::new(),
            tabs: HashMap::new(),
            shells: HashMap::new(),
            held: HashMap::new(),
            unclaimed: HashMap::new(),
            jobs,
            reporter,
            discovered: None,
            agents: pm_harness::agents()
                .iter()
                .map(|agent| agent.id.to_owned())
                .collect(),
            resume: None,
            read_receipts: Vec::new(),
            saved_browsers: Vec::new(),
            pending: Cell::new(0),
            grammars: HashSet::new(),
            palette: picture::Palette::default(),
            release: None,
            wake,
            offline: None,
        }
    }

    /// Work that reaches no server: what it would ask one is kept, for
    /// [`Work::asked`] to give, and nothing is answered.
    #[cfg(test)]
    pub fn offline(wake: pm_client::Wake) -> Self {
        Self {
            offline: Some(Vec::new()),
            ..Self::new(wake)
        }
    }

    /// Takes the shell of `tab` to be the one numbered `terminal` on this machine, as the server says once it opened it.
    #[cfg(test)]
    pub fn terminal_opened(&mut self, model: &Model, tab: u64, terminal: u64) {
        self.opened_terminal(model, &None, tab, terminal);
    }

    /// Takes the session at `session` to be the one numbered `number` on this machine, as the server says once it started it.
    #[cfg(test)]
    pub fn session_started(&mut self, model: &Model, session: usize, number: u64) {
        self.answered(
            model,
            &None,
            Pending::Start(session),
            Response::Started {
                session: number,
                directory: String::new(),
                branch: None,
                head: None,
                skipped: Vec::new(),
                tree: Default::default(),
            },
        );
    }

    /// Takes what offline work was asked to send, by machine, since the last time.
    #[cfg(test)]
    pub fn asked(&mut self) -> Vec<(Host, Request)> {
        self.offline
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Has the window finish opening on `view` once the sessions it needs are listed.
    pub fn resume(&mut self, view: View) {
        self.read_receipts = view.receipts().to_vec();
        self.saved_browsers = view.session_browsers().to_vec();
        self.resume = Some(view);
    }

    /// Whether the window has yet to finish opening where it was left, which is when what it shows must not be kept.
    pub fn resuming(&self) -> bool {
        self.resume.is_some()
    }

    /// The machine and the server's number of the session at `position`.
    pub fn server_number(&self, position: usize) -> Option<(Host, u64)> {
        self.numbers.get(&position).cloned()
    }

    /// Has the server on this machine keep `paths` as the projects the reader added.
    pub fn save_projects(&mut self, paths: Vec<String>) {
        self.ask(&None, Request::SaveProjects { paths }, Pending::Nothing);
    }

    /// Has the server on this machine keep `choices` as what the reader chose for each agent's settings.
    pub fn save_choices(&mut self, choices: Vec<(String, String, String)>) {
        self.ask(&None, Request::SaveChoices { choices }, Pending::Nothing);
    }

    /// Sends `request` to the server on `host`, or keeps it until that server is reached, and remembers what to do with the answer.
    /// The browser tool calls agents made since this was last called.
    pub fn take_browser_calls(&mut self) -> Vec<BrowserCall> {
        std::mem::take(&mut self.browser_calls)
    }

    /// The web links the reader followed since this was last called.
    pub fn take_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.followed)
    }

    /// The web pages programs started in shells served since this was last called, each with the machine, the address on it and the position of the session that started it, when the window knows it.
    pub fn take_served(&mut self) -> Vec<(Host, String, Option<usize>)> {
        std::mem::take(&mut self.served)
    }

    /// Answers the browser tool call `call` of the server on `host`.
    pub fn browser_result(
        &mut self,
        host: &Host,
        call: u64,
        ok: bool,
        text: String,
        image: Vec<u8>,
    ) {
        let request = Request::BrowserResult {
            call,
            ok,
            text,
            image,
        };
        self.ask(host, request, Pending::Nothing);
    }

    /// The window's copy of what the browser remembers of sites, asking the server on this machine for it the first time; empty until it answers.
    pub fn browser_sites(&mut self) -> &pm_protocol::BrowserSites {
        if !self.browser_sites.asked {
            self.fetch_sites();
        }
        &self.browser_sites.sites
    }

    /// Asks the server on this machine for its copy of sites, superseding any fetch in flight.
    fn fetch_sites(&mut self) {
        let fetch = self.browser_sites.fetch();
        self.ask(&None, Request::BrowserSites, Pending::BrowserSites(fetch));
    }

    /// Records a visit to the web address `url`, called `title`, in the window's copy and on the server on this machine.
    pub fn browser_visited(&mut self, url: &str, title: &str) {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        self.change_sites(SiteChange::Visited {
            url: url.to_owned(),
            title: title.to_owned(),
            at,
            id: visit_id(),
        });
    }

    /// Gives the visit to `url` the title `title` the page reported after it loaded, in the window's copy and on the server on this machine.
    pub fn browser_titled(&mut self, url: &str, title: &str) {
        self.change_sites(SiteChange::Titled {
            url: url.to_owned(),
            title: title.to_owned(),
        });
    }

    /// Remembers that the reader zoomed the site of `url` to `percent`, in the window's copy and on the server on this machine.
    pub fn set_site_zoom(&mut self, url: &str, percent: u32) {
        self.change_sites(SiteChange::Zoom {
            url: url.to_owned(),
            percent,
        });
    }

    /// Makes `change` in the window's copy of sites and sends it to the server on this machine, or, while the window waits for the server's copy, asks for it if never asked and keeps the change to make again on top of it.
    fn change_sites(&mut self, change: SiteChange) {
        if !self.browser_sites.asked {
            self.fetch_sites();
        }
        if let Some((sent, request)) = self.browser_sites.change(change) {
            self.ask(&None, request, Pending::SiteChange(sent));
        }
    }

    /// Takes `fetched`, the server's answer to fetch number `fetch`, as the window's copy of sites with the changes made while waiting, and those sent but not acknowledged, made again on top and sent; an answer to a superseded fetch is ignored.
    fn sites_fetched(&mut self, fetch: u64, fetched: pm_protocol::BrowserSites) {
        for (sent, request) in self
            .browser_sites
            .fetched(fetch, fetched)
            .unwrap_or_default()
        {
            self.ask(&None, request, Pending::SiteChange(sent));
        }
    }

    /// Takes `response`, the server's answer to the change to sites numbered `sent`: forgets the change when it was done, and otherwise reports the refusal, dropping the change once it was refused too often.
    fn site_change_answered(&mut self, sent: u64, response: Response) {
        if matches!(response, Response::Done) {
            self.browser_sites.acknowledged(sent);
            return;
        }
        let reason = Self::trouble_of(response);
        eprintln!("pandemonium: the server refused a change to the browser's sites: {reason}");
        if let Some(change) = self.browser_sites.refused(sent) {
            eprintln!(
                "pandemonium: dropped the change {change:?} after the server refused it {SITE_CHANGE_TRIES} times"
            );
        }
    }

    /// Tells every server this window is connected to whether it can run the browser's tools for their agents.
    pub fn announce_browser(&mut self, available: bool) {
        self.browser_available = available;
        let hosts: Vec<Host> = self.links.keys().cloned().collect();
        for host in hosts {
            self.ask(
                &host,
                Request::BrowserAvailable { available },
                Pending::Nothing,
            );
        }
    }

    fn ask(&mut self, host: &Host, request: Request, pending: Pending) {
        if let Some(asked) = self.offline.as_mut() {
            asked.push((host.clone(), request));
            return;
        }
        if !self.links.contains_key(host) {
            self.links.insert(host.clone(), Link::default());
            let host = host.clone();
            let tokens = self.tokens.clone();
            self.spawn(move |reporter| {
                let progress = |text: &str| {
                    let _ = reporter.send(Job::Starting(host.clone(), text.to_owned()));
                };
                let target = match pm_protocol::route_of(host.as_deref()) {
                    pm_protocol::Route::Local => pm_client::local(),
                    pm_protocol::Route::Direct(address) => Ok(Target {
                        address: address.to_owned(),
                        token: tokens.get(address).cloned().unwrap_or_default(),
                    }),
                    pm_protocol::Route::Ssh(destination) => pm_ssh::remote(destination),
                    pm_protocol::Route::Wsl(distro) => pm_transport::wsl(distro, &progress),
                    pm_protocol::Route::Container(folder) => {
                        pm_transport::container(&folder, &progress)
                    }
                    pm_protocol::Route::Tunnel(hostname) => pm_transport::tunnel(
                        hostname,
                        tokens.get(hostname).map_or("", String::as_str),
                    ),
                };
                let _ = reporter.send(Job::Server(host, target));
            });
        }
        let Some(link) = self.links.get_mut(host) else {
            return;
        };
        match &link.client {
            Some(client) => {
                let id = client.request(request);
                link.waiting.insert(id, pending);
            }
            None => link.backlog.push((request, pending)),
        }
    }

    /// Points the agents of the server on this machine at the folder of the login in use for each, and has it keep the logins and the agents whose default account was removed.
    pub fn set_accounts(
        &mut self,
        logins: &[(String, String, String)],
        in_use: &[(String, String)],
        removed_defaults: &[String],
    ) {
        let logins = logins
            .iter()
            .map(|(agent, id, name)| Login {
                agent: agent.clone(),
                id: id.clone(),
                name: name.clone(),
            })
            .collect();
        self.ask(
            &None,
            Request::SetAccounts {
                logins,
                in_use: in_use.to_vec(),
                removed_defaults: removed_defaults.to_vec(),
            },
            Pending::Nothing,
        );
    }

    /// Asks each agent on this machine what it lets the reader change, at launch and again once [`REDISCOVER_AFTER`] has passed, so that models released since are offered for new sessions.
    pub fn discover(&mut self) {
        if self
            .discovered
            .is_some_and(|asked| asked.elapsed() < REDISCOVER_AFTER)
        {
            return;
        }
        self.discovered = Some(Instant::now());
        for agent in self.agents.clone() {
            self.ask(
                &None,
                Request::Discover {
                    agent: agent.clone(),
                },
                Pending::Discover(None, agent),
            );
        }
    }

    /// The files at `paths`, read whole, for a prompt.
    fn attachments(paths: &[String]) -> Vec<Attachment> {
        paths
            .iter()
            .filter_map(|path| {
                let name = std::path::Path::new(path)
                    .file_name()?
                    .to_string_lossy()
                    .into_owned();
                Some(Attachment {
                    name,
                    data: std::fs::read(path).ok()?,
                })
            })
            .collect()
    }

    /// The agent at `position`, by the id the servers know it by.
    fn agent_id(&self, position: usize) -> Option<String> {
        self.agents.get(position).cloned()
    }

    /// Whether the session at `session` waits on a server to start it.
    fn starting(&self, session: usize) -> bool {
        self.links.values().any(|link| {
            link.backlog
                .iter()
                .map(|(_, pending)| pending)
                .chain(link.waiting.values())
                .any(|pending| matches!(pending, Pending::Start(started) if *started == session))
        })
    }

    /// Closes the session at `session` while it is still starting: a start not yet sent is dropped, and one already sent has its worktree removed when the server answers.
    fn cancel_start(&mut self, session: usize) {
        let mut sent = false;
        for link in self.links.values_mut() {
            link.backlog.retain(
                |(_, pending)| !matches!(pending, Pending::Start(started) if *started == session),
            );
            sent |= link
                .waiting
                .values()
                .any(|pending| matches!(pending, Pending::Start(started) if *started == session));
        }
        if sent {
            self.cancelled.insert(session);
        }
    }

    /// Asks the server that runs the session at `session` to do `request`, when that session is running there.
    fn ask_session(
        &mut self,
        session: usize,
        build: impl FnOnce(u64) -> Request,
        pending: Pending,
    ) {
        if let Some((host, number)) = self.numbers.get(&session).cloned() {
            self.ask(&host, build(number), pending);
        }
    }

    /// Carries out what the reader asked of the agents and the folders since the last look, and returns what to copy.
    pub fn deliver(&mut self, model: &Model) -> Vec<String> {
        let mut outbox = Vec::new();
        model.update(|screen| {
            screen.diffs_wanted();
            outbox = screen.take_outbox();
        });
        let mut copies = Vec::new();
        for outgoing in outbox {
            match outgoing {
                Outgoing::Reindexed(moved) => self.reindex(&moved),
                Outgoing::OpenTerminal {
                    session,
                    folder,
                    tab,
                    columns,
                    rows,
                } => {
                    let Some(placement) = Self::session_of(model, session) else {
                        continue;
                    };
                    let root = if placement.directory.is_empty() {
                        placement.repository
                    } else {
                        placement.directory
                    };
                    if root.is_empty() {
                        continue;
                    }
                    let directory = if folder.is_empty() {
                        root
                    } else {
                        format!("{}/{folder}", root.trim_end_matches(['/', '\\']))
                    };
                    self.held.insert(tab, Vec::new());
                    self.ask(
                        &placement.host,
                        Request::OpenTerminal {
                            directory,
                            columns,
                            rows,
                            session: self.server_number(session).map(|(_, number)| number),
                        },
                        Pending::OpenTerminal(tab),
                    );
                }
                Outgoing::TerminalInput { tab, data } => {
                    self.ask_terminal(tab, Held::Input(data));
                }
                Outgoing::ResizeTerminal { tab, columns, rows } => {
                    self.ask_terminal(tab, Held::Resize(columns, rows));
                }
                Outgoing::CloseTerminal { tab } => self.ask_terminal(tab, Held::Close),
                Outgoing::PinTerminal {
                    session,
                    tab,
                    pinned,
                } => {
                    let project = pinned
                        .then(|| Self::session_of(model, session).map(|held| held.repository))
                        .flatten()
                        .filter(|folder| !folder.is_empty());
                    if pinned && project.is_none() {
                        continue;
                    }
                    self.ask_terminal(tab, Held::Pin(project));
                }
                Outgoing::Rename { session, title } => self.ask_session(
                    session,
                    |number| Request::RenameSession {
                        session: number,
                        title,
                    },
                    Pending::Nothing,
                ),
                Outgoing::OpenFolder { session } => {
                    if let Some(placement) = Self::session_of(model, session)
                        && placement.host.is_none()
                    {
                        show_in_file_manager(&placement.directory);
                    }
                }
                Outgoing::Delete { session } => match self.numbers.get(&session).cloned() {
                    Some((host, number)) => self.ask(
                        &host,
                        Request::DeleteSession { session: number },
                        Pending::Delete(number),
                    ),
                    None => {
                        if self.starting(session) {
                            self.cancel_start(session);
                        }
                        model.update(|screen| {
                            *screen = std::mem::take(screen).deleted_elsewhere(session);
                        });
                    }
                },
                Outgoing::Close { session, discard } => match self.numbers.get(&session).cloned() {
                    Some((host, number)) => self.ask(
                        &host,
                        Request::CloseSession {
                            session: number,
                            discard,
                        },
                        Pending::Close(number),
                    ),
                    None if self.starting(session) => {
                        self.cancel_start(session);
                        model.update(|screen| {
                            *screen = std::mem::take(screen).closed_elsewhere(session);
                        });
                    }
                    None => model.update(|screen| {
                        *screen = std::mem::take(screen).closed_elsewhere(session);
                    }),
                },
                Outgoing::Start {
                    session,
                    text,
                    files,
                    settings,
                    base,
                    container,
                } => {
                    let Some(placement) = Self::session_of(model, session) else {
                        continue;
                    };
                    let Some(agent) = self.agent_id(placement.agent) else {
                        continue;
                    };
                    self.ask(
                        &placement.host,
                        Request::StartSession {
                            agent,
                            directory: placement.repository.clone(),
                            repository: placement.repository,
                            title: placement.title,
                            base,
                            settings,
                            text,
                            attachments: Self::attachments(&files),
                            submodule: placement.submodule,
                            container,
                            scratch: placement.chat,
                        },
                        Pending::Start(session),
                    );
                }
                Outgoing::ContinueChat {
                    session,
                    project,
                    base,
                } => self.continue_chat(model, session, project, base),
                Outgoing::Prompt {
                    session,
                    text,
                    files,
                    now,
                } => {
                    let attachments = Self::attachments(&files);
                    self.ask_session(
                        session,
                        |number| Request::Prompt {
                            session: number,
                            text,
                            attachments,
                            now,
                        },
                        Pending::Nothing,
                    );
                }
                Outgoing::RemoveQueued { session, queued } => self.ask_session(
                    session,
                    |number| Request::RemoveQueued {
                        session: number,
                        queued,
                    },
                    Pending::Nothing,
                ),
                Outgoing::HoldQueue { session, held } => self.ask_session(
                    session,
                    |number| Request::HoldQueue {
                        session: number,
                        held,
                    },
                    Pending::Nothing,
                ),
                Outgoing::EditQueued {
                    session,
                    queued,
                    text,
                } => self.ask_session(
                    session,
                    |number| Request::EditQueued {
                        session: number,
                        queued,
                        text,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Hurry { session, queued } => self.ask_session(
                    session,
                    |number| Request::Hurry {
                        session: number,
                        queued,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Choose {
                    session,
                    ticket,
                    option,
                } => self.ask_session(
                    session,
                    |number| Request::Choose {
                        session: number,
                        ticket,
                        option,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Answer {
                    session,
                    ticket,
                    replies,
                } => self.ask_session(
                    session,
                    |number| Request::Answer {
                        session: number,
                        ticket,
                        replies,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Trust {
                    session,
                    ticket,
                    verdict,
                } => self.ask_session(
                    session,
                    |number| Request::Trust {
                        session: number,
                        ticket,
                        verdict,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Rewind { session, turn } => self.ask_session(
                    session,
                    |number| Request::Rewind {
                        session: number,
                        turn,
                    },
                    Pending::Back(session, "Could not rewind the conversation"),
                ),
                Outgoing::Fork { session, turn } => self.ask_session(
                    session,
                    |number| Request::ForkSession {
                        session: number,
                        turn,
                    },
                    Pending::Fork(session),
                ),
                Outgoing::Restore { session, turn } => self.ask_session(
                    session,
                    |number| Request::Restore {
                        session: number,
                        turn,
                    },
                    Pending::Back(session, "Could not restore the files"),
                ),
                Outgoing::TurnChanges { session, turn } => self.ask_session(
                    session,
                    |number| Request::TurnChanges {
                        session: number,
                        turn,
                    },
                    Pending::Revisions(session, format!("Turn {} changes", turn + 1), Some(turn)),
                ),
                Outgoing::RateTurn {
                    session,
                    turn,
                    good,
                } => self.ask_session(
                    session,
                    |number| Request::RateTurn {
                        session: number,
                        turn,
                        good,
                        note: None,
                    },
                    Pending::Nothing,
                ),
                Outgoing::UndoTurn {
                    session,
                    turn,
                    paths,
                } => self.ask_session(
                    session,
                    |number| Request::UndoTurn {
                        session: number,
                        turn,
                        paths,
                    },
                    Pending::Back(session, "Could not undo the turn"),
                ),
                Outgoing::Cancel { session } => self.ask_session(
                    session,
                    |number| Request::Cancel { session: number },
                    Pending::Nothing,
                ),
                Outgoing::StopSubagent { session, subagent } => self.ask_session(
                    session,
                    |number| Request::StopSubagent {
                        session: number,
                        subagent,
                    },
                    Pending::Nothing,
                ),
                Outgoing::StopBackground {
                    session,
                    background,
                } => self.ask_session(
                    session,
                    |number| Request::StopBackground {
                        session: number,
                        background,
                    },
                    Pending::Nothing,
                ),
                Outgoing::SessionAccount { session, login } => self.ask_session(
                    session,
                    |number| Request::SetSessionAccount {
                        session: number,
                        login,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Set {
                    session,
                    setting,
                    value,
                } => self.ask_session(
                    session,
                    |number| Request::Set {
                        session: number,
                        setting,
                        value,
                    },
                    Pending::Nothing,
                ),
                Outgoing::Stage {
                    session,
                    paths,
                    stage,
                } => {
                    if let Some(placement) = Self::session_of(model, session) {
                        self.ask(
                            &placement.host,
                            Request::Stage {
                                directory: placement.directory,
                                paths,
                                stage,
                            },
                            Pending::Stage(session),
                        );
                    }
                }
                Outgoing::Commit {
                    session,
                    message,
                    tracked,
                    push,
                    amend,
                } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::Commit {
                        directory,
                        message,
                        tracked,
                        amend,
                    },
                    Pending::Commit(session, push),
                ),
                Outgoing::Step {
                    session,
                    action,
                    message,
                } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::Step {
                        directory,
                        action: action.to_owned(),
                        message,
                    },
                    Pending::Git(session, "continue"),
                ),
                Outgoing::Stash {
                    session,
                    action,
                    index,
                    message,
                } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::Stash {
                        directory,
                        action: action.to_owned(),
                        index,
                        message,
                    },
                    Pending::Git(session, "stash"),
                ),
                Outgoing::Stashes { session } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::Stashes { directory },
                    Pending::Stashes(session),
                ),
                Outgoing::CherryPick { session, commit } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::CherryPick { directory, commit },
                    Pending::Git(session, "cherry-pick"),
                ),
                Outgoing::PullRequestAction {
                    session,
                    action,
                    title,
                    plan,
                } => {
                    if let Some(placement) = Self::session_of(model, session)
                        && let Some(branch) = Self::branch_of(model, session)
                    {
                        self.ask(
                            &placement.host,
                            Request::PullRequestAction {
                                directory: placement.directory,
                                branch,
                                base: placement.base,
                                action: action.to_owned(),
                                title,
                                plan,
                            },
                            Pending::PullRequestActed(session),
                        );
                    }
                }
                Outgoing::Sync { session, operation } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::Sync {
                        directory,
                        operation: operation.to_owned(),
                    },
                    Pending::Remote(session),
                ),
                Outgoing::BranchInfo { session, branch } => {
                    let asked = branch.clone();
                    self.ask_in_repository(
                        model,
                        session,
                        |directory| Request::BranchInfo { directory, branch },
                        Pending::BranchInfo(session, asked),
                    );
                }
                Outgoing::BranchOperation {
                    session,
                    action,
                    branch,
                    target,
                    remote,
                    with_remote,
                } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::BranchOperation {
                        directory,
                        action: action.to_owned(),
                        branch,
                        target,
                        remote,
                        with_remote,
                    },
                    Pending::Remote(session),
                ),
                Outgoing::Log { session, all } => self.ask_in_repository(
                    model,
                    session,
                    |directory| Request::Log {
                        directory,
                        limit: GRAPH_LIMIT,
                        all,
                    },
                    Pending::Log(session),
                ),
                Outgoing::Refresh { session } => self.refresh(model, session),
                Outgoing::Discard { session, paths } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::Discard { directory, paths },
                    Pending::Git(session, "discard the changes"),
                ),
                Outgoing::Write {
                    session,
                    path,
                    text,
                } => {
                    let written = path.clone();
                    self.ask_in_folder(
                        model,
                        session,
                        |directory| Request::WriteFile {
                            directory,
                            path,
                            text,
                        },
                        Pending::Write(session, written),
                    );
                }
                Outgoing::Entry { session, change } => {
                    let what = entry_failure(&change);
                    self.ask_in_folder(
                        model,
                        session,
                        |directory| entry_request(change, directory),
                        Pending::Entry(session, what),
                    );
                }
                Outgoing::Import { session, files } => self.spawn(move |reporter| {
                    let _ = reporter.send(Job::Gathered(session, import::gather(files)));
                }),
                Outgoing::Ignore { session, paths } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::Ignore { directory, paths },
                    Pending::Git(session, "add the files to .gitignore"),
                ),
                Outgoing::Checkout {
                    session,
                    branch,
                    submodule,
                } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::Checkout {
                        directory: inside(directory, submodule.as_deref()),
                        branch,
                    },
                    Pending::Git(session, "switch branch"),
                ),
                Outgoing::CreateBranch {
                    session,
                    name,
                    submodule,
                } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::CreateBranch {
                        directory: inside(directory, submodule.as_deref()),
                        name,
                    },
                    Pending::Git(session, "make the branch"),
                ),
                Outgoing::SessionBranches { session, submodule } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::Branches {
                        directory: inside(directory, submodule.as_deref()),
                    },
                    Pending::SessionBranches(session),
                ),
                Outgoing::Diffs { session, paths } => {
                    let asked = paths.clone();
                    self.ask_in_folder(
                        model,
                        session,
                        |directory| Request::Diffs { directory, paths },
                        Pending::Diffs(session, asked),
                    );
                }
                Outgoing::SubmoduleHeads { session } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::SubmoduleHeads { directory },
                    Pending::SubmoduleHeads(session),
                ),
                Outgoing::ReadFile {
                    session,
                    path,
                    head,
                } => {
                    let wanted = path.clone();
                    self.ask_in_folder(
                        model,
                        session,
                        |directory| Request::ReadFile {
                            directory,
                            path: wanted,
                            head,
                            revision: None,
                        },
                        Pending::ReadFile(session, path, head),
                    );
                }
                Outgoing::ReadPicture {
                    session,
                    path,
                    head,
                } => {
                    let wanted = path.clone();
                    self.ask_in_folder(
                        model,
                        session,
                        |directory| Request::ReadBytes {
                            directory,
                            path: wanted,
                            head,
                        },
                        Pending::ReadPicture(session, path, head),
                    );
                }
                Outgoing::DrawVector {
                    session,
                    path,
                    head,
                    text,
                } => self.spawn(move |reporter| {
                    let drawn = picture::draw(&text);
                    let _ = reporter.send(Job::Drawn(session, path, head, drawn));
                }),
                Outgoing::DrawDiagram { key, source } => {
                    let palette = self.palette.clone();
                    self.spawn(move |reporter| {
                        let drawn = picture::diagram(&source, &palette);
                        let _ = reporter.send(Job::Figure(key, drawn));
                    });
                }
                Outgoing::DrawFormula { key, source } => {
                    let palette = self.palette.clone();
                    self.spawn(move |reporter| {
                        let drawn = picture::formula(&source, &palette);
                        let _ = reporter.send(Job::Figure(key, drawn));
                    });
                }
                Outgoing::ReadFigure { key, session, path } => self.ask_in_folder(
                    model,
                    session,
                    |directory| Request::ReadBytes {
                        directory,
                        path,
                        head: false,
                    },
                    Pending::Figure(key),
                ),
                Outgoing::FetchFigure { key, address } => self.ask(
                    &None,
                    Request::FetchBytes { url: address },
                    Pending::Figure(key),
                ),
                Outgoing::Accounts {
                    logins,
                    in_use,
                    removed_defaults,
                } => self.set_accounts(&logins, &in_use, &removed_defaults),
                Outgoing::SignInSession { session } => self.ask_session(
                    session,
                    |session| Request::SignInSession { session },
                    Pending::SignInSession,
                ),
                Outgoing::SaveKey { agent, key, login } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &None,
                            Request::SaveKey {
                                agent: id,
                                key: key.clone(),
                                login: login.clone(),
                            },
                            Pending::SignIn(agent, login),
                        );
                    }
                }
                Outgoing::SignOut { agent } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &None,
                            Request::SignOut { agent: id },
                            Pending::SignIn(agent, None),
                        );
                    }
                }
                Outgoing::SignIn { agent, login } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &None,
                            Request::SignIn {
                                agent: id,
                                login: login.clone(),
                            },
                            Pending::SignIn(agent, login),
                        );
                    }
                }
                Outgoing::Files {
                    key,
                    host,
                    directory,
                    expanded,
                } => {
                    if let Some(link) = self.links.get_mut(&host) {
                        link.waiting.retain(
                            |_, pending| !matches!(pending, Pending::Files(held) if *held == key),
                        );
                    }
                    self.ask(
                        &host,
                        Request::Files {
                            directory,
                            limit: FILE_LIMIT,
                            expanded,
                        },
                        Pending::Files(key),
                    );
                }
                Outgoing::Insights {
                    project,
                    host,
                    directory,
                } => self.ask(
                    &host,
                    Request::Insights { directory },
                    Pending::Insights(project),
                ),
                Outgoing::Branches {
                    project,
                    host,
                    directory,
                } => self.ask(
                    &host,
                    Request::Branches { directory },
                    Pending::Branches(project),
                ),
                Outgoing::DevContainer {
                    project,
                    host,
                    directory,
                } => self.ask(
                    &host,
                    Request::DevContainer { directory },
                    Pending::DevContainer(project),
                ),
                Outgoing::Submodules {
                    project,
                    host,
                    directory,
                } => self.ask(
                    &host,
                    Request::Submodules { directory },
                    Pending::Submodules(project),
                ),
                Outgoing::Discover { agent, host } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &host.clone(),
                            Request::Discover { agent: id.clone() },
                            Pending::Discover(host, id),
                        );
                    }
                }
                Outgoing::Allowance { agent, login } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &None,
                            Request::Allowance {
                                agent: id,
                                login: login.clone(),
                            },
                            Pending::Allowance(agent, login),
                        );
                    }
                }
                Outgoing::Identity { agent, naming } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &None,
                            Request::Identity {
                                agent: id,
                                login: naming.clone(),
                            },
                            Pending::Identity(agent, naming),
                        );
                    }
                }
                Outgoing::Open { address } => {
                    self.followed.push(address);
                }
                Outgoing::TraceSessions => {
                    self.ask(&None, Request::TraceSessions, Pending::TraceSessions)
                }
                Outgoing::TraceSpans { session } => self.ask(
                    &None,
                    Request::TraceSpans { session },
                    Pending::TraceSpans(session),
                ),
                Outgoing::AllInsights => {
                    self.ask(&None, Request::AllInsights, Pending::AllInsights)
                }
                Outgoing::ExportTraces { sessions } => self.ask(
                    &None,
                    Request::ExportTraces { sessions },
                    Pending::ExportTraces,
                ),
                Outgoing::DeleteTraces { sessions } => self.ask(
                    &None,
                    Request::DeleteTraces { sessions },
                    Pending::DeleteTraces,
                ),
                Outgoing::Phones => {
                    for host in self.usage_hosts() {
                        self.ask(&host, Request::Phones, Pending::Phones(host.clone()));
                    }
                }
                Outgoing::PhoneOrder { host, order } => {
                    let request = match order {
                        PhoneOrder::Allow(allowed) => Request::AllowPhones { allowed },
                        PhoneOrder::Pair => Request::PairPhone,
                        PhoneOrder::Forget(phone) => Request::ForgetPhone { phone },
                        PhoneOrder::Relay { address, password } => {
                            Request::SetPhoneRelay { address, password }
                        }
                    };
                    self.ask(&host, request, Pending::Phones(host.clone()));
                }
                Outgoing::UsageReport { days } => {
                    for host in self.usage_hosts() {
                        self.ask(
                            &host,
                            Request::UsageReport { days },
                            Pending::Usage(host.clone(), days),
                        );
                    }
                }
                Outgoing::LoadServers => {
                    self.ask(&None, Request::McpServers, Pending::McpServers);
                    self.ask(
                        &None,
                        Request::SearchTools {
                            query: String::new(),
                        },
                        Pending::Tools(String::new()),
                    );
                }
                Outgoing::SearchTools { query } => self.ask(
                    &None,
                    Request::SearchTools {
                        query: query.clone(),
                    },
                    Pending::Tools(query),
                ),
                Outgoing::SaveMcpServers(servers) => {
                    self.ask(&None, Request::SaveMcpServers { servers }, Pending::Nothing)
                }
                Outgoing::ModelSlots { session, change } => {
                    let host = session.and_then(|session| self.numbers.get(&session).cloned());
                    match host {
                        Some((host, number)) => self.ask(
                            &host,
                            Request::ModelSlots {
                                session: Some(number),
                                change,
                            },
                            Pending::ModelSlots,
                        ),
                        None => self.ask(
                            &None,
                            Request::ModelSlots {
                                session: None,
                                change,
                            },
                            Pending::ModelSlots,
                        ),
                    }
                }
                Outgoing::ModelServers => {
                    self.ask(&None, Request::ModelServers, Pending::ModelServers)
                }
                Outgoing::SaveModelServer(server) => self.ask(
                    &None,
                    Request::SaveModelServer { server: *server },
                    Pending::ModelServers,
                ),
                Outgoing::RemoveModelServer { id } => self.ask(
                    &None,
                    Request::RemoveModelServer { id },
                    Pending::ModelServers,
                ),
                Outgoing::FindModels { ticket, server } => self.ask(
                    &None,
                    Request::FindModels { server: *server },
                    Pending::FoundModels(ticket),
                ),
                Outgoing::Library {
                    agent,
                    project,
                    host,
                    directory,
                } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &host,
                            Request::Library {
                                agent: id,
                                directory,
                            },
                            Pending::Library(project, agent),
                        );
                    }
                }
                Outgoing::ToolSets {
                    agent,
                    project,
                    host,
                } => {
                    if let Some(id) = self.agent_id(agent) {
                        self.ask(
                            &host,
                            Request::ToolSets { agent: id },
                            Pending::ToolSets(project, agent),
                        );
                    }
                }
                Outgoing::CreatePromptFile {
                    project,
                    host,
                    directory,
                    file,
                    scope,
                } => self.ask(
                    &host,
                    Request::CreatePromptFile {
                        file,
                        scope,
                        directory,
                    },
                    Pending::Created(project),
                ),
                Outgoing::CreateCustomization {
                    project,
                    host,
                    directory,
                    kind,
                    scope,
                    name,
                    description,
                } => self.ask(
                    &host,
                    Request::CreateCustomization {
                        kind,
                        scope,
                        name,
                        description,
                        directory,
                    },
                    Pending::Created(project),
                ),
                Outgoing::SaveWithheld { host, keys } => {
                    self.ask(&host, Request::SaveWithheld { keys }, Pending::Nothing)
                }
                Outgoing::OpenPath { path } => show_in_file_manager(&path),
                Outgoing::Owners => self.ask(&None, Request::Owners, Pending::Owners),
                Outgoing::Repositories {
                    login,
                    organization,
                } => self.ask(
                    &None,
                    Request::Repositories {
                        owner: login.clone(),
                        organization,
                    },
                    Pending::Repositories(login),
                ),
                Outgoing::Folders { path, host } => self.ask(
                    &host,
                    Request::Folders { path: path.clone() },
                    Pending::Folders(path),
                ),
                Outgoing::Relist => self.relist(),
                Outgoing::Clone { url, under, host } => self.ask(
                    &host,
                    Request::Clone {
                        url,
                        under: Some(under),
                    },
                    Pending::Added,
                ),
                Outgoing::Copy { text } => copies.push(text),
                Outgoing::SaveMachineSettings(settings) => self.save_machine_settings(*settings),
                Outgoing::LatestRelease { channel } => self.ask_release(channel),
                Outgoing::DownloadUpdate { channel, version } => {
                    self.download_update(channel, version)
                }
                Outgoing::CancelUpdate => self.ask(&None, Request::CancelUpdate, Pending::Nothing),
                Outgoing::ReportBug => self.report_bug(model),
                Outgoing::RevealReport { path } => code::reveal(std::path::Path::new(&path)),
                Outgoing::Notify { title, body, how } => crate::notify::tell(how, &title, &body),
                debugging @ (Outgoing::DebugScenarios { .. }
                | Outgoing::DebugProcesses { .. }
                | Outgoing::DebugStart { .. }
                | Outgoing::DebugAttach { .. }
                | Outgoing::DebugDo { .. }) => self.deliver_debug(model, debugging),
                tasking @ (Outgoing::Tasks { .. }
                | Outgoing::RunTask { .. }
                | Outgoing::RunRunnable { .. }
                | Outgoing::RunnableTasks { .. }
                | Outgoing::Toolchains { .. }
                | Outgoing::SelectToolchain { .. }) => self.deliver_tasks(model, tasking),
                code => self.deliver_code(model, code),
            }
        }
        self.publish_working(model);
        self.watch_shown(model);
        copies
    }

    /// Takes in what the servers and the threads have reported since the last look.
    pub fn poll(&mut self, model: &Model) {
        self.ask_wanted_grammars(model);
        self.watch_shown(model);
        while let Ok(job) = self.jobs.try_recv() {
            if !matches!(job, Job::Starting(..)) {
                self.pending.set(self.pending.get().saturating_sub(1));
            }
            self.finish(model, job);
        }
        self.collect_incoming();
        let started = Instant::now();
        while let Some((host, item)) = self.unheard.pop_front() {
            {
                match item {
                    Incoming::UpdateProgress { received, total } => {
                        if host.is_none() {
                            model.change(|state| state.with_update_progress(received, total));
                        }
                    }
                    Incoming::Connected => {
                        self.watched.remove(&host);
                        self.ask(&host, Request::Sessions, Pending::Sessions(host.clone()));
                        self.share_extensions(model, &host);
                        self.ask_extension_assets(&host);
                        self.ask_debugs(&host);
                        if self.browser_available {
                            self.ask(
                                &host,
                                Request::BrowserAvailable { available: true },
                                Pending::Nothing,
                            );
                        }
                        if host.is_none() && self.browser_sites.asked {
                            self.fetch_sites();
                        }
                        model.change(|state| state.reopen_documents(&host));
                        model.change(|state| state.host_reached(&host));
                    }
                    Incoming::Disconnected(reason) => {
                        eprintln!("the server on {host:?} is out of reach: {reason}");
                        if host.is_none() {
                            self.resume = None;
                            self.browser_sites.lost();
                        }
                        model.update(|screen| {
                            *screen = std::mem::take(screen).with_git_working(false);
                        });
                        self.diagnosed(model, &host, Err(format!("out of reach: {reason}")));
                        model.change(|state| state.host_lost(&host));
                    }
                    Incoming::Response { id, response } => {
                        let pending = self
                            .links
                            .get_mut(&host)
                            .and_then(|link| link.waiting.remove(&id));
                        if let Some(pending) = pending {
                            self.answered(model, &host, pending, response);
                            self.publish_working(model);
                        }
                    }
                    Incoming::Event {
                        session,
                        seq,
                        event,
                    } => {
                        self.heard(model, &host, session, seq, event);
                    }
                    Incoming::TerminalOutput { terminal, data } => {
                        let key = (host.clone(), terminal);
                        match self.shells.get(&key).copied() {
                            Some(tab) => {
                                model.update(|screen| screen.terminal_output(tab, &data));
                            }
                            None => self.unclaimed.entry(key).or_default().extend(data),
                        }
                    }
                    Incoming::TerminalExited(terminal) => {
                        self.unclaimed.remove(&(host.clone(), terminal));
                        if let Some(tab) = self.shells.remove(&(host.clone(), terminal)) {
                            self.tabs.remove(&tab);
                            model.update(|screen| screen.terminal_exited(tab));
                        }
                    }
                    Incoming::TerminalServing { terminal, url } => {
                        if is_served_address(&url) {
                            let owner = self
                                .shells
                                .get(&(host.clone(), terminal))
                                .copied()
                                .and_then(|tab| model.read(|state| state.session_of_terminal(tab)));
                            self.served.push((host.clone(), url, owner));
                        }
                    }
                    Incoming::Debug {
                        debug,
                        view,
                        events,
                    } => model.update(|screen| {
                        *screen = std::mem::take(screen).with_debug(debug, view, events);
                    }),
                    Incoming::SessionAdded(info) => self.adopt(model, &host, vec![info]),
                    Incoming::ChatContinued {
                        chat,
                        started,
                        failure,
                    } => self.chat_continued(model, &host, chat, started, failure),
                    Incoming::SessionDeleted(number) => {
                        if let Some(position) = self.positions.get(&(host.clone(), number)).copied()
                        {
                            model.update(|screen| {
                                *screen = std::mem::take(screen).deleted_elsewhere(position)
                            });
                        }
                    }
                    Incoming::SessionClosed(number) => {
                        if let Some(position) = self.positions.get(&(host.clone(), number)).copied()
                        {
                            model.update(|screen| {
                                *screen = std::mem::take(screen).closed_elsewhere(position)
                            });
                        }
                    }
                    Incoming::ProjectsChanged(paths) => {
                        if host.is_none() {
                            Self::projects_changed(model, &paths);
                        }
                    }
                    Incoming::PhonesChanged(access) => {
                        let on = host.clone();
                        model.change(|state| state.with_phone_access(on, access));
                    }
                    Incoming::BrowserSitesChanged(sites) => {
                        if host.is_none() {
                            self.browser_sites.pushed(sites);
                        }
                    }
                    Incoming::Diagnostics {
                        directory,
                        path,
                        diagnostics,
                        ..
                    } => model.change(|state| {
                        state.with_diagnostics(&host, &directory, &path, diagnostics)
                    }),
                    Incoming::BrowserCall {
                        call,
                        session,
                        tool,
                        arguments,
                    } => self.browser_calls.push(BrowserCall {
                        host: host.clone(),
                        call,
                        session: self.positions.get(&(host.clone(), session)).copied(),
                        tool,
                        arguments,
                    }),
                    Incoming::FolderChanged(directory) => {
                        self.folder_changed(model, &host, &directory);
                    }
                    Incoming::DependencyAudit { directory, audit } => {
                        let on = host.clone();
                        model.change(|state| state.with_dependency_audit(on, directory, audit));
                    }
                    Incoming::SignInCode { agent, url, code } => {
                        model.change(|state| state.with_sign_in_code(&agent, url, code));
                    }
                    Incoming::ExtensionsChanged(extensions) => {
                        self.ask_extension_assets(&host);
                        model.change(|state| state.with_host_extensions(&host, &extensions));
                        if host.is_none() {
                            model.change(|state| state.with_extensions(extensions));
                        }
                    }
                }
            }
            if started.elapsed() >= HEARING_BUDGET {
                break;
            }
        }
    }

    /// Moves what each connected server reported into the queue of what the window has yet to act on.
    fn collect_incoming(&mut self) {
        let hosts: Vec<Host> = self.links.keys().cloned().collect();
        for host in hosts {
            let Some(client) = self.links.get(&host).and_then(|link| link.client.as_ref()) else {
                continue;
            };
            let items = client.incoming();
            for item in items {
                self.queue_heard(host.clone(), item);
            }
        }
    }

    /// Puts `item`, reported by the server on `host`, at the end of the queue of what the
    /// window has yet to act on. Words the agent of a session said live, right after other
    /// live words of the same session still queued, are added to those, so a burst of
    /// streamed text is taken into the screen as one change.
    fn queue_heard(&mut self, host: Host, item: Incoming) {
        if let Incoming::Event {
            session,
            seq,
            event: HarnessEvent::Said(text),
        } = item
        {
            let heard_up_to = self
                .history
                .get(&(host.clone(), session))
                .copied()
                .unwrap_or(0);
            if let Some((
                last_host,
                Incoming::Event {
                    session: last_session,
                    seq: last_seq,
                    event: HarnessEvent::Said(said),
                },
            )) = self.unheard.back_mut()
                && *last_host == host
                && *last_session == session
                && *last_seq > heard_up_to
                && seq > *last_seq
            {
                said.push_str(&text);
                *last_seq = seq;
                return;
            }
            self.unheard.push_back((
                host,
                Incoming::Event {
                    session,
                    seq,
                    event: HarnessEvent::Said(text),
                },
            ));
            return;
        }
        self.unheard.push_back((host, item));
    }

    /// Whether reports from the servers are queued that the window has not acted on yet.
    pub fn hearing(&self) -> bool {
        !self.unheard.is_empty()
    }

    /// Whether something is yet to be answered, so the screen should keep looking for what it finds.
    pub fn busy(&self) -> bool {
        self.pending.get() > 0
            || !self.unheard.is_empty()
            || self
                .links
                .values()
                .any(|link| link.client.is_none() || !link.waiting.is_empty())
    }

    /// Draws diagrams in the colours of `palette` from now on, and says whether they changed.
    pub fn set_palette(&mut self, palette: picture::Palette) -> bool {
        let changed = palette != self.palette;
        self.palette = palette;
        changed
    }

    /// Runs `work` on a thread of its own, which reports what it found through the sender it is given.
    fn spawn(&self, work: impl FnOnce(Sender<Job>) + Send + 'static) {
        self.pending.set(self.pending.get() + 1);
        let reporter = self.reporter.clone();
        std::thread::spawn(move || work(reporter));
    }

    /// Decodes the pictures among the files at `paths` away from the window, and reports each.
    pub fn preview(&self, paths: Vec<String>) {
        for path in paths {
            self.spawn(move |reporter| {
                let picture = decode_preview(&path);
                let _ = reporter.send(Job::Previewed(path, picture));
            });
        }
    }

    /// Takes in one report of a thread.
    fn finish(&mut self, model: &Model, job: Job) {
        match job {
            Job::Previewed(path, picture) => {
                if let Some(picture) = picture {
                    model.change(|state| state.with_preview(&path, picture));
                }
            }
            Job::Pictured(session, path, head, read) => {
                model.update(|screen| {
                    *screen = std::mem::take(screen).with_picture(session, &path, head, read);
                });
            }
            Job::Drawn(session, path, head, drawn) => {
                model.update(|screen| {
                    *screen = std::mem::take(screen).with_drawn(session, &path, head, drawn);
                });
            }
            Job::Figure(key, drawn) => {
                model.update(|screen| *screen = std::mem::take(screen).with_figure(key, drawn));
            }
            Job::Server(host, Ok(target)) => {
                if !self.links.contains_key(&host) {
                    return;
                }
                let client = Client::connect(target, self.wake.clone());
                let first = self.settings_for(&host);
                let Some(link) = self.links.get_mut(&host) else {
                    return;
                };
                if let Some(request) = first {
                    client.request(request);
                }
                for (request, pending) in std::mem::take(&mut link.backlog) {
                    let id = client.request(request);
                    link.waiting.insert(id, pending);
                }
                link.client = Some(client);
            }
            Job::Grammar(language, outcome) => self.grammar_compiled(model, &language, outcome),
            Job::Gathered(session, gathered) => self.import(model, session, gathered),
            Job::Installed(outcome) => model.change(|state| match outcome {
                Ok(()) => state.with_update_installed(),
                Err(reason) => state.with_update_failed(reason),
            }),
            Job::Starting(host, text) => {
                let Some(link) = self.links.get(&host) else {
                    return;
                };
                let starting: Vec<usize> = link
                    .backlog
                    .iter()
                    .filter_map(|(_, pending)| match pending {
                        Pending::Start(session) => Some(*session),
                        _ => None,
                    })
                    .collect();
                for session in starting {
                    let line = format!("{text}\n");
                    model.change(|state| state.heard(session, HarnessEvent::Thought(line)));
                }
            }
            Job::Server(host, Err(reason)) => {
                eprintln!("{reason}");
                if host.is_none() {
                    self.resume = None;
                }
                let Some(link) = self.links.remove(&host) else {
                    return;
                };
                for (_, pending) in link.backlog {
                    match pending {
                        Pending::Start(session) => {
                            let reason = reason.clone();
                            model
                                .change(|state| state.heard(session, HarnessEvent::Failed(reason)));
                        }
                        Pending::Diagnostics(asked) => {
                            self.diagnosed(model, &asked, Err(reason.clone()));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Follows the sessions to their new positions after the window dropped some: `moved` says, for each old position, the new one, or nothing for a session that is gone.
    fn reindex(&mut self, moved: &[Option<usize>]) {
        let before = std::mem::take(&mut self.numbers);
        self.positions.clear();
        self.read_again = std::mem::take(&mut self.read_again)
            .into_iter()
            .filter_map(|old| moved.get(old).copied().flatten())
            .collect();
        for (old, key) in before {
            match moved.get(old).copied().flatten() {
                Some(new) => {
                    self.positions.insert(key.clone(), new);
                    self.numbers.insert(new, key);
                }
                None => {
                    self.early.remove(&key);
                    self.forgotten.insert(key);
                }
            }
        }
    }

    /// Asks every server reached for its sessions again, so that those of a project just added come back.
    pub fn relist(&mut self) {
        let hosts: Vec<Host> = self.links.keys().cloned().collect();
        for host in hosts {
            self.ask(&host, Request::Sessions, Pending::Sessions(host.clone()));
        }
    }

    /// Passes what the agent of the session numbered `number` on `host` did on to the screen.
    fn heard(&mut self, model: &Model, host: &Host, number: u64, seq: u64, event: HarnessEvent) {
        let key = (host.clone(), number);
        let live = seq > self.history.get(&key).copied().unwrap_or(0);
        if self.forgotten.contains(&key) {
            return;
        }
        let Some(session) = self.positions.get(&key).copied() else {
            self.early.entry(key).or_default().push((seq, event));
            return;
        };
        let files_moved = matches!(
            event,
            HarnessEvent::Finished(_)
                | HarnessEvent::SignedOut { .. }
                | HarnessEvent::Failed(_)
                | HarnessEvent::Restored { .. }
                | HarnessEvent::Undone { .. }
        );
        let finished = live && matches!(event, HarnessEvent::Finished(_));
        if live && let HarnessEvent::ToolSignIn(address) = &event {
            open_sign_in(address);
        }
        model.hear(session, event);
        let history_ends = !live && Some(&seq) >= self.history.get(&key);
        if files_moved && !live {
            self.moved_in_history.insert(key.clone());
        }
        if (files_moved && live) || (history_ends && self.moved_in_history.remove(&key)) {
            self.refresh(model, session);
            model.change(|state| state.with_tree_stale().open_files_wanted(session));
        }
        if finished {
            model.change(|state| state.agent_finished(session));
        }
    }

    /// Tells the window whether the server is busy with something about a session's folder, when that has changed.
    fn publish_working(&self, model: &Model) {
        let working = self
            .links
            .values()
            .any(|link| link.waiting.values().any(Pending::is_git));
        if model.read(|screen| screen.git_working()) != working {
            model.update(|screen| *screen = std::mem::take(screen).with_git_working(working));
        }
    }

    /// Does what the answer to a request calls for.
    fn answered(&mut self, model: &Model, host: &Host, pending: Pending, response: Response) {
        let failure = match &response {
            Response::Failed { message } => Some(message.clone()),
            _ => None,
        };
        match pending {
            Pending::Nothing => {
                if let Some(message) = failure {
                    eprintln!("the server could not do what was asked: {message}");
                }
            }
            Pending::Discover(origin, id) => {
                let found = match response {
                    Response::Discovery(found) => found,
                    _ => Discovery::default(),
                };
                if origin.is_none() && !found.settings.is_empty() {
                    let _ = pm_store::save_text(&format!("discovery-{id}"), &found.to_text());
                }
                model.change(|state| state.with_discovery_of(origin, &id, found));
            }
            Pending::SignInSession => {
                model.change(WorkspaceState::sign_in_code_ended);
                if let Some(message) = failure {
                    eprintln!("sign-in failed: {message}");
                }
            }
            Pending::SignIn(agent, login) => {
                model.update(|screen| *screen = std::mem::take(screen).signed_in(agent, login));
                if let Some(message) = failure {
                    eprintln!("sign-in failed: {message}");
                } else if let Some(id) = self.agent_id(agent) {
                    self.ask(
                        &None,
                        Request::Discover { agent: id.clone() },
                        Pending::Discover(None, id),
                    );
                }
            }
            Pending::Sessions(origin) => {
                if let Response::Sessions { sessions } = response {
                    self.adopt(model, &origin, sessions);
                    if origin.is_none() {
                        crate::startup::sessions_listed();
                    }
                    self.ask(
                        &origin,
                        Request::Terminals,
                        Pending::Terminals(origin.clone()),
                    );
                } else if origin.is_none() {
                    self.resume = None;
                }
            }
            Pending::OpenTerminal(tab) => match response {
                Response::Terminal { terminal } => self.opened_terminal(model, host, tab, terminal),
                Response::Failed { message } => {
                    self.held.remove(&tab);
                    let report = format!("\r\ncould not start a shell: {message}\r\n");
                    model.update(|screen| screen.terminal_output(tab, report.as_bytes()));
                }
                _ => {}
            },
            Pending::Terminals(origin) => {
                if let Response::Terminals { terminals } = response {
                    self.adopt_terminals(model, &origin, terminals);
                }
            }
            Pending::Library(project, agent) => match response {
                Response::Library {
                    product,
                    items,
                    withheld,
                } => model
                    .change(|state| state.with_library(project, agent, product, items, withheld)),
                other => {
                    let reason = Self::trouble_of(other);
                    model.change(|state| state.with_library_failed(reason));
                }
            },
            Pending::Created(project) => match response {
                Response::Created { path } => {
                    model.change(|state| state.with_customization_created(project, path))
                }
                other => {
                    let reason = Self::trouble_of(other);
                    model.change(|state| state.with_customization_failed(reason));
                }
            },
            Pending::ToolSets(project, agent) => match response {
                Response::ToolSets {
                    product,
                    sets,
                    withheld,
                } => model
                    .change(|state| state.with_tool_sets(project, agent, product, sets, withheld)),
                other => {
                    let reason = Self::trouble_of(other);
                    model.change(|state| state.with_library_failed(reason));
                }
            },
            Pending::TraceSessions => {
                let answer = match response {
                    Response::TraceSessions { sessions } => Ok(sessions),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_trace_sessions(answer));
            }
            Pending::TraceSpans(session) => {
                if let Response::TraceSpans { session, spans } = response {
                    model.change(|state| state.with_trace_spans(session, spans));
                } else {
                    model.change(|state| state.with_trace_spans(session, Vec::new()));
                }
            }
            Pending::AllInsights => {
                let answer = match response {
                    Response::Insights { report } => Ok(report),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_all_insights(answer));
            }
            Pending::ExportTraces => {
                let saved = match response {
                    Response::ExportedTraces { text } => crate::work::traces::save_export(&text),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_traces_exported(saved));
            }
            Pending::DeleteTraces => {
                let answer = match response {
                    Response::Done => Ok(()),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_traces_deleted(answer));
            }
            Pending::Phones(host) => {
                let answer = match response {
                    Response::Phones { access } => Ok((access, None)),
                    Response::PhonePairing { link, access, .. } => Ok((access, Some(link))),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_phone_answer(host, answer));
            }
            Pending::Usage(host, days) => {
                let answer = match response {
                    Response::UsageReport { report } => Ok(report),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_usage_report(host, days, answer));
            }
            Pending::Diagnostics(host) => {
                let answer = match response {
                    Response::Diagnostics { files } => Ok(files),
                    other => Err(Self::trouble_of(other)),
                };
                self.diagnosed(model, &host, answer);
            }
            Pending::McpServers => {
                if let Response::McpServers { servers } = response {
                    model.change(|state| state.with_mcp_servers(servers));
                }
            }
            Pending::BrowserSites(fetch) => {
                if let Response::BrowserSites { sites } = response {
                    self.sites_fetched(fetch, sites);
                }
            }
            Pending::SiteChange(sent) => self.site_change_answered(sent, response),
            Pending::ModelServers => match response {
                Response::ModelServers { servers } => {
                    let mut agents = Vec::new();
                    model.change(|state| {
                        let state = state.with_model_servers(servers);
                        agents = state
                            .settings_servers
                            .agents
                            .iter()
                            .map(|agent| agent.id.clone())
                            .collect();
                        state
                    });
                    self.agents = agents;
                }
                other => {
                    let reason = Self::trouble_of(other);
                    model.change(|state| state.with_model_servers_failed(reason));
                }
            },
            Pending::ModelSlots => match response {
                Response::ModelSlots { slots, presets } => {
                    let book = pm_harness::SlotBook { slots, presets };
                    model.change(|state| state.with_model_slots(book));
                }
                other => {
                    let reason = Self::trouble_of(other);
                    model.change(|state| state.with_model_slots_failed(reason));
                }
            },
            Pending::FoundModels(ticket) => {
                let answer = match response {
                    Response::FoundModels {
                        error: Some(reason),
                        ..
                    } => Err(reason),
                    Response::FoundModels { models, .. } => Ok(models),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_found_models(ticket, answer));
            }
            Pending::Tools(query) => {
                let answer = match response {
                    Response::ToolListings { listings } => Ok(listings),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_tool_listings(&query, answer));
            }
            Pending::Owners => {
                let listed = match response {
                    Response::Owners { owners } => Ok(owners
                        .into_iter()
                        .map(|owner| Found {
                            name: owner.login.clone(),
                            detail: match owner.organization {
                                true => "Organization".to_owned(),
                                false => "Personal repositories".to_owned(),
                            },
                            value: owner.login,
                            kind: Kind::Owner(owner.organization),
                        })
                        .collect()),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_owners(listed));
            }
            Pending::Repositories(login) => {
                let listed = match response {
                    Response::Repositories { repositories } => Ok(repositories
                        .into_iter()
                        .map(|repository| Found {
                            name: repository.name,
                            detail: match repository.private {
                                true => format!("Private · {}", repository.description),
                                false => repository.description,
                            },
                            value: repository.url,
                            kind: Kind::Repository,
                        })
                        .collect()),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_repositories(&login, listed));
            }
            Pending::Folders(requested) => {
                let listed = match response {
                    Response::Folders { path, names } => Ok((path, names)),
                    other => Err(Self::trouble_of(other)),
                };
                model.update(|screen| {
                    *screen = std::mem::take(screen).with_folders(&requested, listed);
                });
            }
            Pending::Added => match response {
                Response::Directory { path } => {
                    model.change(|state| state.adder_landed(&path));
                    if let Some(paths) = model.read(Screen::project_paths) {
                        self.save_projects(paths);
                    }
                    self.relist();
                }
                Response::Failed { message } => {
                    model.change(|state| state.adder_failed(&message));
                }
                _ => {}
            },
            Pending::Files(key) => {
                if let Response::Files {
                    paths,
                    folders,
                    ignored,
                } = response
                {
                    model.change(|state| state.with_files(&key, paths, folders, ignored));
                }
            }
            Pending::Insights(project) => {
                let report = match response {
                    Response::Insights { report } => Ok(report),
                    other => Err(Self::trouble_of(other)),
                };
                model.change(|state| state.with_insights(project, report));
            }
            Pending::Branches(project) => {
                if let Response::Branches { names } = response {
                    model.change(|state| state.with_branches(project, names));
                }
            }
            Pending::DevContainer(project) => {
                if let Response::DevContainer { configured } = response {
                    model.change(|state| state.with_devcontainer(project, configured));
                }
            }
            Pending::Submodules(project) => {
                if let Response::Submodules { paths } = response {
                    model.change(|state| state.with_submodules(project, paths));
                }
            }
            Pending::DependencyAudit(directory) => {
                if let Response::DependencyAudit { audit: Some(audit) } = response {
                    let on = host.clone();
                    model.change(|state| state.with_dependency_audit(on, directory, audit));
                }
            }
            Pending::Allowance(agent, login) => {
                let limits = match response {
                    Response::Allowance { limits } => limits.map(|allowance| allowance.0),
                    _ => None,
                };
                model.change(|state| state.with_allowance(agent, login, limits));
            }
            Pending::Identity(agent, naming) => {
                if let Response::Identity { default, selected } = response {
                    model.update(|screen| {
                        *screen = screen.clone().in_workspace(|state| {
                            state.with_identity(agent, default, selected, naming)
                        });
                    });
                }
            }
            Pending::Start(session) => match response {
                Response::Started {
                    session: number,
                    directory,
                    branch,
                    head,
                    skipped,
                    tree,
                } => {
                    if self.cancelled.remove(&session) {
                        self.ask(
                            host,
                            Request::CloseSession {
                                session: number,
                                discard: true,
                            },
                            Pending::Nothing,
                        );
                        return;
                    }
                    self.numbers.insert(session, (host.clone(), number));
                    self.positions.insert((host.clone(), number), session);
                    self.claim_shells(model, session);
                    if let Some(client) = self.links.get(host).and_then(|link| link.client.as_ref())
                    {
                        client.watch(number, 0);
                    }
                    model.update(|screen| {
                        *screen = std::mem::take(screen).in_workspace(|state| {
                            state.worktree_ready(
                                session,
                                &directory,
                                branch.as_deref(),
                                head.as_deref(),
                            )
                        });
                        let Screen::Workspace(state) = screen;
                        if let Some(held) = state.sessions.get_mut(session) {
                            held.tree = tree.clone();
                        }
                        for (path, reason) in &skipped {
                            *screen = std::mem::take(screen).in_workspace(|state| {
                                state.noted(
                                    session,
                                    &format!("Could not check out the submodule {path}: {reason}"),
                                )
                            });
                        }
                    });
                    for (seq, event) in self
                        .early
                        .remove(&(host.clone(), number))
                        .unwrap_or_default()
                    {
                        self.heard(model, host, number, seq, event);
                    }
                }
                Response::Failed { message } if !self.cancelled.contains(&session) => {
                    model.change(|state| state.heard(session, HarnessEvent::Failed(message)));
                }
                Response::Failed { .. } => {
                    self.cancelled.remove(&session);
                }
                _ => {}
            },
            Pending::Continue(number) => {
                if let Response::Failed { message } = response {
                    self.chat_continued(model, host, number, None, Some(message));
                }
            }
            Pending::Delete(number) => {
                if let Some(position) = self.positions.get(&(host.clone(), number)).copied() {
                    model.change(|state| match response {
                        Response::Done => state.removed_session(position),
                        Response::Failed { message } => {
                            state.git_failed(&format!("Could not delete the session: {message}"))
                        }
                        _ => state,
                    });
                }
            }
            Pending::Close(number) => {
                if let Some(position) = self.positions.get(&(host.clone(), number)).copied() {
                    let chat =
                        Self::session_of(model, position).is_some_and(|placement| placement.chat);
                    model.change(|state| match response {
                        Response::Done => state.closed_session(position, false, false),
                        Response::Uncommitted => state.asking_to_close(position),
                        Response::Failed { message } if chat => {
                            state.noted(position, &format!("Could not close the chat: {message}"))
                        }
                        Response::Failed { message } => {
                            state.git_failed(&format!("Could not close the session: {message}"))
                        }
                        _ => state,
                    });
                }
            }
            Pending::Inspect(session) => {
                if let Response::Inspected {
                    changes,
                    commits,
                    branch,
                    head,
                    tracking,
                    operation,
                    repositories,
                } = response
                {
                    model.update(|screen| {
                        *screen = std::mem::take(screen)
                            .in_workspace(|state| state.refreshed(session, &changes, commits))
                            .in_workspace(|state| {
                                state.checked_out(session, branch.as_deref(), head.as_deref())
                            })
                            .in_workspace(|state| {
                                state.tracked(session, branch.as_deref(), tracking, operation)
                            })
                            .in_workspace(|state| state.with_standings(session, repositories));
                    });
                } else if let Some(message) = failure {
                    let reason = format!("Could not read the folder: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                if self.read_again.remove(&session) {
                    self.refresh(model, session);
                }
            }
            Pending::Standing(session) => {
                if let Response::Standing {
                    branch,
                    head,
                    tracking,
                    operation,
                    repositories,
                    repository: _,
                } = response
                {
                    model.change(|state| {
                        state.with_standing(
                            session,
                            pm_components::lazy_diffs::Standing {
                                branch,
                                head,
                                tracking,
                                operation,
                                repositories,
                            },
                        )
                    });
                }
            }
            Pending::Diffs(session, asked) => {
                let files = match response {
                    Response::Diffs { files } => files,
                    _ => Vec::new(),
                };
                model.change(|state| state.with_diffs(session, &asked, files));
            }
            Pending::Stage(session) => {
                if let Some(message) = failure {
                    let reason = format!("Could not stage the files: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                self.refresh(model, session);
            }
            Pending::Git(session, what) => {
                model.change(|state| state.remote_done(session, None));
                if let Some(message) = failure {
                    let reason = format!("Could not {what}: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                self.refresh(model, session);
            }
            Pending::Write(session, path) => {
                let failed = failure.is_some();
                if let Some(message) = failure {
                    let reason = format!("Could not save {path}: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                model.change(|state| state.with_file_written(session, &path, failed));
                self.refresh(model, session);
            }
            Pending::Entry(session, what) => {
                if let Response::Edited { files } = response {
                    model.change(|state| state.with_edited_files(session, files));
                } else if let Some(message) = failure {
                    let reason = format!("Could not {what}: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                model.change(|state| state.with_tree_stale());
                self.refresh(model, session);
            }
            Pending::Imported(session) => {
                if let Some(message) = failure {
                    let reason = format!("Could not bring it in: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                let left = self
                    .importing
                    .get(&session)
                    .map_or(0, |left| left.saturating_sub(1));
                if left == 0 {
                    self.importing.remove(&session);
                    model.change(|state| state.with_tree_stale());
                    self.refresh(model, session);
                } else {
                    self.importing.insert(session, left);
                }
            }
            Pending::SubmoduleHeads(session) => {
                if let Response::SubmoduleHeads { heads, folder } = response {
                    model.change(|state| state.with_submodule_heads(session, heads, folder));
                }
            }
            Pending::SessionBranches(session) => {
                if let Response::Branches { names } = response {
                    model.change(|state| state.with_session_branches(session, names));
                }
            }
            Pending::ReadFile(session, path, head) => {
                let read = match response {
                    Response::File {
                        text,
                        truncated,
                        language,
                    } => Ok((text, truncated, language)),
                    Response::Failed { message } => Err(message),
                    _ => Err("the server answered with something else".to_owned()),
                };
                model.update(|screen| {
                    *screen = std::mem::take(screen).with_file(session, &path, head, read);
                });
            }
            Pending::ReadPicture(session, path, head) => match response {
                Response::Bytes { bytes, truncated } => self.spawn(move |reporter| {
                    let read = picture::decode(&bytes, truncated);
                    let _ = reporter.send(Job::Pictured(session, path, head, read));
                }),
                other => {
                    let reason = match other {
                        Response::Failed { message } => message,
                        _ => "the server answered with something else".to_owned(),
                    };
                    model.update(|screen| {
                        *screen =
                            std::mem::take(screen).with_picture(session, &path, head, Err(reason));
                    });
                }
            },
            Pending::Figure(key) => {
                let read = match response {
                    Response::Bytes { bytes, truncated } => Ok((bytes, truncated)),
                    Response::Failed { message } => Err(message),
                    _ => Err("the server answered with something else".to_owned()),
                };
                match read {
                    Ok((bytes, truncated)) => self.spawn(move |reporter| {
                        let drawn = picture::figure(&bytes, truncated);
                        let _ = reporter.send(Job::Figure(key, drawn));
                    }),
                    Err(reason) => model.update(|screen| {
                        *screen = std::mem::take(screen).with_figure(key, Err(reason));
                    }),
                }
            }
            Pending::Commit(session, push) => {
                let failed = failure.is_some();
                if let Some(message) = failure {
                    let reason = format!("The commit failed: {message}");
                    model.change(|state| state.git_failed(&reason));
                }
                if failed || !push {
                    model.change(|state| state.remote_done(session, None));
                }
                self.refresh(model, session);
                if push && !failed {
                    self.ask_in_repository(
                        model,
                        session,
                        |directory| Request::Sync {
                            directory,
                            operation: "push".to_owned(),
                        },
                        Pending::Remote(session),
                    );
                }
            }
            Pending::Remote(session) => {
                model.change(|state| state.remote_done(session, failure));
                self.refresh(model, session);
            }
            Pending::PullRequest(session) => {
                if let Response::PullRequest { request, host } = response {
                    model.change(|state| state.with_pull_request(session, request, host));
                }
            }
            Pending::PullRequestActed(session) => {
                let (request, compare) = match response {
                    Response::PullRequestActed { request, compare } => (request, compare),
                    _ => (None, None),
                };
                if let Some(address) = compare
                    && let Err(reason) = pm_harness::open_address(&address)
                {
                    eprintln!("could not open the page to open a pull request on: {reason}");
                }
                model.change(|state| state.pull_request_done(session, request, failure));
                self.refresh(model, session);
            }
            Pending::BranchInfo(session, branch) => {
                if let Response::BranchInfo {
                    remotes,
                    remote_branches,
                    unmerged,
                    unpushed,
                    elsewhere,
                    follows,
                } = response
                {
                    let info = pm_git::BranchInfo {
                        remotes,
                        remote_branches,
                        unmerged,
                        unpushed,
                        elsewhere,
                        follows,
                    };
                    model.change(|state| state.with_branch_info(session, branch, info));
                }
            }
            Pending::Stashes(session) => {
                if let Response::Stashes { stashes } = response {
                    model.change(|state| state.with_stashes(session, stashes));
                }
            }
            Pending::Log(session) => {
                if let Response::Log { commits } = response {
                    model.change(|state| state.with_history(session, commits));
                }
            }
            Pending::Fork(session) => match response {
                Response::Sessions { sessions } => {
                    let branched = sessions.first().map(|info| (host.clone(), info.session));
                    self.adopt(model, host, sessions);
                    if let Some(position) = branched.and_then(|key| self.positions.get(&key)) {
                        let open = pm_components::target::Target::Sidebar(
                            pm_components::areas::SidebarEvent::Session(*position),
                        );
                        model.change(|state| state.handle(Event::pressing(open)));
                    }
                }
                _ => {
                    let reason = format!(
                        "Could not branch from this reply: {}",
                        failure.unwrap_or_else(|| "the server answered something else".to_owned())
                    );
                    model.change(|state| state.noted(session, &reason));
                }
            },
            Pending::Grammar(_)
            | Pending::Opened(..)
            | Pending::Completions(..)
            | Pending::CompletionResolved(..)
            | Pending::Hovered(..)
            | Pending::Definitions(..)
            | Pending::Base(..)
            | Pending::Symbols(..)
            | Pending::Chats(_)
            | Pending::Problems(_)
            | Pending::Blame(..)
            | Pending::Highlights(..)
            | Pending::Signature(..)
            | Pending::ProjectSearch(..)
            | Pending::SemanticTokens(..)
            | Pending::InlayHints(..)
            | Pending::DocumentLinks(..)
            | Pending::LinkResolved(_)
            | Pending::ColorPresentations(..)
            | Pending::Colors(..)
            | Pending::InlineValues(..)
            | Pending::CodeLenses(..)
            | Pending::LensPressed(_)
            | Pending::RenameTarget(_)
            | Pending::Renamed(_)
            | Pending::CodeActions(..)
            | Pending::Lightbulb(..)
            | Pending::Compared(..)
            | Pending::TookAction(_)
            | Pending::SourceOffered(_)
            | Pending::SourceTaken(_)
            | Pending::Permalink(_)
            | Pending::FileHistory(..)
            | Pending::Revision(..)
            | Pending::LocalHistory(..)
            | Pending::Version(..)
            | Pending::Conflict(..)
            | Pending::Revisions(..)
            | Pending::Formatted(..)
            | Pending::FoldingRanges(..)
            | Pending::LinkedRanges(..)
            | Pending::Extensions
            | Pending::ExtensionPreview(_)
            | Pending::ExtensionAssets(_)
            | Pending::ExtensionCommand(_) => self.answered_code(model, host, pending, response),
            Pending::DebugScenarios(_)
            | Pending::DebugProcesses(_)
            | Pending::DebugStarted(_)
            | Pending::Debugs(_)
            | Pending::DebugWatched(_)
            | Pending::DebugRewatched(_) => self.answered_debug(model, pending, response),
            Pending::Tasks(_) | Pending::RunnableTasks(_) | Pending::Toolchains(_) => {
                self.answered_tasks(model, pending, response)
            }
            Pending::MachineSettings | Pending::LatestRelease | Pending::Update => {
                self.answered_machine(model, pending, response)
            }
            Pending::Back(session, failing) => {
                if let Some(message) = failure {
                    let reason = format!("{failing}: {message}");
                    model.change(|state| state.noted(session, &reason));
                }
            }
        }
    }

    /// Sends what is done to the shell of `tab` to the server that runs it, or keeps it until the server says which shell that is.
    fn ask_terminal(&mut self, tab: u64, item: Held) {
        if let Some(queue) = self.held.get_mut(&tab) {
            queue.push(item);
            return;
        }
        if let Some((host, terminal)) = self.tabs.get(&tab).cloned() {
            self.send_to_terminal(&host, tab, terminal, item);
        }
    }

    /// Asks the server on `host` to do `item` to its shell numbered `terminal`, which is the shell of `tab`.
    fn send_to_terminal(&mut self, host: &Host, tab: u64, terminal: u64, item: Held) {
        let request = match item {
            Held::Input(data) => Request::TerminalInput { terminal, data },
            Held::Resize(columns, rows) => Request::ResizeTerminal {
                terminal,
                columns,
                rows,
            },
            Held::Close => {
                self.tabs.remove(&tab);
                self.shells.remove(&(host.clone(), terminal));
                Request::CloseTerminal { terminal }
            }
            Held::Pin(project) => Request::PinTerminal { terminal, project },
        };
        self.ask(host, request, Pending::Nothing);
    }

    /// Takes in the server's number for the shell of `tab`: what was done to it meanwhile is sent, and what it printed meanwhile is shown.
    fn opened_terminal(&mut self, model: &Model, host: &Host, tab: u64, terminal: u64) {
        self.tabs.insert(tab, (host.clone(), terminal));
        self.shells.insert((host.clone(), terminal), tab);
        if let Some(client) = self.links.get(host).and_then(|link| link.client.as_ref()) {
            client.watch_terminal(terminal, 0);
        }
        if let Some(data) = self.unclaimed.remove(&(host.clone(), terminal)) {
            model.update(|screen| screen.terminal_output(tab, &data));
        }
        for item in self.held.remove(&tab).unwrap_or_default() {
            self.send_to_terminal(host, tab, terminal, item);
        }
        if let Some(session) = model.read(|screen| {
            let Screen::Workspace(state) = screen;
            state
                .sessions
                .iter()
                .position(|held| held.terminals.iter().any(|shell| shell.id == tab))
        }) {
            self.claim_shells(model, session);
        }
    }

    /// Has the server make every shell the session at `session` shows belong to it, once the server has numbered both, so that closing the session ends them: a shell opened on the page for starting work moves to the session started there without the server knowing.
    fn claim_shells(&mut self, model: &Model, session: usize) {
        let Some((_, number)) = self.server_number(session) else {
            return;
        };
        let tabs: Vec<u64> = model.read(|screen| {
            let Screen::Workspace(state) = screen;
            state
                .sessions
                .get(session)
                .map(|held| held.terminals.iter().map(|shell| shell.id).collect())
                .unwrap_or_default()
        });
        for tab in tabs {
            if let Some((host, terminal)) = self.tabs.get(&tab).cloned() {
                self.ask(
                    &host,
                    Request::ClaimTerminal {
                        terminal,
                        session: number,
                    },
                    Pending::Nothing,
                );
            }
        }
    }

    /// Adds a tab for each shell of the server on `origin` that runs in the folder of a session the window shows and has no tab yet, as after a reconnect; a pinned shell whose session is closed or gone shows on the page of the project it is kept with. It never starts a shell that was not running.
    fn adopt_terminals(
        &mut self,
        model: &Model,
        origin: &Host,
        terminals: Vec<pm_protocol::TerminalInfo>,
    ) {
        for info in terminals {
            let key = (origin.clone(), info.terminal);
            if self.shells.contains_key(&key) {
                continue;
            }
            let open = model.read(|screen| {
                let Screen::Workspace(state) = screen;
                state
                    .session_in(origin, &info.directory)
                    .filter(|position| !state.sessions[*position].closed)
            });
            let mut session = open;
            if open.is_none() {
                match &info.pinned {
                    Some(folder) => model.update(|screen| {
                        let Screen::Workspace(state) = screen;
                        session = state.pinned_home(origin, folder);
                    }),
                    None => {
                        session = model.read(|screen| screen.session_in(origin, &info.directory));
                    }
                }
            }
            let Some(session) = session else {
                continue;
            };
            let mut adopted = None;
            model.update(|screen| {
                adopted =
                    screen.adopt_terminal(session, info.columns, info.rows, info.pinned.is_some());
            });
            let Some(tab) = adopted else {
                continue;
            };
            self.tabs.insert(tab, key.clone());
            self.shells.insert(key.clone(), tab);
            if let Some(client) = self.links.get(origin).and_then(|link| link.client.as_ref()) {
                client.watch_terminal(info.terminal, 0);
            }
        }
    }

    /// Asks the server of the chat at `session` to continue it as a session in the project at `project`, in a worktree made from `base`, when the project is on the chat's machine; the session is called what the chat is.
    fn continue_chat(&mut self, model: &Model, session: usize, project: usize, base: String) {
        let placement = Self::session_of(model, session);
        let repository = model.read(|state| {
            let machine = placement.as_ref().map(|placement| &placement.host)?;
            state
                .projects
                .get(project)
                .filter(|held| held.host() == *machine)
                .map(|held| held.directory().to_string_lossy().into_owned())
        });
        let (Some(placement), Some(repository), Some((host, number))) =
            (placement, repository, self.numbers.get(&session).cloned())
        else {
            model.change(|state| {
                state.chat_continued(
                    session,
                    None,
                    Some("the chat or the project is not on a server"),
                )
            });
            return;
        };
        self.ask(
            &host,
            Request::ContinueChat {
                session: number,
                repository,
                base,
                title: placement.title,
            },
            Pending::Continue(number),
        );
    }

    /// Takes in how continuing the chat numbered `chat` on `host` went: the session that continues it is listed and shown, or the chat is told why there is none.
    fn chat_continued(
        &mut self,
        model: &Model,
        host: &Host,
        chat: u64,
        started: Option<pm_protocol::SessionInfo>,
        failure: Option<String>,
    ) {
        let number = started.as_ref().map(|info| info.session);
        if let Some(info) = started {
            self.adopt(model, host, vec![info]);
        }
        let Some(position) = self.positions.get(&(host.clone(), chat)).copied() else {
            return;
        };
        let session =
            number.and_then(|number| self.positions.get(&(host.clone(), number)).copied());
        model.change(|state| state.chat_continued(position, session, failure.as_deref()));
    }

    /// Adds the sessions of the server of `origin` that the window does not show yet, starts watching them, and takes in what their agents did before the window knew them.
    fn adopt(&mut self, model: &Model, origin: &Host, sessions: Vec<pm_protocol::SessionInfo>) {
        let fresh: Vec<_> = sessions
            .into_iter()
            .filter(|info| !self.positions.contains_key(&(origin.clone(), info.session)))
            .collect();
        for info in &fresh {
            self.history
                .insert((origin.clone(), info.session), info.last_seq);
        }
        let mut added = Vec::new();
        model.update(|screen| {
            let (next, mapping) = std::mem::take(screen).restored(origin, &fresh);
            *screen = next;
            added = mapping;
        });
        for (position, number) in added {
            if let Some(receipt) = self
                .read_receipts
                .iter()
                .find(|receipt| receipt.host == *origin && receipt.number == number)
            {
                model.update(|state| {
                    let session = &mut state.sessions[position];
                    session.read_through = receipt.through;
                    session.marked_unread = receipt.marked;
                    session.hold_unread = receipt.marked;
                });
            }
            if let Some(saved) = self
                .saved_browsers
                .iter()
                .find(|saved| saved.host == *origin && saved.number == number)
            {
                let (tabs, active, tools, width) = saved.tabs();
                model.update(|state| {
                    state.restore_session_browser(position, &tabs, active, tools, width);
                });
            }
            self.forgotten.remove(&(origin.clone(), number));
            self.numbers.insert(position, (origin.clone(), number));
            self.positions.insert((origin.clone(), number), position);
            if let Some(client) = self.links.get(origin).and_then(|link| link.client.as_ref()) {
                client.watch(number, 0);
            }
            for (seq, event) in self
                .early
                .remove(&(origin.clone(), number))
                .unwrap_or_default()
            {
                self.heard(model, origin, number, seq, event);
            }
        }
        self.finish_resuming(model, origin);
    }

    /// Opens the session the window was left on, and scrolls the sidebar as it was, once the server of `origin` that holds the session has listed its sessions.
    fn finish_resuming(&mut self, model: &Model, origin: &Host) {
        if self
            .resume
            .as_ref()
            .is_none_or(|view| view.home() != *origin)
        {
            return;
        }
        let Some(view) = self.resume.take() else {
            return;
        };
        let position = view
            .session()
            .and_then(|key| self.positions.get(&key).copied());
        model.update(|screen| {
            let Screen::Workspace(state) = screen;
            *state = view.reopen(std::mem::replace(state, WorkspaceState::new(&[])), position);
        });
    }

    /// The machines whose servers are asked what their sessions used: this one, then every other the window is connected to, in the order of their names.
    fn usage_hosts(&self) -> Vec<Host> {
        let mut others: Vec<Host> = self
            .links
            .keys()
            .filter(|host| host.is_some())
            .cloned()
            .collect();
        others.sort();
        std::iter::once(None).chain(others).collect()
    }

    /// Why `response` is not the answer that was waited for.
    fn trouble_of(response: Response) -> String {
        match response {
            Response::Failed { message } => message,
            _ => "the server answered with something else".to_owned(),
        }
    }

    /// Adds the projects another client added on this machine.
    fn projects_changed(model: &Model, paths: &[String]) {
        model.update(|screen| {
            let mut next = std::mem::take(screen);
            for path in paths {
                next = next.in_workspace(|state| state.with_project(path));
            }
            *screen = next;
        });
    }

    /// Where the session at `session` works.
    fn session_of(model: &Model, session: usize) -> Option<Placement> {
        model.read(|state| {
            let held = state.sessions.get(session)?;
            let repository = match held.project {
                Some(project) => state
                    .projects
                    .get(project)?
                    .directory()
                    .to_string_lossy()
                    .into_owned(),
                None => String::new(),
            };
            Some(Placement {
                host: state.machine_of(held)?,
                directory: held.directory.clone(),
                agent: held.agent,
                base: held.base.clone(),
                repository,
                chat: held.is_chat(),
                title: held.title.clone(),
                submodule: held.submodule.clone(),
            })
        })
    }

    /// The branch the session at `session` has checked out, or nothing when it is at a bare commit or not known.
    fn branch_of(model: &Model, session: usize) -> Option<String> {
        model.read(|state| {
            state
                .sessions
                .get(session)
                .filter(|held| held.on_branch && !held.branch.is_empty())
                .map(|held| held.branch.clone())
        })
    }

    /// Asks the machine the session at `session` is on for what `make` builds from the folder of the repository the git panel works on: the session's folder, or the submodule picked in it.
    fn ask_in_repository(
        &mut self,
        model: &Model,
        session: usize,
        make: impl FnOnce(String) -> Request,
        pending: Pending,
    ) {
        let submodule = model.read(|screen| screen.repository_of(session));
        self.ask_in_folder(
            model,
            session,
            |directory| make(inside(directory, submodule.as_deref())),
            pending,
        );
    }

    /// Asks the machine the session at `session` is on for what `make` builds from its folder; nothing is asked for a chat whose scratch folder its server has yet to make.
    fn ask_in_folder(
        &mut self,
        model: &Model,
        session: usize,
        make: impl FnOnce(String) -> Request,
        pending: Pending,
    ) {
        if let Some(placement) = Self::session_of(model, session)
            .filter(|placement| !(placement.chat && placement.directory.is_empty()))
        {
            self.ask(&placement.host, make(placement.directory), pending);
        }
    }

    /// Asks the server of the session at `session` to write what was read for its folder, and tells the reader what was left out.
    fn import(&mut self, model: &Model, session: usize, gathered: import::Gathered) {
        if !gathered.skipped.is_empty() {
            let reason = format!(
                "Not everything was brought in: {}",
                gathered.skipped.join("; ")
            );
            model.change(|state| state.git_failed(&reason));
        }
        if Self::session_of(model, session).is_none() {
            return;
        }
        *self.importing.entry(session).or_default() += gathered.changes.len();
        for change in gathered.changes {
            self.ask_in_folder(
                model,
                session,
                |directory| entry_request(change, directory),
                Pending::Imported(session),
            );
        }
    }

    /// Looks at the folder of the session at `session` again, for its changes and commits. Nothing is asked about a chat, which has no branch, worktree or diff.
    fn refresh(&mut self, model: &Model, session: usize) {
        let Some(placement) = Self::session_of(model, session) else {
            return;
        };
        if placement.chat {
            return;
        }
        model.change(|state| state.bases_wanted(session));
        let inspecting = self.links.get(&placement.host).is_some_and(|link| {
            link.waiting
                .values()
                .any(|pending| matches!(pending, Pending::Inspect(held) if *held == session))
        });
        if inspecting {
            self.read_again.insert(session);
            return;
        }
        let log = model.read(|screen| screen.graph_wanted());
        self.ask(
            &placement.host,
            Request::Standing {
                directory: placement.directory.clone(),
            },
            Pending::Standing(session),
        );
        self.ask(
            &placement.host,
            Request::Inspect {
                directory: placement.directory.clone(),
                base: placement.base,
            },
            Pending::Inspect(session),
        );
        self.ask(
            &placement.host,
            Request::SubmoduleHeads {
                directory: placement.directory.clone(),
            },
            Pending::SubmoduleHeads(session),
        );
        let asking_pull = self.links.get(&placement.host).is_some_and(|link| {
            link.waiting
                .values()
                .any(|pending| matches!(pending, Pending::PullRequest(held) if *held == session))
        });
        if !asking_pull && let Some(branch) = Self::branch_of(model, session) {
            self.ask(
                &placement.host,
                Request::PullRequest {
                    directory: placement.directory.clone(),
                    branch,
                },
                Pending::PullRequest(session),
            );
        }
        if let Some(all) = log {
            let submodule = model.read(|screen| screen.repository_of(session));
            self.ask(
                &placement.host,
                Request::Log {
                    directory: inside(placement.directory, submodule.as_deref()),
                    limit: GRAPH_LIMIT,
                    all,
                },
                Pending::Log(session),
            );
        }
    }
}

/// The longest side of a decoded preview, in pixels.
const PREVIEW_SIDE: u32 = 512;

/// The picture in the file at `path`, shrunk to a preview, or nothing when the file is not a picture.
fn decode_preview(path: &str) -> Option<ImageData> {
    let decoded = image::open(path)
        .ok()?
        .thumbnail(PREVIEW_SIDE, PREVIEW_SIDE);
    let rgba = decoded.to_rgba8();
    ImageData::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Shows `directory` in the file manager of this machine.
fn show_in_file_manager(directory: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener)
        .arg(directory)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Opens the sign-in page at `address` a tool server of an agent wants, in the reader's browser on this machine; a page that cannot be opened is reported on standard error, and the session still shows its address.
fn open_sign_in(address: &str) {
    if let Err(reason) = pm_harness::open_address(address) {
        eprintln!("could not open a tool server's sign-in page: {reason}");
    }
}
