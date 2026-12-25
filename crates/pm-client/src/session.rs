//! One connection to a server that is dialled again when it drops.

use std::collections::{HashMap, HashSet};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pm_protocol::{ClientMessage, REVISION, Request, Response, ServerMessage, Target, VERSION};
use tungstenite::{Message, WebSocket};

/// How long a dial may take.
const DIAL: Duration = Duration::from_secs(5);

/// How long the connection waits for a message while it has no more than that to look at, when the dial has not yet handed it over to being woken by orders.
const TICK: Duration = Duration::from_millis(25);

/// How long the connection waits before it tries again to write what the network would not take at once.
const FLUSH_RETRY: Duration = Duration::from_millis(2);

/// The poll token of the connection's socket becoming readable.
const SOCKET: mio::Token = mio::Token(0);

/// The poll token of an order being queued.
const ORDERED: mio::Token = mio::Token(1);

/// What wakes the connection thread when an order is queued, once it has made one for the connection it holds.
type Bell = Arc<Mutex<Option<Arc<mio::Waker>>>>;

/// How long to wait before dialling again.
const RETRY: Duration = Duration::from_secs(1);

/// What the connection reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    /// The connection is up and the server let it in.
    Connected,
    /// The connection is down, for this reason, and will be dialled again.
    Disconnected(String),
    /// The answer to the request with this id.
    Response {
        /// The request.
        id: u64,
        /// The answer.
        response: Response,
    },
    /// Another client started a session.
    SessionAdded(pm_protocol::SessionInfo),
    /// Another client closed the session with this number.
    SessionClosed(u64),
    /// Another client deleted the session with this number for good.
    SessionDeleted(u64),
    /// How continuing a chat in a project, which this client asked for, went.
    ChatContinued {
        /// The chat that was continued.
        chat: u64,
        /// The session that continues it, when one was started.
        started: Option<pm_protocol::SessionInfo>,
        /// Why no session was started.
        failure: Option<String>,
    },
    /// Another client changed the projects; these are the projects now.
    ProjectsChanged(Vec<String>),
    /// Another client changed what the browser remembers of sites; this is what is remembered now.
    BrowserSitesChanged(pm_protocol::BrowserSites),
    /// Whether phones may connect to the server, or the ones paired with it, changed; this is how things are now.
    PhonesChanged(pm_protocol::PhoneAccess),
    /// Something a shell printed, which has not been reported before.
    TerminalOutput {
        /// The shell.
        terminal: u64,
        /// The bytes.
        data: Vec<u8>,
    },
    /// The shell with this number ended.
    TerminalExited(u64),
    /// A program started in the shell with this number serves the web page at this address, on the server's machine.
    TerminalServing {
        /// The shell.
        terminal: u64,
        /// The address of the page.
        url: String,
    },
    /// How far the download of an update has got.
    UpdateProgress {
        /// How many bytes have arrived.
        received: u64,
        /// How many there are in all; zero when not known.
        total: u64,
    },
    /// What a language server finds wrong with a file this client opened.
    Diagnostics {
        /// The folder the file was opened in.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text they are about, when the server says.
        version: Option<i32>,
        /// What is wrong.
        diagnostics: Vec<pm_protocol::Diagnostic>,
    },
    /// A program debugged on the server moved on.
    Debug {
        /// The debugging session.
        debug: u64,
        /// What it looks like now.
        view: pm_protocol::DebugView,
        /// What happened since the last message.
        events: Vec<pm_protocol::DebugEvent>,
    },
    /// The languages changed; these are all of them now.
    ExtensionsChanged(Vec<pm_protocol::ExtensionInfo>),
    /// An agent asked for a browser tool, to be run here and answered.
    BrowserCall {
        /// The call.
        call: u64,
        /// The session whose agent made it, by the server's number; zero when the server does not say.
        session: u64,
        /// The tool.
        tool: String,
        /// What the agent gave it, as JSON text.
        arguments: String,
    },
    /// The files of a folder this client watches changed; this is the folder, as the client named it.
    FolderChanged(String),
    /// A sign-in this client asked for waits for the reader to enter a code on a web page.
    SignInCode {
        /// The agent being signed in, by its id.
        agent: String,
        /// The page to enter the code on.
        url: String,
        /// The code to enter.
        code: String,
    },
    /// The dependencies of a folder this client watches were audited.
    DependencyAudit {
        /// The folder, as the client named it.
        directory: String,
        /// What the audit found.
        audit: pm_protocol::DependencyAudit,
    },
    /// Something an agent did, numbered within its session.
    Event {
        /// The session.
        session: u64,
        /// The number.
        seq: u64,
        /// What happened.
        event: pm_harness::Event,
    },
}

