//! One client's connection: the handshake, then requests in and messages out.

use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use pm_protocol::{ClientMessage, REVISION, Response, ServerMessage, VERSION};
use serde::Deserialize;
use tungstenite::protocol::frame::Frame;
use tungstenite::protocol::frame::coding::{Data, OpCode};
use tungstenite::{Message, WebSocket};

use crate::core::{Connection, Core, Outbox};
use crate::handler::handle;

/// How long a client has to say hello after connecting.
const HELLO_WAIT: Duration = Duration::from_secs(5);

/// How long the connection waits for a message before it looks at what is to be sent, while the client is greeting and has not yet been handed over to being woken.
const TICK: Duration = Duration::from_millis(25);

/// How long the connection waits before it tries again to write what the network would not take at once.
const FLUSH_RETRY: Duration = Duration::from_millis(2);

/// The poll token of the client's socket becoming readable.
const SOCKET: mio::Token = mio::Token(0);

/// The poll token of a message being queued for the client.
const QUEUED: mio::Token = mio::Token(1);

/// The most bytes sent in one frame, within the client's default 16 MiB frame limit.
const FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Sends one JSON text message, fragmenting large responses to fit the client's frame limit.
fn send(socket: &mut WebSocket<TcpStream>, message: &ServerMessage) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    if text.len() <= FRAME_BYTES {
        return accepted(socket.send(Message::text(text)));
    }
    let bytes = tungstenite::Bytes::from(text);
    for start in (0..bytes.len()).step_by(FRAME_BYTES) {
        let end = (start + FRAME_BYTES).min(bytes.len());
        let opcode = if start == 0 {
            Data::Text
        } else {
            Data::Continue
        };
        let frame = Frame::message(
            bytes.slice(start..end),
            OpCode::Data(opcode),
            end == bytes.len(),
        );
        if !accepted(socket.send(Message::Frame(frame))) {
            return false;
        }
    }
    true
}

