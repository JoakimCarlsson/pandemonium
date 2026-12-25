//! The phones paired with the server: the port it listens for them on, the codes that pair one, and the token each is let in with.
//!
//! The port windows connect to stays on the loopback address. Phones get a port of their own, open only while the reader allows phones, where nothing but a code shown in a window or the token of a paired phone lets a client in. Phones on other networks come to the same port through an [`Outside`].

use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pm_protocol::{DEFAULT_PORT, Phone, PhoneAccess, PhoneRelay, Response, ServerMessage};
use pm_reach::{Door as Outside, Standing};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::connection::{Door, serve};
use crate::core::{Connection, Core, now};
use crate::handler::failed;
use crate::listener::random_token;

/// The name of the file the paired phones are kept in, under the app's data folder.
const FILE: &str = "phones.json";

/// How long a code can pair a phone after it was made.
const CODE_LIFE: Duration = Duration::from_secs(300);

/// The most letters of the name a phone gives itself that are kept.
const LONGEST_NAME: usize = 60;

/// How long the way in through the relay before stays open after the relay changed: long enough to connect to the new one, and for the phones that came through the one before to hear of it.
const HANDOVER: Duration = Duration::from_secs(15);

/// An address of a network phones may share with this machine, asked of the system's routes and never sent anything: one set aside for documentation, which is reached the way the internet is.
const OUTSIDE: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 1);

/// The address every Tailscale network answers on, which tells whether this machine is on one.
const TAILSCALE: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 100);

/// What is kept on disk of the phones.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Whether the server listens for phones.
    allowed: bool,
    /// The port it listened on last, which paired phones know.
    port: Option<u16>,
    /// The secret phones on other networks know this machine by, once one was made.
    secret: Option<String>,
    /// The relay phones on other networks find this machine at, or nothing to keep phones to the networks it is on.
    relay: Option<Relay>,
    /// The phones, the first paired first.
    phones: Vec<Known>,
}

/// A relay as it is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Relay {
    /// Its address.
    address: String,
    /// The password it asks for, empty when it asks for none.
    password: String,
}

impl Relay {
    /// The relay at `address`, as the reader writes it, asking for `password`.
    ///
    /// # Errors
    ///
    /// Fails when `address` is not one of a relay.
    fn read(address: &str, password: &str) -> Result<Self, String> {
        Ok(Self {
            address: pm_reach::relay(address, "").map_err(|error| error.to_string())?,
            password: password.to_owned(),
        })
    }

    /// The address holding the password, as both ends connect to it.
    ///
    /// # Errors
    ///
    /// Fails when the address is not one of a relay.
    fn full(&self) -> Result<String, String> {
        pm_reach::relay(&self.address, &self.password).map_err(|error| error.to_string())
    }
}

/// A paired phone as it is kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Known {
    /// The number it is forgotten by.
    id: u64,
    /// What it calls itself.
    name: String,
    /// The SHA-256 of its token, as hexadecimal; the token itself is known to the phone alone.
    digest: String,
    /// When it was paired, in milliseconds since the epoch.
    paired: u64,
    /// When it last connected, in milliseconds since the epoch.
    seen: u64,
}

/// The port phones connect to, while it is open.
struct Port {
    /// Its number.
    number: u16,
    /// Set for the thread to stop listening.
    closing: Arc<AtomicBool>,
    /// The thread that listens.
    listening: JoinHandle<()>,
}

/// What the server holds of phones while it runs.
#[derive(Default)]
struct Held {
    /// What is kept on disk, once it was read.
    kept: Option<Kept>,
    /// The port phones connect to, while it is open.
    port: Option<Port>,
    /// The way in for phones on other networks while a relay is set, or why it could not be opened.
    outside: Option<Result<Outside, String>>,
    /// The code that pairs the next phone, and when it was made.
    code: Option<(String, Instant)>,
    /// Why the port could not be opened, when it could not.
    problem: Option<String>,
}

impl Held {
    /// What is kept on disk, read the first time.
    fn kept(&mut self) -> &mut Kept {
        self.kept.get_or_insert_with(|| {
            pm_store::load_text(FILE)
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        })
    }

    /// Writes what is kept to disk.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    fn save(&mut self) -> Result<(), String> {
        let text = serde_json::to_string(self.kept()).map_err(|error| error.to_string())?;
        pm_store::save_private(FILE, &text).map_err(|error| error.to_string())
    }

    /// How the way in for phones on other networks stands with its relay, while a relay is set.
    fn standing(&self) -> Option<Standing> {
        self.outside.as_ref().map(|outside| match outside {
            Ok(door) => door.standing(),
            Err(reason) => Standing::Failed(reason.clone()),
        })
    }

    /// The key and the relay of the way in for phones on other networks, while it is open.
    fn elsewhere(&mut self) -> Option<(String, String)> {
        let key = self.outside.as_ref()?.as_ref().ok()?.key().to_owned();
        let relay = self.kept().relay.as_ref()?.full().ok()?;
        Some((key, relay))
    }
}

