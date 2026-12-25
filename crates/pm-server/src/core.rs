//! What the server holds: the sessions and the connections watching them.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use pm_harness::{Agent, Chat, Event};
use pm_protocol::{ServerMessage, SessionInfo, SessionStanding};

use crate::debugs::Debugging;
use crate::documents::Documents;
use crate::folders::Folders;
use crate::languages::Installs;
use crate::queue::Waiting;
use crate::sessions::{self, Meta};
use crate::terminals::Terminal;

/// Rung by the threads of the agents when they have something to tell, so the pump runs at once instead of on a timer.
pub(crate) struct Bell {
    /// Whether it was rung since the pump last waited.
    rung: Mutex<bool>,
    /// Wakes the pump.
    sounded: Condvar,
}

impl Bell {
    /// A bell that has not been rung.
    const fn new() -> Self {
        Self {
            rung: Mutex::new(false),
            sounded: Condvar::new(),
        }
    }

    /// Rings the bell; a ring while the pump is busy is kept for its next wait.
    pub(crate) fn ring(&self) {
        if let Ok(mut rung) = self.rung.lock() {
            *rung = true;
            self.sounded.notify_one();
        }
    }

    /// Waits until the bell is rung or `patience` has passed, and silences it.
    pub(crate) fn wait(&self, patience: Duration) {
        if let Ok(rung) = self.rung.lock()
            && let Ok((mut rung, _)) = self
                .sounded
                .wait_timeout_while(rung, patience, |rung| !*rung)
        {
            *rung = false;
        }
    }
}

/// The bell the agents ring for the pump of the server.
pub(crate) static BELL: Bell = Bell::new();

/// The client a message was meant for is gone.
#[derive(Debug)]
pub(crate) struct Gone;

/// Where messages for one client go: a queue the connection's thread empties, which is woken as each message is queued so that it is sent at once.
pub(crate) struct Outbox {
    /// The queue.
    sender: Sender<ServerMessage>,
    /// What wakes the connection's thread, once it sleeps waiting for something to send.
    waker: Mutex<Option<Arc<mio::Waker>>>,
}

impl Outbox {
    /// An outbox that queues on `sender` and has nothing to wake yet.
    pub(crate) fn new(sender: Sender<ServerMessage>) -> Self {
        Self {
            sender,
            waker: Mutex::new(None),
        }
    }

    /// Has `waker` rung whenever a message is queued from now on.
    pub(crate) fn wake_with(&self, waker: Arc<mio::Waker>) {
        if let Ok(mut held) = self.waker.lock() {
            *held = Some(waker);
        }
    }

    /// Queues `message` for the client and wakes the thread that sends it, failing when the client is gone.
    pub(crate) fn send(&self, message: ServerMessage) -> Result<(), Gone> {
        self.sender.send(message).map_err(|_| Gone)?;
        self.wake();
        Ok(())
    }

    /// Wakes the thread that sends to the client.
    fn wake(&self) {
        if let Ok(held) = self.waker.lock()
            && let Some(waker) = held.as_ref()
        {
            let _ = waker.wake();
        }
    }
}

/// One client connected to the server.
pub(crate) struct Connection {
    /// Where messages for the client go.
    pub(crate) outbox: Outbox,
    /// The sessions the client watches.
    pub(crate) attached: Mutex<HashSet<u64>>,
    /// The number of the paired phone the client is, or nothing for a window.
    pub(crate) phone: Option<u64>,
    /// Whether the server is to hang up on the client.
    pub(crate) closing: AtomicBool,
}

impl Connection {
    /// A client reached through `outbox`, watching nothing yet: the paired phone numbered `phone`, or a window.
    pub(crate) fn new(outbox: Outbox, phone: Option<u64>) -> Self {
        Self {
            outbox,
            attached: Mutex::new(HashSet::new()),
            phone,
            closing: AtomicBool::new(false),
        }
    }

    /// Has the thread of the connection hang up.
    pub(crate) fn close(&self) {
        self.closing.store(true, Ordering::Release);
        self.outbox.wake();
    }
}