/// What the owner asks of the connection thread.
enum Order {
    /// Sends the request under this id.
    Send(u64, Box<Request>),
    /// Watches the session, which has events numbered up to the second number already.
    Watch(u64, u64),
    /// Watches the shell, whose output up to the second number, in bytes, the caller already has.
    WatchTerminal(u64, u64),
}

/// What the connection thread remembers across reconnections.
#[derive(Default)]
struct Memory {
    /// The number of the last event heard of each session.
    seen: HashMap<u64, u64>,
    /// The sessions being watched.
    watched: HashSet<u64>,
    /// How many bytes of output have been heard of each shell.
    heard: HashMap<u64, u64>,
    /// The shells being watched.
    shells: HashSet<u64>,
    /// The requests sent that have no answer yet.
    waiting: Vec<(u64, Request)>,
}

/// What the connection thread calls after it reports something, so the owner of the [`Client`] looks at once instead of when it next happens to.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Where the connection thread reports to: the client's queue, and the [`Wake`] that tells its owner something is there.
struct Reporter {
    /// The queue [`Client::incoming`] reads.
    sender: Sender<Incoming>,
    /// Called after each report.
    wake: Wake,
}

impl Reporter {
    /// Queues `item` for the owner and wakes it, and says whether the owner still listens.
    fn send(&self, item: Incoming) -> bool {
        let sent = self.sender.send(item).is_ok();
        (self.wake)();
        sent
    }
}

/// A connection to a server.
pub struct Client {
    /// Orders for the connection thread.
    orders: Sender<Order>,
    /// What the connection thread reports.
    incoming: Receiver<Incoming>,
    /// The id the next request gets.
    next: AtomicU64,
    /// Wakes the connection thread when an order is queued, so that it is sent at once.
    bell: Bell,
}

impl Client {
    /// Connects to `target` on a thread of its own, and keeps the connection up, calling `wake` whenever the thread has something for [`Client::incoming`].
    pub fn connect(target: Target, wake: Wake) -> Self {
        let (orders, ordered) = mpsc::channel();
        let (sender, incoming) = mpsc::channel();
        let reporter = Reporter { sender, wake };
        let bell = Bell::default();
        let ringer = bell.clone();
        std::thread::spawn(move || keep(&target, &ordered, &reporter, &ringer));
        Self {
            orders,
            incoming,
            next: AtomicU64::new(1),
            bell,
        }
    }

    /// Wakes the connection thread, if it holds a connection, so that it looks at its orders now.
    fn ring(&self) {
        if let Ok(held) = self.bell.lock()
            && let Some(waker) = held.as_ref()
        {
            let _ = waker.wake();
        }
    }

    /// Sends `request` and returns the id its answer will carry.
    pub fn request(&self, request: Request) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.orders.send(Order::Send(id, Box::new(request)));
        self.ring();
        id
    }

    /// Watches `session`, whose events up to `after` the caller already has, across reconnections.
    pub fn watch(&self, session: u64, after: u64) {
        let _ = self.orders.send(Order::Watch(session, after));
        self.ring();
    }

    /// Watches the shell `terminal`, whose output up to the byte `after` the caller already has, across reconnections.
    pub fn watch_terminal(&self, terminal: u64, after: u64) {
        let _ = self.orders.send(Order::WatchTerminal(terminal, after));
        self.ring();
    }

    /// What the connection has reported since the last look.
    pub fn incoming(&self) -> Vec<Incoming> {
        let mut found = Vec::new();
        while let Ok(item) = self.incoming.try_recv() {
            found.push(item);
        }
        found
    }
}