/// The phones paired with the server.
#[derive(Default)]
pub(crate) struct Phones {
    /// What is held of them.
    held: Mutex<Held>,
}

/// The SHA-256 of `token`, as hexadecimal.
fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// This machine's address on the network that reaches `there`, when it is on one.
fn address_towards(there: Ipv4Addr) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((there, 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_loopback() && !address.is_unspecified() => Some(address),
        _ => None,
    }
}

/// Whether `address` is of the range Tailscale gives its machines addresses in.
fn is_tailscale(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    first == 100 && (64..128).contains(&second)
}

/// The addresses phones can reach `port` of this machine at, the local network's first.
fn addresses(port: u16) -> Vec<String> {
    let mut found: Vec<Ipv4Addr> = address_towards(OUTSIDE).into_iter().collect();
    if let Some(address) = address_towards(TAILSCALE).filter(|address| is_tailscale(*address))
        && !found.contains(&address)
    {
        found.push(address);
    }
    found
        .into_iter()
        .map(|address| format!("{address}:{port}"))
        .collect()
}

/// `text` with every character but letters, digits and `-._~` written as `%XX`, for a link.
fn escaped(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The link a phone pairs with: `code`, the addresses to try, the key and the relay of the way in from other networks when there is one, and what this machine is called.
fn link(code: &str, addresses: &[String], outside: Option<(&str, &str)>) -> String {
    let places: String = addresses
        .iter()
        .map(|address| format!("&at={address}"))
        .collect();
    let outside = outside
        .map(|(key, relay)| format!("&key={key}&relay={}", escaped(relay)))
        .unwrap_or_default();
    let machine = gethostname::gethostname();
    format!(
        "pandemonium://pair?code={code}{places}{outside}&name={}",
        escaped(&machine.to_string_lossy())
    )
}

/// Opens the way in for phones on other networks, which leads to `port`, when a relay is set. Gives why when it cannot be opened, which leaves phones on this machine's own networks able to connect.
fn open_outside(core: &Arc<Core>, held: &mut Held, port: u16) -> Option<Result<Outside, String>> {
    let relay = held.kept().relay.clone()?;
    let secret = held
        .kept()
        .secret
        .get_or_insert_with(pm_reach::new_secret)
        .clone();
    let core = core.clone();
    Some(relay.full().and_then(|relay| {
        let changed = move || {
            announce(&core);
            tell_every_phone(&core);
        };
        Outside::open(&secret, &relay, port, changed).map_err(|error| error.to_string())
    }))
}

/// Opens the port phones connect to, `wanted` when it is free and any other when it is not, and serves the phones that connect until it is closed.
///
/// # Errors
///
/// Fails when no port can be opened.
fn open(core: &Arc<Core>, wanted: u16) -> std::io::Result<Port> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, wanted))
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))?;
    let number = listener.local_addr()?.port();
    let closing = Arc::new(AtomicBool::new(false));
    let (core, closed) = (core.clone(), closing.clone());
    let listening = std::thread::spawn(move || {
        for stream in listener.incoming() {
            if closed.load(Ordering::Acquire) {
                return;
            }
            if let Ok(stream) = stream {
                let core = core.clone();
                std::thread::spawn(move || serve(&core, stream, Door::Phones));
            }
        }
    });
    Ok(Port {
        number,
        closing,
        listening,
    })
}

/// Closes `port`, returning once nothing listens on it any more.
fn close(port: Port) {
    port.closing.store(true, Ordering::Release);
    if TcpStream::connect((Ipv4Addr::LOCALHOST, port.number)).is_ok() {
        let _ = port.listening.join();
    }
}

