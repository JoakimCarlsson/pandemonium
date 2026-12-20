//! Tests of starting chats and closing sessions.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use super::*;

/// Runs `git` with `arguments` in `folder` and panics when it fails.
fn git(folder: &Path, arguments: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(arguments)
        .current_dir(folder)
        .status()
        .expect("git");
    assert!(status.success(), "git {arguments:?} failed");
}

/// A repository with one commit and a worktree beside it, both under a fresh folder of `build/` named `name`; returns the two folders.
fn repository_with_worktree(name: &str) -> (PathBuf, PathBuf) {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build")
        .join(name);
    let _ = std::fs::remove_dir_all(&base);
    let repository = base.join("repository");
    std::fs::create_dir_all(&repository).expect("folder");
    let repository = repository.canonicalize().expect("folder");
    git(&repository, &["init", "-q"]);
    std::fs::write(repository.join("file"), "one").expect("file");
    git(&repository, &["add", "."]);
    git(&repository, &["commit", "-q", "-m", "first"]);
    let worktree = repository.parent().expect("parent").join("worktree");
    let path = worktree.to_string_lossy().into_owned();
    git(&repository, &["worktree", "add", "-q", "-b", "work", &path]);
    (repository, worktree)
}

/// A session of the first agent that works in `worktree`, a worktree of `repository`.
fn session_in(repository: &Path, worktree: &Path) -> Session {
    let meta = Meta {
        agent: pm_harness::agents()[0].id.to_owned(),
        repository: repository.to_string_lossy().into_owned(),
        directory: worktree.to_string_lossy().into_owned(),
        branch: Some("work".to_owned()),
        head: Some("abc".to_owned()),
        base: None,
        title: "test".to_owned(),
        closed: false,
        updated: 0,
        login: None,
        submodule: None,
        container: false,
        chat: false,
        started_by: None,
    };
    Session::new(
        pm_harness::agents()[0],
        worktree.to_path_buf(),
        Vec::new(),
        meta,
    )
}

/// Opens a shell in `folder` that the server knows by the same name, belonging to `session`.
fn shell_in(core: &Arc<Core>, folder: &Path, session: Option<u64>) -> u64 {
    core.open_shell(
        folder,
        &folder.to_string_lossy(),
        session,
        (80, 24),
        &BTreeMap::new(),
        None,
    )
    .expect("shell")
}

/// Whether the server still holds the shell numbered `number`.
fn alive(core: &Core, number: u64) -> bool {
    core.terminal_infos()
        .iter()
        .any(|info| info.terminal == number)
}

/// Waits briefly for the shell numbered `number` to be gone and returns whether it is.
fn gone(core: &Core, number: u64) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        !alive(core, number)
    })
}

/// Removes what a test left of the session numbered `number` in the app's data folder.
fn forget(number: u64) {
    if let Some(root) = pm_store::data_directory() {
        let _ = std::fs::remove_dir_all(root.join("sessions").join(number.to_string()));
    }
}

/// Closing a session ends the shells that belong to it and those in its worktree and no others, and leaves the worktree's running when the close is refused or another open session shares the worktree.
#[test]
fn closing_a_session_ends_only_the_shells_in_its_worktree() {
    let (repository, worktree) = repository_with_worktree("close-session-test");
    let (first, second) = (4_000_000_001, 4_000_000_002);
    let core = Core::new();
    {
        let mut sessions = core.sessions.lock().expect("sessions");
        sessions.insert(first, session_in(&repository, &worktree));
        sessions.insert(second, session_in(&repository, &worktree));
    }
    let inside = shell_in(&core, &worktree, None);
    let project = shell_in(&core, &repository, None);
    let owned = shell_in(&core, &repository, Some(first));
    let claimed = shell_in(&core, &repository, None);
    assert!(core.claim_terminal(claimed, first));

    assert!(matches!(close_session(&core, first, false), Response::Done));
    assert!(alive(&core, inside), "a shared worktree keeps its shells");
    assert!(gone(&core, owned), "the session's own shell is ended");
    assert!(
        gone(&core, claimed),
        "a shell handed to the session is ended"
    );

    std::fs::write(worktree.join("file"), "changed").expect("file");
    assert!(matches!(
        close_session(&core, second, false),
        Response::Uncommitted
    ));
    assert!(alive(&core, inside), "a refused close ends nothing");

    assert!(matches!(close_session(&core, second, true), Response::Done));
    assert!(gone(&core, inside), "the worktree's shell is ended");
    assert!(alive(&core, project), "the project's shell keeps running");

    core.close_terminal(project);
    forget(first);
    forget(second);
    let _ = std::fs::remove_dir_all(worktree.parent().expect("parent"));
}