/// Sends `message` to the server as one frame of text.
///
/// A network that will not take all of it yet is not a failure: the rest is kept and written by the next flush.
fn send(socket: &mut WebSocket<TcpStream>, message: &ClientMessage) -> Result<(), String> {
    let text = serde_json::to_string(message).map_err(|error| error.to_string())?;
    match socket.send(Message::text(text)) {
        Err(error) if !is_quiet(&error) => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Whether `error` only says that nothing arrived in time.
fn is_quiet(error: &tungstenite::Error) -> bool {
    matches!(
        error,
        tungstenite::Error::Io(io)
            if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut)
    )
}

/// Dials the server and says hello, returning the connection once the server has let it in, with the revision of the protocol the server is at.
fn dial(target: &Target) -> Result<(WebSocket<TcpStream>, u32), String> {
    let address = target
        .address
        .to_socket_addrs()
        .map_err(|error| error.to_string())?
        .next()
        .ok_or("the address names no machine")?;
    let stream = TcpStream::connect_timeout(&address, DIAL).map_err(|error| error.to_string())?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(DIAL));
    let url = format!("ws://{}/", target.address);
    let (mut socket, _) = tungstenite::client(url, stream).map_err(|error| error.to_string())?;
    send(
        &mut socket,
        &ClientMessage::Hello {
            version: VERSION,
            revision: REVISION,
            token: Some(target.token.clone()),
        },
    )?;
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                return match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(ServerMessage::Ready { revision, .. }) => {
                        let _ = socket.get_mut().set_read_timeout(Some(TICK));
                        Ok((socket, revision))
                    }
                    Ok(ServerMessage::Denied { reason }) => Err(reason),
                    _ => Err("the server did not say it was ready".to_owned()),
                };
            }
            Ok(_) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
}