impl Phones {
    /// What is held of the phones.
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Pairs the phone calling itself `name` when `code` is the one shown and still good, which spends the code; gives its number and the token it connects with from then on.
    ///
    /// # Errors
    ///
    /// Fails when the code is another, was used or is too old, or the phone cannot be kept.
    pub(crate) fn pair(&self, code: &str, name: &str) -> Result<(u64, String), String> {
        let mut held = self.held();
        let good = held.code.as_ref().is_some_and(|(shown, made)| {
            made.elapsed() < CODE_LIFE && crate::connection::same(shown, code)
        });
        if !good || !held.kept().allowed {
            return Err("this code was used or is too old; show a new one".to_owned());
        }
        let token = random_token().map_err(|error| error.to_string())?;
        let name: String = name
            .chars()
            .filter(|letter| !letter.is_control())
            .take(LONGEST_NAME)
            .collect();
        let kept = held.kept();
        let id = kept.phones.iter().map(|phone| phone.id).max().unwrap_or(0) + 1;
        kept.phones.push(Known {
            id,
            name: match name.trim() {
                "" => "Phone".to_owned(),
                name => name.to_owned(),
            },
            digest: digest(&token),
            paired: now(),
            seen: now(),
        });
        if let Err(reason) = held.save() {
            held.kept().phones.pop();
            return Err(reason);
        }
        held.code = None;
        Ok((id, token))
    }

    /// The number of the phone `token` lets in, when it is one's.
    pub(crate) fn known(&self, token: &str) -> Option<u64> {
        let digest = digest(token);
        self.held()
            .kept()
            .phones
            .iter()
            .find(|phone| crate::connection::same(&phone.digest, &digest))
            .map(|phone| phone.id)
    }

    /// Notes that the phone numbered `id` connected, and says whether it still may.
    pub(crate) fn arrived(&self, id: u64) -> bool {
        let mut held = self.held();
        let kept = held.kept();
        let allowed = kept.allowed;
        let Some(phone) = kept.phones.iter_mut().find(|phone| phone.id == id) else {
            return false;
        };
        phone.seen = now();
        let _ = held.save();
        allowed
    }
}

/// How phones may connect now, and the ones paired.
fn access(core: &Core) -> PhoneAccess {
    let connected: Vec<u64> = core
        .connections
        .lock()
        .map(|held| held.iter().filter_map(|held| held.phone).collect())
        .unwrap_or_default();
    let mut held = core.phones.held();
    let port = held.port.as_ref().map(|port| port.number);
    let problem = held.problem.clone();
    let standing = held.standing();
    let kept = held.kept();
    let relay = kept.relay.as_ref().map(|relay| PhoneRelay {
        address: relay.address.clone(),
        password: relay.password.clone(),
        connected: standing == Some(Standing::Connected),
        problem: match standing {
            Some(Standing::Failed(reason)) => Some(reason),
            _ => None,
        },
    });
    PhoneAccess {
        allowed: kept.allowed,
        addresses: port.map(addresses).unwrap_or_default(),
        phones: kept
            .phones
            .iter()
            .map(|phone| Phone {
                id: phone.id,
                name: phone.name.clone(),
                paired: phone.paired,
                seen: phone.seen,
                connected: connected.contains(&phone.id),
            })
            .collect(),
        problem,
        relay,
    }
}