/// One session: an agent working in a folder, and everything it has done.
pub(crate) struct Session {
    /// The agent that runs it.
    pub(crate) agent: Agent,
    /// The folder it works in.
    pub(crate) directory: PathBuf,
    /// The running agent, or nothing when it stopped and has yet to be started again.
    pub(crate) chat: Option<Chat>,
    /// What the agent has done, numbered from one.
    pub(crate) log: Vec<(u64, Event)>,
    /// What the session is, apart from what its agent did.
    pub(crate) meta: Meta,
    /// Whether its agent is on a turn.
    pub(crate) busy: bool,
    /// The prompts waiting for the turn to end, the next one first.
    pub(crate) queue: VecDeque<Waiting>,
    /// The id the next waiting prompt gets.
    pub(crate) next_queued: u64,
    /// The client holding the queue while it edits a waiting prompt, by the address of its connection, so that nothing waiting is handed to the agent.
    pub(crate) held_by: Option<usize>,
    /// The id of the login the running agent was started as, or nothing for the agent's own.
    pub(crate) running_as: Option<String>,
    /// The id of the turn the next start goes back to before in the saved history, after a rewind or a branch; all of it when there is none.
    pub(crate) resume_before: Option<String>,
    /// Where this chat is being continued as a session in a project, from when its agent is asked for the summary until the session is started or given up.
    pub(crate) handoff: Option<crate::handoff::Handoff>,
    /// The requests waiting for the agent's answer about the files of a turn, the one asked first first; the agent answers them in the order they were asked.
    pub(crate) file_waiters: VecDeque<Sender<pm_harness::FileNews>>,
    /// How the clients were last told the session stands.
    pub(crate) told_standing: SessionStanding,
}

impl Session {
    /// A session of `agent` working in `directory`, described by `meta`, that has done what `log` holds and has no agent running.
    pub(crate) fn new(
        agent: Agent,
        directory: PathBuf,
        log: Vec<(u64, Event)>,
        meta: Meta,
    ) -> Self {
        Self {
            agent,
            directory,
            chat: None,
            log,
            meta,
            busy: false,
            queue: VecDeque::new(),
            next_queued: 1,
            held_by: None,
            running_as: None,
            resume_before: None,
            handoff: None,
            file_waiters: VecDeque::new(),
            told_standing: SessionStanding::Idle,
        }
    }

    /// Starts the agent of the session in the session's folder as the session's login, without what the reader turned off, with the server's language servers to format and check what it writes, and gives it the `settings` the reader chose now; the harness gives back the ones it saved with the conversation.
    pub(crate) fn start_agent(&mut self, number: u64, settings: &[(String, String)]) {
        let home = crate::handler::login_folder(&self.meta.agent, self.meta.login.as_deref());
        let mut given = crate::library::given(self.agent, &self.directory, number);
        given.conversation = Some(crate::sessions::HISTORY.to_owned());
        given.history = crate::sessions::history_folder(number);
        given.before = self.resume_before.take();
        given.defaults = crate::machine::settings().agents.conversation_defaults();
        given.languages = crate::documents::shared_hub().map(pm_harness::LanguageServers);
        let chat = Chat::start(
            self.agent,
            self.directory.clone(),
            home,
            given,
            Arc::new(|| BELL.ring()),
        );
        self.running_as = self.meta.login.clone();
        for (setting, value) in settings {
            chat.set(setting, value);
        }
        self.chat = Some(chat);
    }

    /// The number the next event noted in the log of this session gets.
    pub(crate) fn next_seq(&self) -> u64 {
        self.log.last().map_or(0, |(seq, _)| *seq) + 1
    }

    /// The id the next turn the reader hands the agent is saved under: one more than the largest id any turn in the log has, or the log has reached, so that it never repeats an id the log was rebuilt with.
    pub(crate) fn next_turn_id(&self) -> u64 {
        let used = self
            .log
            .iter()
            .map(|(seq, event)| match event {
                Event::Prompted { turn, .. } if *turn != 0 => *turn,
                _ => *seq,
            })
            .max()
            .unwrap_or(0);
        used + 1
    }