/// Keeps a connection to `target`, passing orders to the server and what it says to `reporter`, until the client is dropped; `bell` is where the woken thread's waker is left for each connection.
fn keep(target: &Target, ordered: &Receiver<Order>, reporter: &Reporter, bell: &Bell) {
    let mut memory = Memory::default();
    loop {
        match dial(target) {
            Ok((mut socket, revision)) => {
                let _ = reporter.send(Incoming::Connected);
                let gone = converse(&mut socket, revision, ordered, reporter, &mut memory, bell);
                if let Ok(mut held) = bell.lock() {
                    *held = None;
                }
                match gone {
                    Some(reason) => {
                        for (id, _) in memory.waiting.drain(..) {
                            let _ = reporter.send(Incoming::Response {
                                id,
                                response: Response::Failed {
                                    message: "the connection was lost".to_owned(),
                                },
                            });
                        }
                        let _ = reporter.send(Incoming::Disconnected(reason));
                    }
                    None => return,
                }
            }
            Err(reason) => {
                let _ = reporter.send(Incoming::Disconnected(reason));
            }
        }
        loop {
            match ordered.recv_timeout(RETRY) {
                Ok(Order::Watch(session, after)) => {
                    memory.watched.insert(session);
                    memory.seen.entry(session).or_insert(after);
                }
                Ok(Order::WatchTerminal(terminal, after)) => {
                    memory.shells.insert(terminal);
                    memory.heard.entry(terminal).or_insert(after);
                }
                Ok(Order::Send(id, _)) => {
                    let _ = reporter.send(Incoming::Response {
                        id,
                        response: Response::Failed {
                            message: "the server cannot be reached".to_owned(),
                        },
                    });
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Sends the request that subscribes to the shell `terminal` from the byte `after`.
fn attach_terminal(
    socket: &mut WebSocket<TcpStream>,
    terminal: u64,
    after: u64,
) -> Result<(), String> {
    send(
        socket,
        &ClientMessage::Request {
            id: 0,
            request: Request::AttachTerminal { terminal, after },
        },
    )
}

/// What of the output `data` that starts at the byte `offset` is new to a client that has heard `heard` bytes, and where it ends.
fn fresh_output(heard: u64, offset: u64, data: Vec<u8>) -> Option<(Vec<u8>, u64)> {
    let end = offset + data.len() as u64;
    if end <= heard {
        return None;
    }
    let skipped = heard.saturating_sub(offset) as usize;
    Some((data[skipped..].to_vec(), end))
}

/// Makes the socket of `socket` take no waiting, and gives the poll that wakes when it has something to read or when the waker left in `bell` is rung, with the handle the poll watches, which must be kept for as long as the poll is.
fn prepare(
    socket: &WebSocket<TcpStream>,
    bell: &Bell,
) -> Result<(mio::Poll, mio::net::TcpStream), String> {
    let stream = socket.get_ref();
    stream
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let watched = stream.try_clone().map_err(|error| error.to_string())?;
    let mut watched = mio::net::TcpStream::from_std(watched);
    let poll = mio::Poll::new().map_err(|error| error.to_string())?;
    poll.registry()
        .register(&mut watched, SOCKET, mio::Interest::READABLE)
        .map_err(|error| error.to_string())?;
    let waker = mio::Waker::new(poll.registry(), ORDERED).map_err(|error| error.to_string())?;
    if let Ok(mut held) = bell.lock() {
        *held = Some(Arc::new(waker));
    }
    Ok((poll, watched))
}

/// Carries orders to the server, which is at `revision` of the protocol, and what it says back, until the connection fails, giving the reason, or the client is dropped, giving nothing. The thread sleeps until the server says something or an order is queued and rings `bell`.
fn converse(
    socket: &mut WebSocket<TcpStream>,
    revision: u32,
    ordered: &Receiver<Order>,
    reporter: &Reporter,
    memory: &mut Memory,
    bell: &Bell,
) -> Option<String> {
    let (mut poll, _watched) = match prepare(socket, bell) {
        Ok(held) => held,
        Err(reason) => return Some(reason),
    };
    let mut events = mio::Events::with_capacity(4);
    for terminal in memory.shells.iter() {
        let after = memory.heard.get(terminal).copied().unwrap_or(0);
        if let Err(reason) = attach_terminal(socket, *terminal, after) {
            return Some(reason);
        }
    }
    for session in memory.watched.iter() {
        let after = memory.seen.get(session).copied().unwrap_or(0);
        let message = ClientMessage::Request {
            id: 0,
            request: Request::Attach {
                session: *session,
                after,
                recent: None,
            },
        };
        if let Err(reason) = send(socket, &message) {
            return Some(reason);
        }
    }
    loop {
        loop {
            match ordered.try_recv() {
                Ok(Order::Send(id, request)) => {
                    let request = *request;
                    if request.revision() > revision {
                        let _ = reporter.send(Incoming::Response {
                            id,
                            response: Response::Failed {
                                message: "Pandemonium on the server is too old for this; update it"
                                    .to_owned(),
                            },
                        });
                        continue;
                    }
                    memory.waiting.push((id, request.clone()));
                    if let Err(reason) = send(socket, &ClientMessage::Request { id, request }) {
                        return Some(reason);
                    }
                }
                Ok(Order::WatchTerminal(terminal, after)) => {
                    let fresh = memory.shells.insert(terminal);
                    let from = *memory.heard.entry(terminal).or_insert(after);
                    if fresh && let Err(reason) = attach_terminal(socket, terminal, from) {
                        return Some(reason);
                    }
                }
                Ok(Order::Watch(session, after)) => {
                    let fresh = memory.watched.insert(session);
                    let from = *memory.seen.entry(session).or_insert(after);
                    if fresh {
                        let message = ClientMessage::Request {
                            id: 0,
                            request: Request::Attach {
                                session,
                                after: from,
                                recent: None,
                            },
                        };
                        if let Err(reason) = send(socket, &message) {
                            return Some(reason);
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return None,
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                let Ok(message) = serde_json::from_str::<ServerMessage>(&text) else {
                    continue;
                };
                match message {
                    ServerMessage::Response { id, response } => {
                        memory.waiting.retain(|(held, _)| *held != id);
                        if id != 0 {
                            let _ = reporter.send(Incoming::Response { id, response });
                        }
                    }
                    ServerMessage::Event {
                        session,
                        seq,
                        event,
                    } => {
                        memory.watched.insert(session);
                        let last = memory.seen.entry(session).or_insert(0);
                        if seq > *last {
                            *last = seq;
                            let _ = reporter.send(Incoming::Event {
                                session,
                                seq,
                                event,
                            });
                        }
                    }
                    ServerMessage::TerminalOutput {
                        terminal,
                        offset,
                        data,
                    } => {
                        memory.shells.insert(terminal);
                        let heard = memory.heard.entry(terminal).or_insert(0);
                        if let Some((data, end)) = fresh_output(*heard, offset, data) {
                            *heard = end;
                            let _ = reporter.send(Incoming::TerminalOutput { terminal, data });
                        }
                    }
                    ServerMessage::TerminalExited { terminal } => {
                        memory.shells.remove(&terminal);
                        memory.heard.remove(&terminal);
                        let _ = reporter.send(Incoming::TerminalExited(terminal));
                    }
                    ServerMessage::TerminalServing { terminal, url } => {
                        let _ = reporter.send(Incoming::TerminalServing { terminal, url });
                    }
                    ServerMessage::UpdateProgress { received, total } => {
                        let _ = reporter.send(Incoming::UpdateProgress { received, total });
                    }
                    ServerMessage::SessionAdded { info } => {
                        let _ = reporter.send(Incoming::SessionAdded(info));
                    }
                    ServerMessage::SessionClosed { session } => {
                        let _ = reporter.send(Incoming::SessionClosed(session));
                    }
                    ServerMessage::SessionDeleted { session } => {
                        let _ = reporter.send(Incoming::SessionDeleted(session));
                    }
                    ServerMessage::ChatContinued {
                        chat,
                        started,
                        failure,
                    } => {
                        let _ = reporter.send(Incoming::ChatContinued {
                            chat,
                            started,
                            failure,
                        });
                    }
                    ServerMessage::ProjectsChanged { paths } => {
                        let _ = reporter.send(Incoming::ProjectsChanged(paths));
                    }
                    ServerMessage::PhonesChanged { access } => {
                        let _ = reporter.send(Incoming::PhonesChanged(access));
                    }
                    ServerMessage::BrowserSitesChanged { sites } => {
                        let _ = reporter.send(Incoming::BrowserSitesChanged(sites));
                    }
                    ServerMessage::Diagnostics {
                        directory,
                        path,
                        version,
                        diagnostics,
                    } => {
                        let _ = reporter.send(Incoming::Diagnostics {
                            directory,
                            path,
                            version,
                            diagnostics,
                        });
                    }
                    ServerMessage::Debug {
                        debug,
                        view,
                        events,
                    } => {
                        let _ = reporter.send(Incoming::Debug {
                            debug,
                            view,
                            events,
                        });
                    }
                    ServerMessage::ExtensionsChanged { extensions } => {
                        let _ = reporter.send(Incoming::ExtensionsChanged(extensions));
                    }
                    ServerMessage::BrowserCall {
                        call,
                        session,
                        tool,
                        arguments,
                    } => {
                        let _ = reporter.send(Incoming::BrowserCall {
                            call,
                            session,
                            tool,
                            arguments,
                        });
                    }
                    ServerMessage::FolderChanged { directory } => {
                        let _ = reporter.send(Incoming::FolderChanged(directory));
                    }
                    ServerMessage::SignInCode { agent, url, code } => {
                        let _ = reporter.send(Incoming::SignInCode { agent, url, code });
                    }
                    ServerMessage::DependencyAudit { directory, audit } => {
                        let _ = reporter.send(Incoming::DependencyAudit { directory, audit });
                    }
                    ServerMessage::Ready { .. }
                    | ServerMessage::Paired { .. }
                    | ServerMessage::Denied { .. }
                    | ServerMessage::PhoneWays { .. }
                    | ServerMessage::SessionStands { .. } => {}
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => return Some("the server closed the connection".to_owned()),
            Ok(_) => {}
            Err(error) if is_quiet(&error) => {
                let unsent = matches!(socket.flush(), Err(ref error) if is_quiet(error));
                let _ = poll.poll(&mut events, unsent.then_some(FLUSH_RETRY));
            }
            Err(error) => return Some(error.to_string()),
        }
    }
}