/// Tells every window how phones may connect now.
pub(crate) fn announce(core: &Core) {
    let access = access(core);
    let windows: Vec<Arc<Connection>> = core
        .connections
        .lock()
        .map(|held| {
            held.iter()
                .filter(|held| held.phone.is_none())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for window in windows {
        let _ = window.outbox.send(ServerMessage::PhonesChanged {
            access: access.clone(),
        });
    }
}

/// Tells those of `connections` that are phones where they reach the server from now on. They keep what they know while this machine is not connected to the relay that is set, so that a relay that does not work never takes the place of one that does.
pub(crate) fn tell_ways(core: &Core, connections: &[Arc<Connection>]) {
    let mut held = core.phones.held();
    let Some(port) = held.port.as_ref().map(|port| port.number) else {
        return;
    };
    if held
        .standing()
        .is_some_and(|standing| standing != Standing::Connected)
    {
        return;
    }
    let (key, relay) = held.elsewhere().unzip();
    drop(held);
    let ways = ServerMessage::PhoneWays {
        addresses: addresses(port),
        key,
        relay,
    };
    for phone in connections.iter().filter(|held| held.phone.is_some()) {
        let _ = phone.outbox.send(ways.clone());
    }
}

/// Tells every connected phone where it reaches the server from now on, as [`tell_ways`] does.
fn tell_every_phone(core: &Core) {
    let connections = core
        .connections
        .lock()
        .map(|held| held.clone())
        .unwrap_or_default();
    tell_ways(core, &connections);
}

/// Closes the connections of the phones `gone` picks by their number.
fn hang_up(core: &Core, gone: impl Fn(u64) -> bool) {
    if let Ok(connections) = core.connections.lock() {
        for connection in connections.iter() {
            if connection.phone.is_some_and(&gone) {
                connection.close();
            }
        }
    }
}

/// Opens the port phones connect to when the reader allowed phones before the server started.
pub(crate) fn start(core: &Arc<Core>) {
    let mut held = core.phones.held();
    if held.kept().allowed {
        listen(core, &mut held);
    }
}

/// Opens the port phones connect to unless it is open, keeping its number or why it could not be opened.
fn listen(core: &Arc<Core>, held: &mut Held) {
    if held.port.is_some() {
        return;
    }
    match open(core, held.kept().port.unwrap_or(DEFAULT_PORT)) {
        Ok(port) => {
            held.kept().port = Some(port.number);
            held.outside = open_outside(core, held, port.number);
            held.port = Some(port);
            held.problem = None;
        }
        Err(error) => held.problem = Some(error.to_string()),
    }
}

/// Lets phones connect, or stops listening for them and hangs up on those connected.
///
/// # Errors
///
/// Fails when the choice cannot be kept.
fn allow(core: &Arc<Core>, allowed: bool) -> Result<(), String> {
    let mut held = core.phones.held();
    held.kept().allowed = allowed;
    let closed = if allowed {
        listen(core, &mut held);
        None
    } else {
        held.code = None;
        held.problem = None;
        held.outside = None;
        held.port.take()
    };
    let saved = held.save();
    drop(held);
    if let Some(port) = closed {
        close(port);
        hang_up(core, |_| true);
    }
    saved
}

/// The answer to a request about phones: how they may connect now, which the other windows are told too, or why it could not be done.
fn answer(core: &Core, done: Result<(), String>) -> Response {
    match done {
        Ok(()) => {
            announce(core);
            Response::Phones {
                access: access(core),
            }
        }
        Err(reason) => failed(reason),
    }
}

/// Answers a `phones`.
pub(crate) fn list(core: &Core) -> Response {
    Response::Phones {
        access: access(core),
    }
}

/// Answers an `allow_phones`.
pub(crate) fn set_allowed(core: &Arc<Core>, allowed: bool) -> Response {
    answer(core, allow(core, allowed))
}

/// Answers a `forget_phone`: the phone numbered `id` is hung up on and its token lets nobody in again.
pub(crate) fn forget(core: &Core, id: u64) -> Response {
    let saved = {
        let mut held = core.phones.held();
        held.kept().phones.retain(|phone| phone.id != id);
        held.save()
    };
    hang_up(core, |phone| phone == id);
    answer(core, saved)
}

/// Has phones on other networks find this machine at the relay at `address`, which asks for `password`, or nowhere when `address` is empty, and tells the connected phones.
///
/// # Errors
///
/// Fails when `address` is not one of a relay or the choice cannot be kept.
fn change_relay(core: &Arc<Core>, address: &str, password: &str) -> Result<(), String> {
    let relay = (!address.is_empty())
        .then(|| Relay::read(address, password))
        .transpose()?;
    let mut held = core.phones.held();
    if held.kept().relay == relay {
        return Ok(());
    }
    held.kept().relay = relay;
    let before = held.outside.take();
    if let Some(port) = held.port.as_ref().map(|port| port.number) {
        held.outside = open_outside(core, &mut held, port);
    }
    let saved = held.save();
    drop(held);
    tell_every_phone(core);
    if let Some(Ok(before)) = before {
        std::thread::spawn(move || {
            std::thread::sleep(HANDOVER);
            drop(before);
        });
    }
    saved
}

/// Answers a `set_phone_relay`.
pub(crate) fn set_relay(core: &Arc<Core>, address: &str, password: &str) -> Response {
    answer(core, change_relay(core, address.trim(), password.trim()))
}

/// Answers a `pair_phone`: phones are let connect, and a new code, which takes the place of the one before, pairs the next one.
pub(crate) fn offer(core: &Arc<Core>) -> Response {
    if let Err(reason) = allow(core, true) {
        return failed(reason);
    }
    let access = access(core);
    if let Some(problem) = &access.problem {
        return failed(format!("could not listen for phones: {problem}"));
    }
    if access.addresses.is_empty() {
        return failed("this machine is on no network a phone could reach it over");
    }
    let code = match random_token() {
        Ok(code) => code,
        Err(error) => return failed(error.to_string()),
    };
    let mut held = core.phones.held();
    let outside = held.elsewhere();
    let outside = outside
        .as_ref()
        .map(|(key, relay)| (key.as_str(), relay.as_str()));
    let link = link(&code, &access.addresses, outside);
    held.code = Some((code, Instant::now()));
    drop(held);
    announce(core);
    Response::PhonePairing {
        link,
        seconds: CODE_LIFE.as_secs(),
        access,
    }
}

/// Tests for pairing phones.
#[cfg(test)]
mod tests {
    use super::*;
    use pm_protocol::{ClientMessage, REVISION, Request, VERSION};
    use tungstenite::stream::MaybeTlsStream;
    use tungstenite::{Message, WebSocket};

    /// A phone's end of a connection.
    type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

    /// Connects to `port` and says `first`, giving the connection and the first answer.
    fn say(port: u16, first: &ClientMessage) -> (Socket, ServerMessage) {
        let (mut socket, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/")).unwrap();
        socket
            .send(Message::text(serde_json::to_string(first).unwrap()))
            .unwrap();
        let answer = hear(&mut socket).unwrap();
        (socket, answer)
    }

    /// The next message on `socket`, or nothing once it was closed.
    fn hear(socket: &mut Socket) -> Option<ServerMessage> {
        loop {
            match socket.read() {
                Ok(Message::Text(text)) => return serde_json::from_str(&text).ok(),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => {}
            }
        }
    }

    /// A code pairs one phone once; the token it gets lets it in, not to manage phones, until the phone is forgotten, which also hangs up on it.
    #[test]
    fn a_phone_pairs_once_and_is_let_in_until_forgotten() {
        let core = Core::new();
        core.phones.held().kept = Some(Kept {
            port: Some(0),
            ..Kept::default()
        });
        allow(&core, true).unwrap();
        let port = core.phones.held().port.as_ref().unwrap().number;
        let code = random_token().unwrap();
        core.phones.held().code = Some((code.clone(), Instant::now()));
        let pair = ClientMessage::Pair {
            version: VERSION,
            revision: REVISION,
            code,
            name: "Fold".to_owned(),
        };
        let (mut paired, answer) = say(port, &pair);
        let ServerMessage::Paired { token } = answer else {
            panic!("the phone was not paired: {answer:?}");
        };
        assert!(matches!(
            hear(&mut paired),
            Some(ServerMessage::Ready { .. })
        ));
        assert!(matches!(say(port, &pair).1, ServerMessage::Denied { .. }));

        let hello = ClientMessage::Hello {
            version: VERSION,
            revision: REVISION,
            token: Some(token),
        };
        let (mut phone, answer) = say(port, &hello);
        assert!(matches!(answer, ServerMessage::Ready { .. }));
        assert!(matches!(
            hear(&mut phone),
            Some(ServerMessage::PhoneWays { relay: None, .. })
        ));
        let asked = ClientMessage::Request {
            id: 1,
            request: Request::PairPhone,
        };
        phone
            .send(Message::text(serde_json::to_string(&asked).unwrap()))
            .unwrap();
        assert!(matches!(
            hear(&mut phone),
            Some(ServerMessage::Response {
                response: Response::Failed { .. },
                ..
            })
        ));

        let phones = access(&core).phones;
        assert_eq!(phones.len(), 1);
        assert_eq!(phones[0].name, "Fold");
        assert!(phones[0].connected);
        forget(&core, phones[0].id);
        assert!(hear(&mut phone).is_none());
        assert!(matches!(say(port, &hello).1, ServerMessage::Denied { .. }));

        assert!(change_relay(&core, "http://relay.example", "").is_err());
        assert!(access(&core).relay.is_none());
        allow(&core, false).unwrap();
        let refused = || TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err();
        assert!((0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            refused()
        }));
    }

    /// A code that is too old pairs nothing.
    #[test]
    fn an_old_code_pairs_nothing() {
        let phones = Phones::default();
        let mut held = phones.held();
        held.kept = Some(Kept {
            allowed: true,
            ..Kept::default()
        });
        held.code = Instant::now()
            .checked_sub(CODE_LIFE)
            .map(|made| ("code".to_owned(), made));
        drop(held);
        assert!(phones.pair("code", "Fold").is_err());
    }

    /// A pairing link carries the code, every address, the way in from other networks and the machine's name, escaped.
    #[test]
    fn a_link_carries_what_a_phone_needs() {
        let addresses = ["192.168.1.5:6868".into(), "100.64.0.2:6868".into()];
        assert!(link("ab12", &addresses, None).starts_with(
            "pandemonium://pair?code=ab12&at=192.168.1.5:6868&at=100.64.0.2:6868&name="
        ));
        let outside = Some(("cd34", "https://relay.example/"));
        assert!(link("ab12", &addresses[..1], outside).starts_with(
            "pandemonium://pair?code=ab12&at=192.168.1.5:6868&key=cd34&relay=https%3A%2F%2Frelay.example%2F&name="
        ));
        assert_eq!(escaped("Jo's desk"), "Jo%27s%20desk");
    }
}