    /// Whether the log ends on a turn handed to the agent that never ended.
    pub(crate) fn turn_open(&self) -> bool {
        self.log.iter().fold(false, |open, (_, event)| match event {
            Event::Prompted { .. } => true,
            Event::Finished(_) | Event::SignedOut { .. } | Event::Failed(_) => false,
            _ => open,
        })
    }

    /// How the session stands.
    pub(crate) fn standing(&self) -> SessionStanding {
        if !self.busy {
            SessionStanding::Idle
        } else if crate::session_tools::waits_for_reader(&self.log) {
            SessionStanding::Waiting
        } else {
            SessionStanding::Working
        }
    }

    /// Notes, for the session numbered `number`, that the question or form under `ticket` was answered, and returns what it noted.
    pub(crate) fn settle_question(&mut self, number: u64, ticket: u64) -> Told {
        let event = Event::Settled(ticket);
        vec![(number, self.note(number, &event), event)]
    }

    /// Ends the turn the log leaves open, numbered `number`, as stopped for `reason`, and returns what it noted; nothing when no turn is open.
    pub(crate) fn end_open_turn(&mut self, number: u64, reason: &str) -> Told {
        if !self.turn_open() {
            return Told::new();
        }
        self.busy = false;
        let told = [Event::Halted, Event::Finished(Some(reason.to_owned()))]
            .into_iter()
            .map(|event| (number, self.note(number, &event), event))
            .collect();
        self.settle_handoff();
        told
    }

    /// Notes, for the session numbered `number`, the end of every command or task its log says was left running and never said ended, and returns what it noted; for when the harness that ran them is gone, so that no client, now or replaying the log later, shows them running.
    pub(crate) fn end_background(&mut self, number: u64) -> Told {
        let mut open: Vec<pm_harness::Background> = Vec::new();
        for (_, event) in &self.log {
            if let Event::Background(background) = event {
                open.retain(|held| held.id != background.id);
                if background.running {
                    open.push(background.clone());
                }
            }
        }
        open.into_iter()
            .map(|background| {
                let event = Event::Background(pm_harness::Background {
                    running: false,
                    ..background
                });
                (number, self.note(number, &event), event)
            })
            .collect()
    }

    /// Drops the agent of the session numbered `number`, if one runs, and notes the end of every command it left running, as those end with it; returns what it noted.
    pub(crate) fn drop_agent(&mut self, number: u64) -> Told {
        self.chat = None;
        self.end_background(number)
    }

    /// Drops the agent of the session numbered `number`, if one runs, and notes that what it left running and the turn it left open ended, the turn as stopped for `reason`; returns what it noted.
    pub(crate) fn agent_gone(&mut self, number: u64, reason: &str) -> Told {
        let mut told = self.drop_agent(number);
        told.extend(self.end_open_turn(number, reason));
        told
    }

    /// Says again that the session numbered `number` was last worked in at `updated`, on disk as well, for after the server noted something of its own that the reader had no part in.
    pub(crate) fn keep_updated(&mut self, number: u64, updated: u64) {
        if self.meta.updated != updated {
            self.meta.updated = updated;
            sessions::save_meta(number, &self.meta);
        }
    }