/// The number the chat of these tests goes by, which no real session has.
const CHAT: u64 = 4_000_000_401;

/// Starting a chat makes a scratch folder of its own under the app's data folder, whatever folders the request names, and lists it as a chat of no project; archiving it keeps the folder, and removing it deletes the folder with what was written there.
#[test]
fn a_chat_works_in_a_scratch_folder_of_its_own() {
    let folder = pm_store::data_directory()
        .expect("data folder")
        .join("chats")
        .join(CHAT.to_string());
    let _ = std::fs::remove_dir_all(&folder);
    let core = Core::new();
    core.number_from(CHAT);
    let (outbox, _inbox) = std::sync::mpsc::channel();
    let connection = Arc::new(Connection {
        outbox: crate::core::Outbox::new(outbox),
        attached: Mutex::new(HashSet::new()),
    });
    let made = seat(
        &core,
        pm_harness::agents()[0],
        "/elsewhere",
        "/elsewhere",
        "chat",
        Some("main"),
        Some("inner"),
        true,
        true,
    )
    .unwrap_or_else(|reason| panic!("the chat was not made ready: {reason}"));
    assert_eq!(made.number, CHAT);
    assert_eq!(made.folder, folder);
    assert!(folder.is_dir(), "the server makes the scratch folder");
    hold_session_as(&core, Some(&connection), made.number, made.session);

    let info = core.info(CHAT).expect("the chat is listed");
    assert!(info.chat);
    assert_eq!(info.repository, "");
    assert_eq!(info.directory, folder.to_string_lossy());
    assert_eq!(
        (info.branch, info.head, info.base, info.submodule),
        (None, None, None, None)
    );

    std::fs::write(folder.join("note"), "kept").expect("file");
    assert!(matches!(close_session(&core, CHAT, false), Response::Done));
    assert!(folder.join("note").is_file(), "archiving keeps the folder");

    assert!(matches!(close_session(&core, CHAT, true), Response::Done));
    assert!(!folder.exists(), "removing deletes the folder");
    assert!(
        !crate::chats::owns(&folder.join("..")),
        "only a numbered folder is a chat's"
    );
    assert!(core.info(CHAT).is_some_and(|info| info.closed));

    forget(CHAT);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A client rating a reply over a real connection gets `done`, and the session's trace then
/// holds a `rated_bad` outcome for the turn the harness saved, with the reader's note.
#[test]
fn a_rated_reply_lands_in_the_sessions_trace() {
    const RATED: u64 = 4_000_000_301;
    let (repository, worktree) = repository_with_worktree("rate-turn-test");
    let core = Core::new();
    let mut session = session_in(&repository, &worktree);
    session.log.push((
        1,
        pm_harness::Event::Prompted {
            text: "fix the build".to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 7,
            saved: Some("t-7".to_owned()),
        },
    ));
    core.sessions
        .lock()
        .expect("sessions")
        .insert(RATED, session);
    let folder = crate::sessions::history_folder(RATED).expect("folder");
    std::fs::create_dir_all(&folder).expect("folder");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    let address = listener.local_addr().expect("address").to_string();
    let serving = core.clone();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accepted");
        crate::connection::serve(&serving, stream, "token");
    });
    let client = pm_client::Client::connect(
        pm_protocol::Target {
            address,
            token: "token".to_owned(),
        },
        Arc::new(|| {}),
    );
    let id = client.request(Request::RateTurn {
        session: RATED,
        turn: 0,
        good: false,
        note: Some("broke the tests".to_owned()),
    });
    let started = std::time::Instant::now();
    let answer = 'waiting: loop {
        for item in client.incoming() {
            if let pm_client::Incoming::Response { id: held, response } = item
                && held == id
            {
                break 'waiting response;
            }
        }
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(matches!(answer, Response::Done), "{answer:?}");
    let spans = omc_trace::read(&crate::insights::trace_file(RATED).expect("trace"));
    let rated = spans
        .iter()
        .find(|span| span.text("crab.outcome") == Some("rated_bad"))
        .expect("a rated_bad outcome");
    assert_eq!(rated.text("crab.turn.id"), Some("t-7"));
    assert_eq!(rated.text("crab.feedback.note"), Some("broke the tests"));
    forget(RATED);
    let _ = std::fs::remove_dir_all(repository.parent().expect("parent"));
}