/// Whether sending went well: a network that will not take all of it yet is not a failure, since the rest is kept and written by the next flush.
fn accepted(sent: Result<(), tungstenite::Error>) -> bool {
    match sent {
        Ok(()) => true,
        Err(error) => is_quiet(&error),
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

/// Whether the two texts are the same, taking as long to say so whatever they hold.
pub(crate) fn same(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

/// A request this server cannot read, of which only the id is known.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Unread {
    /// A request, to be answered under its `id`.
    Request {
        /// What the answer is matched to.
        id: u64,
    },
}

/// The answer to the message `text`, which could not be read, when it is a request: a client newer than this server may ask what it does not know, and must not be left waiting.
fn refusal(text: &str) -> Option<ServerMessage> {
    let Unread::Request { id } = serde_json::from_str(text).ok()?;
    Some(ServerMessage::Response {
        id,
        response: Response::Failed {
            message: format!(
                "Pandemonium {} on the server does not know this request; update it",
                env!("CARGO_PKG_VERSION")
            ),
        },
    })
}

/// Which port a client came to, and so what lets it in.
#[derive(Clone, Copy)]
pub(crate) enum Door<'a> {
    /// The port of the windows, which this token lets in.
    Windows(&'a str),
    /// The port of the phones, which the code of a window or the token of a paired phone lets in.
    Phones,
}

/// A client that was let in: the number of the phone it is, or nothing for a window.
type Guest = Option<u64>;

/// Who the client is that says `first` at `door`, with the token it is given when it was just paired.
///
/// # Errors
///
/// Fails with why the client is turned away.
fn admit(
    core: &Core,
    first: ClientMessage,
    door: Door<'_>,
) -> Result<(Guest, Option<String>), String> {
    let (ClientMessage::Hello { version, .. } | ClientMessage::Pair { version, .. }) = &first
    else {
        return Err("the first message was not a hello".to_owned());
    };
    if *version != VERSION {
        return Err(format!(
            "the server speaks protocol {VERSION}, not {version}"
        ));
    }
    match (first, door) {
        (ClientMessage::Hello { token, .. }, Door::Windows(wanted)) => token
            .is_some_and(|given| same(&given, wanted))
            .then_some((None, None))
            .ok_or_else(|| "the token is wrong".to_owned()),
        (ClientMessage::Hello { token, .. }, Door::Phones) => token
            .and_then(|given| core.phones.known(&given))
            .map(|phone| (Some(phone), None))
            .ok_or_else(|| "this phone is not paired any more".to_owned()),
        (ClientMessage::Pair { code, name, .. }, Door::Phones) => {
            let (phone, token) = core.phones.pair(&code, &name)?;
            Ok((Some(phone), Some(token)))
        }
        _ => Err("phones are not paired on this port".to_owned()),
    }
}

/// Reads the first message of the connection and lets the client in when `door` opens for it, giving who it is; nothing when it was turned away.
fn greet(core: &Core, socket: &mut WebSocket<TcpStream>, door: Door<'_>) -> Option<Guest> {
    let started = Instant::now();
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                let first = serde_json::from_str::<ClientMessage>(&text).ok()?;
                let (guest, token) = match admit(core, first, door) {
                    Ok(admitted) => admitted,
                    Err(reason) => {
                        send(socket, &ServerMessage::Denied { reason });
                        return None;
                    }
                };
                if let Some(token) = token
                    && !send(socket, &ServerMessage::Paired { token })
                {
                    return None;
                }
                let ready = ServerMessage::Ready {
                    version: VERSION,
                    revision: REVISION,
                    server: env!("CARGO_PKG_VERSION").to_owned(),
                };
                return send(socket, &ready).then_some(guest);
            }
            Ok(Message::Close(_)) => return None,
            Ok(_) => {}
            Err(error) if is_quiet(&error) => {
                if started.elapsed() > HELLO_WAIT {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
}

/// Makes the socket of `socket` take no waiting, and gives the poll that wakes when the client has sent something, with the handle the poll watches, which must be kept for as long as the poll is.
fn prepare(socket: &WebSocket<TcpStream>) -> Option<(mio::Poll, mio::net::TcpStream)> {
    let stream = socket.get_ref();
    stream.set_nonblocking(true).ok()?;
    let mut watched = mio::net::TcpStream::from_std(stream.try_clone().ok()?);
    let poll = mio::Poll::new().ok()?;
    poll.registry()
        .register(&mut watched, SOCKET, mio::Interest::READABLE)
        .ok()?;
    Some((poll, watched))
}

/// Serves the client on `stream`, which came to `door`, until it goes away. The thread sleeps until the client says something or a message is queued for it.
pub(crate) fn serve(core: &Arc<Core>, stream: TcpStream, door: Door<'_>) {
    let _ = stream.set_read_timeout(Some(HELLO_WAIT));
    let _ = stream.set_nodelay(true);
    let Ok(mut socket) = tungstenite::accept(stream) else {
        return;
    };
    let _ = socket.get_ref().set_read_timeout(Some(TICK));
    let Some(phone) = greet(core, &mut socket, door) else {
        return;
    };
    let (outbox, pending) = mpsc::channel::<ServerMessage>();
    let Some((mut poll, _watched)) = prepare(&socket) else {
        return;
    };
    let connection = Arc::new(Connection::new(Outbox::new(outbox), phone));
    if let Ok(waker) = mio::Waker::new(poll.registry(), QUEUED) {
        connection.outbox.wake_with(Arc::new(waker));
    }
    if let Ok(mut connections) = core.connections.lock() {
        connections.push(connection.clone());
    }
    if let Some(phone) = phone {
        if core.phones.arrived(phone) {
            crate::phones::tell_ways(core, std::slice::from_ref(&connection));
        } else {
            connection.close();
        }
        crate::phones::announce(core);
    }
    let mut events = mio::Events::with_capacity(4);
    'serving: loop {
        if connection.closing.load(Ordering::Acquire) {
            let _ = socket.close(None);
            let _ = socket.flush();
            break;
        }
        while let Ok(message) = pending.try_recv() {
            if !send(&mut socket, &message) {
                break 'serving;
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => match serde_json::from_str::<ClientMessage>(&text) {
                Ok(ClientMessage::Request { id, request }) => {
                    let (core, connection) = (core.clone(), connection.clone());
                    std::thread::spawn(move || {
                        let response = handle(&core, &connection, request);
                        let _ = connection
                            .outbox
                            .send(ServerMessage::Response { id, response });
                    });
                }
                Ok(_) => {}
                Err(_) => {
                    if let Some(refused) = refusal(&text)
                        && !send(&mut socket, &refused)
                    {
                        break;
                    }
                }
            },
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(error) if is_quiet(&error) => {
                let unsent = matches!(socket.flush(), Err(ref error) if is_quiet(error));
                let _ = poll.poll(&mut events, unsent.then_some(FLUSH_RETRY));
            }
            Err(_) => break,
        }
    }
    if let Ok(mut connections) = core.connections.lock() {
        connections.retain(|held| !Arc::ptr_eq(held, &connection));
    }
    if phone.is_some() {
        crate::phones::announce(core);
    }
    crate::handler::release_queues(core, &connection);
    crate::browser_tools::forget(&connection);
    core.documents.forget(&connection);
    core.folders.forget(&connection);
    core.audits.sync(core);
}

/// Regression coverage for messages larger than a client's frame limit.
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Large repository inspections arrive intact without changing the client's default size limits.
    #[test]
    fn sends_large_repository_inspection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let message = ServerMessage::Response {
            id: 1,
            response: pm_protocol::Response::Inspected {
                changes: vec![
                    serde_json::from_value(serde_json::json!({
                        "path": "results.txt",
                        "diff": "é".repeat(9 * 1024 * 1024),
                        "staged": false,
                    }))
                    .unwrap(),
                ],
                commits: None,
                branch: Some("main".into()),
                head: Some("89b6c4a".into()),
                tracking: Default::default(),
                operation: None,
                repositories: Vec::new(),
            },
        };
        let expected = message.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            assert!(send(&mut socket, &message));
            assert!(send(
                &mut socket,
                &ServerMessage::ProjectsChanged { paths: Vec::new() }
            ));
        });
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let (mut socket, _) = tungstenite::client(format!("ws://{address}/"), stream).unwrap();
        let text = socket.read().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&text).unwrap(),
            expected
        );
        let text = socket.read().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&text).unwrap(),
            ServerMessage::ProjectsChanged { paths: Vec::new() }
        );
        server.join().unwrap();
    }

    /// A request the server does not know is answered as failed under its own id, and the connection goes on; what is no request is let be.
    #[test]
    fn refuses_a_request_it_does_not_know() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let core = Core::new();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&core, stream, Door::Windows("token"));
        });
        let stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let (mut socket, _) = tungstenite::client(format!("ws://{address}/"), stream).unwrap();
        for text in [
            r#"{"type":"hello","version":1,"token":"token"}"#,
            r#"{"type":"from_the_future","id":6}"#,
            r#"{"type":"request","id":7,"request":{"request":"from_the_future"}}"#,
            r#"{"type":"request","id":8,"request":{"request":"attach_terminal","terminal":99,"after":0}}"#,
        ] {
            socket.send(Message::text(text)).unwrap();
        }
        let mut hear = || {
            let text = socket.read().unwrap().into_text().unwrap();
            serde_json::from_str::<ServerMessage>(&text).unwrap()
        };
        assert!(matches!(
            hear(),
            ServerMessage::Ready {
                revision: REVISION,
                ..
            }
        ));
        assert!(matches!(
            hear(),
            ServerMessage::Response {
                id: 7,
                response: Response::Failed { .. }
            }
        ));
        assert!(matches!(hear(), ServerMessage::Response { id: 8, .. }));
    }

    /// A request sent after a quiet spell is answered by the real connection without either side waiting for a tick.
    #[test]
    fn answers_a_request_after_a_quiet_spell_quickly() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let core = Core::new();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&core, stream, Door::Windows("token"));
        });
        let client = pm_client::Client::connect(
            pm_protocol::Target {
                address,
                token: "token".to_owned(),
            },
            Arc::new(|| {}),
        );
        let mut times = Vec::new();
        for round in 0..41 {
            std::thread::sleep(Duration::from_millis(37));
            let started = Instant::now();
            let id = client.request(pm_protocol::Request::Choices);
            'waiting: loop {
                for item in client.incoming() {
                    if matches!(item, pm_client::Incoming::Response { id: held, .. } if held == id)
                    {
                        break 'waiting;
                    }
                }
                std::thread::sleep(Duration::from_micros(50));
            }
            if round > 0 {
                times.push(started.elapsed().as_secs_f64() * 1000.0);
            }
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "request to answer through the server: p50={:.2} p95={:.2} max={:.2} ms",
            times[20], times[37], times[39]
        );
        assert!(times[20] < 5.0, "the median was {:.2} ms", times[20]);
    }

    /// A server asked for its diagnostics over a real connection answers with the facts about its build, under its own name.
    #[test]
    fn answers_with_its_diagnostics() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let core = Core::new();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve(&core, stream, Door::Windows("token"));
        });
        let client = pm_client::Client::connect(
            pm_protocol::Target {
                address,
                token: "token".to_owned(),
            },
            Arc::new(|| {}),
        );
        let id = client.request(pm_protocol::Request::Diagnostics);
        let started = Instant::now();
        let files = 'waiting: loop {
            for item in client.incoming() {
                if let pm_client::Incoming::Response {
                    id: held,
                    response: pm_protocol::Response::Diagnostics { files },
                } = item
                    && held == id
                {
                    break 'waiting files;
                }
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(files[0].name, "facts.json");
        assert!(files[0].text.contains("\"pandemonium-server\""));
    }
}