    /// Takes `event`, which the agent of the session numbered `number` reported, into the log, does what it calls for and returns what it noted.
    ///
    /// A prompt the agent reports is a turn it started itself, toward its goal, so the session is busy until that turn finishes; it says, as a turn the reader hands over does, whether the harness keeps the files around it.
    ///
    /// When the agent stopped, what it had running stopped with it, so a `Halted` is noted before the `Failed`, as when a turn is ended for it, the end of every command it left running is noted, and the trust request it waited on is dropped. Nothing is noted when `event` only says again what the log said.
    pub(crate) fn take_in(&mut self, number: u64, event: Event) -> Told {
        let mut told = Told::new();
        if self.repeats(&event) {
            return told;
        }
        if let Event::Spent(spent) = &event {
            crate::ledger::heard(number, &self.meta, spent);
        }
        let event = match event {
            Event::Prompted {
                text,
                files,
                turn,
                saved,
                ..
            } => Event::Prompted {
                text,
                files,
                checkpoint: self.keeps_files(),
                turn,
                saved,
            },
            other => other,
        };
        if matches!(event, Event::Failed(_)) {
            told.push((number, self.note(number, &Event::Halted), Event::Halted));
        }
        told.push((number, self.note(number, &event), event.clone()));
        if let Event::SignedOut { reason, .. } = &event {
            self.fail_handoff(reason);
        }
        match event {
            Event::Failed(_) | Event::SignedOut { .. } => {
                self.busy = false;
                self.settle_handoff();
                told.extend(self.drop_agent(number));
                told.extend(self.drop_queue(number));
                told.extend(self.drop_trust(number));
            }
            Event::Finished(_) => {
                self.busy = false;
                self.settle_handoff();
                told.extend(self.advance(number));
            }
            Event::Prompted { .. } => self.busy = true,
            _ => {}
        }
        told
    }

    /// Whether `event` only says again what the last context usage, or the last cost, in the log said.
    pub(crate) fn repeats(&self, event: &Event) -> bool {
        let last = |kind: fn(&Event) -> bool| {
            self.log
                .iter()
                .rev()
                .find(|(_, held)| kind(held))
                .map(|(_, held)| held)
        };
        match event {
            Event::Used(_) => last(|held| matches!(held, Event::Used(_))) == Some(event),
            Event::Spent(_) => last(|held| matches!(held, Event::Spent(_))) == Some(event),
            _ => false,
        }
    }

    /// Adds `event` to the log of this session, numbered `number`, keeps it on disk and returns the number it got.
    pub(crate) fn note(&mut self, number: u64, event: &Event) -> u64 {
        let seq = self.next_seq();
        self.log.push((seq, event.clone()));
        sessions::append(number, seq, event);
        if let Event::Titled(title) = event {
            self.meta.title = title.clone();
            sessions::save_meta(number, &self.meta);
        }
        if matches!(
            event,
            Event::Prompted { .. }
                | Event::Finished(_)
                | Event::SignedOut { .. }
                | Event::Failed(_)
        ) {
            self.meta.updated = now();
            sessions::save_meta(number, &self.meta);
        }
        seq
    }
}

/// Why a turn the server was working on when it stopped ended.
const INTERRUPTED: &str = "the server stopped while the agent was working";

/// Why a turn whose agent is no longer running ended when it was stopped.
pub(crate) const NOT_RUNNING: &str = "the agent was no longer running";

/// Events noted in a session's log and yet to be told to the clients: the session, the number and the event.
pub(crate) type Told = Vec<(u64, u64, Event)>;

/// Everything the server shares between its threads.
pub(crate) struct Core {
    /// The sessions, by number.
    pub(crate) sessions: Mutex<HashMap<u64, Session>>,
    /// The number the next session gets.
    next: AtomicU64,
    /// The clients that are connected.
    pub(crate) connections: Mutex<Vec<Arc<Connection>>>,
    /// The shells, by number.
    pub(crate) terminals: Mutex<HashMap<u64, Arc<Terminal>>>,
    /// The number the next shell gets.
    next_terminal: AtomicU64,
    /// The programs being debugged, by number.
    pub(crate) debugs: Mutex<HashMap<u64, Arc<Debugging>>>,
    /// The number the next debugging session gets.
    next_debug: AtomicU64,
    /// The files clients have open for their language servers.
    pub(crate) documents: Documents,
    /// What the server knows of installing languages.
    pub(crate) installs: Installs,
    /// The folders clients watch.
    pub(crate) folders: Folders,
    /// The auditors of the dependencies of the folders clients watch.
    pub(crate) audits: crate::audits::Audits,
    /// The phones paired with the server.
    pub(crate) phones: crate::phones::Phones,
}