/// Gives the session numbered `number` what a session keeps on disk besides its description: a log, a saved conversation named `title` and a file attached to a prompt; returns the folder of the session.
fn kept_on_disk(number: u64, session: &Session, title: &str) -> PathBuf {
    sessions::save_meta(number, &session.meta);
    sessions::append(number, 1, &pm_harness::Event::Failed("boom".to_owned()));
    let folder = sessions::history_folder(number).expect("folder");
    pm_harness::rename_saved(sessions::HISTORY, &folder, title).expect("saved conversation");
    let upload = pm_store::data_directory()
        .expect("data folder")
        .join("uploads")
        .join(number.to_string());
    std::fs::create_dir_all(&upload).expect("upload folder");
    std::fs::write(upload.join("note"), "attached").expect("upload");
    folder
}

/// Deleting a session closes it as discarding does, which ends its shells and removes its worktree, then leaves nothing of it behind: not its folder with the saved conversation, not what was attached to its prompts, and not its place among the sessions held; a session it started still loads, and a session unknown or deleted already is refused.
#[test]
fn deleting_a_session_leaves_nothing_of_it_behind() {
    const DELETED: u64 = 4_000_000_501;
    const STARTED: u64 = 4_000_000_502;
    let (repository, worktree) = repository_with_worktree("delete-session-test");
    let core = Core::new();
    let mut deleted = session_in(&repository, &worktree);
    deleted.busy = true;
    let mut started = session_in(&repository, &repository);
    started.meta.head = None;
    started.meta.branch = None;
    started.meta.started_by = Some(DELETED);
    let folder = kept_on_disk(DELETED, &deleted, "Doomed");
    let started_folder = kept_on_disk(STARTED, &started, "Started by it");
    {
        let mut sessions = core.sessions.lock().expect("sessions");
        sessions.insert(DELETED, deleted);
        sessions.insert(STARTED, started);
    }
    let inside = shell_in(&core, &worktree, None);
    let upload = pm_store::data_directory()
        .expect("data folder")
        .join("uploads")
        .join(DELETED.to_string());
    assert!(folder.join("meta.json").is_file() && upload.is_dir());

    assert!(matches!(delete_session(&core, DELETED), Response::Done));

    assert!(!folder.exists(), "the folder of the session is gone");
    assert!(
        pm_harness::saved_summary(sessions::HISTORY, &folder)
            .expect("listing")
            .is_none(),
        "the saved conversation is gone"
    );
    assert!(!upload.exists(), "what was attached is gone");
    assert!(!worktree.exists(), "the worktree is removed");
    assert!(gone(&core, inside), "the shell in the worktree is ended");
    assert!(core.info(DELETED).is_none(), "the session is not held");
    assert!(
        sessions::load_all()
            .iter()
            .all(|(number, _, _)| *number != DELETED)
    );
    let loaded = sessions::load_all();
    let child = loaded
        .iter()
        .find(|(number, _, _)| *number == STARTED)
        .expect("the session it started still loads");
    assert_eq!(child.1.started_by, Some(DELETED));
    assert_eq!(child.1.title, "Started by it");
    assert!(started_folder.is_dir());
    assert!(core.info(STARTED).is_some());
    assert!(matches!(
        delete_session(&core, DELETED),
        Response::Failed { .. }
    ));

    forget(STARTED);
    let _ = std::fs::remove_dir_all(
        pm_store::data_directory()
            .expect("data folder")
            .join("uploads")
            .join(STARTED.to_string()),
    );
    let _ = std::fs::remove_dir_all(worktree.parent().expect("parent"));
}

/// A session that was closed before is deleted without touching its worktree again, which was taken away when it was closed, even when the project it was made from is gone.
#[test]
fn a_closed_session_is_deleted_without_its_worktree() {
    const CLOSED: u64 = 4_000_000_503;
    let core = Core::new();
    let mut closed = session_in(Path::new("/gone/repository"), Path::new("/gone/worktree"));
    closed.meta.closed = true;
    let folder = kept_on_disk(CLOSED, &closed, "Old");
    core.sessions
        .lock()
        .expect("sessions")
        .insert(CLOSED, closed);

    assert!(matches!(delete_session(&core, CLOSED), Response::Done));
    assert!(!folder.exists());
    assert!(core.info(CLOSED).is_none());
}