impl Core {
    /// A server with no sessions and no clients.
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            connections: Mutex::new(Vec::new()),
            terminals: Mutex::new(HashMap::new()),
            next_terminal: AtomicU64::new(1),
            debugs: Mutex::new(HashMap::new()),
            next_debug: AtomicU64::new(1),
            documents: Documents::new(),
            installs: Installs::default(),
            folders: Folders::new(),
            audits: crate::audits::Audits::default(),
            phones: crate::phones::Phones::default(),
        })
    }

    /// The number for a new session.
    pub(crate) fn next_session(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    /// Numbers new sessions from `next` on, so that a test never takes the number of a session the reader has.
    #[cfg(test)]
    pub(crate) fn number_from(&self, next: u64) {
        self.next.store(next, Ordering::Relaxed);
    }

    /// The number for a new shell.
    pub(crate) fn next_terminal(&self) -> u64 {
        self.next_terminal.fetch_add(1, Ordering::Relaxed)
    }

    /// The number for a new debugging session.
    pub(crate) fn next_debug(&self) -> u64 {
        self.next_debug.fetch_add(1, Ordering::Relaxed)
    }

    /// Holds again the sessions kept on disk, without their agents, and numbers new ones after them; the commands, turns and trust requests their agents left open are closed, as those agents are gone. Closing them leaves when each session was last worked in as it was, so that a server starting does not make an old session look recent.
    pub(crate) fn load(&self) {
        let mut highest = 0;
        if let Ok(mut sessions) = self.sessions.lock() {
            for (number, meta, log) in sessions::load_all() {
                crate::ledger::backfill(number, &meta, &log);
                let Some(agent) = crate::handler::agent_named(&meta.agent) else {
                    continue;
                };
                highest = highest.max(number);
                let updated = meta.updated;
                let mut session = Session::new(agent, meta.agent_folder(), log, meta);
                session.forget_queue(number);
                session.agent_gone(number, INTERRUPTED);
                session.drop_trust(number);
                session.keep_updated(number, updated);
                sessions.insert(number, session);
            }
        }
        self.next
            .store(highest.max(crate::ledger::highest()) + 1, Ordering::Relaxed);
    }

    /// Sends `message` to every connected client except `except`.
    pub(crate) fn broadcast(&self, message: &ServerMessage, except: Option<&Arc<Connection>>) {
        let connections = self
            .connections
            .lock()
            .map(|held| held.clone())
            .unwrap_or_default();
        for connection in connections {
            if except.is_some_and(|skipped| Arc::ptr_eq(skipped, &connection)) {
                continue;
            }
            let _ = connection.outbox.send(message.clone());
        }
    }

    /// Forgets the session numbered `number`: drops it from the sessions held and from what each connected client is watching, so that nothing is told about it again.
    pub(crate) fn forget_session(&self, number: u64) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(&number);
        }
        let connections = self
            .connections
            .lock()
            .map(|held| held.clone())
            .unwrap_or_default();
        for connection in connections {
            if let Ok(mut attached) = connection.attached.lock() {
                attached.remove(&number);
            }
        }
    }

    /// What the server knows about the session numbered `number`.
    pub(crate) fn info(&self, number: u64) -> Option<SessionInfo> {
        self.infos().into_iter().find(|info| info.session == number)
    }

    /// What the server knows about each session, oldest first.
    pub(crate) fn infos(&self) -> Vec<SessionInfo> {
        let Ok(sessions) = self.sessions.lock() else {
            return Vec::new();
        };
        let mut infos: Vec<SessionInfo> = sessions
            .iter()
            .map(|(number, session)| SessionInfo {
                session: *number,
                agent: session.meta.agent.clone(),
                repository: session.meta.repository.clone(),
                directory: session.meta.directory.clone(),
                branch: session.meta.branch.clone(),
                head: session.meta.head.clone(),
                base: session.meta.base.clone(),
                title: session.meta.title.clone(),
                closed: session.meta.closed,
                updated: session.meta.updated,
                last_seq: session.log.last().map_or(0, |(seq, _)| *seq),
                running: session.chat.is_some(),
                login: session.meta.login.clone(),
                submodule: session.meta.submodule.clone(),
                chat: session.meta.chat,
                tree: tree_of(&session.directory),
                standing: Some(session.standing()),
            })
            .collect();
        infos.sort_by_key(|info| info.session);
        infos
    }

    /// Tells the clients watching each session about the events noted in `told`, and every client about the sessions that stand differently for them.
    pub(crate) fn tell_all(&self, told: Told) {
        let mut moved: Vec<u64> = told
            .iter()
            .filter(|(_, _, event)| moves_standing(event))
            .map(|(session, _, _)| *session)
            .collect();
        moved.sort_unstable();
        moved.dedup();
        for (session, seq, event) in told {
            self.tell(session, seq, &event);
        }
        for session in moved {
            self.tell_standing(session);
        }
    }

    /// Tells every client how the session numbered `number` stands, when that is not what they were last told.
    fn tell_standing(&self, number: u64) {
        let message = {
            let Ok(mut sessions) = self.sessions.lock() else {
                return;
            };
            let Some(session) = sessions.get_mut(&number) else {
                return;
            };
            let standing = session.standing();
            if session.told_standing == standing {
                return;
            }
            session.told_standing = standing;
            ServerMessage::SessionStands {
                session: number,
                standing,
                title: session.meta.title.clone(),
                updated: session.meta.updated,
            }
        };
        self.broadcast(&message, None);
    }

    /// Tells the clients watching `session` about `event`, numbered `seq`.
    fn tell(&self, session: u64, seq: u64, event: &Event) {
        let connections = self
            .connections
            .lock()
            .map(|held| held.clone())
            .unwrap_or_default();
        for connection in connections {
            let watching = connection
                .attached
                .lock()
                .is_ok_and(|attached| attached.contains(&session));
            if watching {
                let _ = connection.outbox.send(ServerMessage::Event {
                    session,
                    seq,
                    event: event.clone(),
                });
            }
        }
    }

    /// Takes what the agents did since the last look into the sessions' logs, hands the agents that ended a turn what waits for them and tells the clients; what an agent answered about the files of a turn goes to the request waiting for it, and a request whose agent is gone stops waiting.
    pub(crate) fn pump(&self) {
        let mut told = Told::new();
        if let Ok(mut sessions) = self.sessions.lock() {
            for (number, session) in sessions.iter_mut() {
                let Some(chat) = &session.chat else {
                    session.file_waiters.clear();
                    continue;
                };
                for news in chat.file_news() {
                    told.extend(session.take_files(*number, news));
                }
                let Some(chat) = &session.chat else {
                    continue;
                };
                for mut event in chat.events() {
                    if let Event::SignedOut { account, .. } = &mut event {
                        *account = crate::handler::login_name(
                            &session.meta.agent,
                            session.meta.login.as_deref(),
                        );
                    }
                    told.extend(session.take_in(*number, event));
                }
            }
        }
        self.tell_all(told);
    }
}

/// Whether `event` can change how its session stands: a turn started or ended, or a question was asked or answered.
fn moves_standing(event: &Event) -> bool {
    matches!(
        event,
        Event::Prompted { .. }
            | Event::Finished(_)
            | Event::Failed(_)
            | Event::SignedOut { .. }
            | Event::Ask(_)
            | Event::Inquire(_)
            | Event::Settled(_)
            | Event::Trust(_)
            | Event::Trusted { .. }
    )
}

/// The time now, in milliseconds since the epoch.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The working tree `directory` is in, as the canonical path clients compare to tell which sessions share a checkout, or nothing when it cannot be resolved.
pub(crate) fn tree_of(directory: &std::path::Path) -> Option<String> {
    pm_git::working_tree(directory).map(|tree| tree.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests;
