//! What the helper's smoke tests share: a real [`Engine`] running the helper binary, a loopback server of fixture
//! pages and a place for each test's profile.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use pm_browser::chrome::PageReport;
use pm_browser::{Button, Engine, Key, Modifiers, View};

/// How long a test waits for something the page or the helper does.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// Only one test may use the process-wide environment and the engine's folder at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// The pages the loopback server answers with: each path and the HTML it serves, in which `{port}` stands for the
/// server's own port. A page that starts with a line `#headers` carries more response headers, one per line, up to the
/// first empty line, before its body.
pub type Pages = HashMap<String, String>;

/// A server of fixture pages on the loopback address, stopped when dropped.
pub struct Fixtures {
    /// The port it listens on.
    pub port: u16,
    /// Set to ask the serving thread to end.
    stop: Arc<AtomicBool>,
    /// The paths the server was asked for, in order.
    hits: Arc<Mutex<Vec<String>>>,
}

impl Fixtures {
    /// Serves `pages` by path, and an empty page for any other path, on a port the system picks.
    pub fn serve(pages: Pages) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        listener.set_nonblocking(true).expect("non-blocking");
        let port = listener.local_addr().expect("address").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let hits = Arc::new(Mutex::new(Vec::new()));
        let recording = Arc::clone(&hits);
        std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let pages = pages.clone();
                        let recording = Arc::clone(&recording);
                        std::thread::spawn(move || answer(stream, &pages, port, &recording));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        Self { port, stop, hits }
    }

    /// The paths the server was asked for so far, in order.
    pub fn hits(&self) -> Vec<String> {
        self.hits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The address of `path` on the server, reached as `127.0.0.1`.
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// The address of `path` on the server, reached as `localhost`, which is another site than [`Fixtures::url`].
    pub fn other_site(&self, path: &str) -> String {
        format!("http://localhost:{}{path}", self.port)
    }
}

impl Drop for Fixtures {
    /// Asks the serving thread to end.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Reads one request from `stream`, records its path in `hits`, and writes the page the path names, or an empty one, with `{port}` replaced by `port`.
fn answer(mut stream: TcpStream, pages: &Pages, port: u16, hits: &Mutex<Vec<String>>) {
    let _ = stream.set_nonblocking(false);
    let mut buffer = [0u8; 4096];
    let Ok(read) = stream.read(&mut buffer) else {
        return;
    };
    let request = String::from_utf8_lossy(&buffer[..read]);
    let path = request
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/")
        .to_string();
    hits.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(path.clone());
    let page = pages
        .get(&path)
        .map(|page| page.replace("{port}", &port.to_string()))
        .unwrap_or_default();
    let (headers, body) = match page.strip_prefix("#headers\n") {
        Some(rest) => rest.split_once("\n\n").unwrap_or((rest, "")),
        None => ("", page.as_str()),
    };
    let headers: String = headers.lines().map(|line| format!("{line}\r\n")).collect();
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

/// A running helper with a profile of its own, and the lock that keeps other tests out of the environment while it runs.
pub struct Session {
    /// The helper's connection.
    pub engine: Engine,
    /// Held until the session is dropped.
    _turn: MutexGuard<'static, ()>,
    /// The folder of the session: its downloads and scratch files.
    pub root: PathBuf,
}

impl Session {
    /// Starts the helper binary the test was built with, with its data and runtime folders under a folder named for `name`
    /// in the target's scratch space.
    ///
    /// The environment is process-wide and the engine takes its settings from it, so sessions take turns; setting it is
    /// sound because no other thread reads it while a session holds the turn.
    ///
    /// # Panics
    ///
    /// When the helper does not start.
    pub fn start(name: &str) -> Self {
        Self::start_with(name, "")
    }

    /// Starts the helper as [`Session::start`] does, with the engine switches `switches` added: names with or without `=value`, separated by semicolons.
    ///
    /// # Panics
    ///
    /// When the helper does not start.
    pub fn start_with(name: &str, switches: &str) -> Self {
        let turn = SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("run")).expect("scratch folder");
        unsafe {
            std::env::set_var(
                "PANDEMONIUM_BROWSER_HELPER",
                env!("CARGO_BIN_EXE_pandemonium-browser"),
            );
            std::env::set_var("PANDEMONIUM_UNCONFINED", "1");
            std::env::set_var("XDG_DATA_HOME", root.join("data"));
            std::env::set_var("XDG_DOWNLOAD_DIR", root.join("downloads"));
            std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
            std::env::set_var("PANDEMONIUM_BROWSER_SWITCHES", switches);
            std::env::set_var("PANDEMONIUM_BROWSER_DEVTOOLS", "1");
            std::env::set_var("PANDEMONIUM_BROWSER_KEYCHAIN", "off");
        }
        let engine = Engine::start().expect("the helper starts");
        Self {
            engine,
            root,
            _turn: turn,
        }
    }

    /// The folder the helper keeps its profile in, made when it is not there yet.
    ///
    /// # Panics
    ///
    /// When the folder cannot be made.
    pub fn profile(&self) -> PathBuf {
        let folder = pm_store::data_directory()
            .expect("a data folder")
            .join("browser-profile");
        std::fs::create_dir_all(&folder).expect("the profile folder");
        folder
    }

    /// Opens `url` in a page of 400 by 300 logical pixels at scale 1 and waits for its first picture.
    ///
    /// # Panics
    ///
    /// When the page does not paint in time.
    pub fn open(&self, url: &str) -> Page {
        let view = View::open(&self.engine, url, 400, 300, 1.0).expect("opens");
        let page = Page {
            view,
            reports: Vec::new(),
        };
        wait("the first picture", || page.view.painted());
        page
    }
}

/// One page of a session, with the reports of the pane the test has not looked at yet.
pub struct Page {
    /// The page.
    pub view: View,
    /// Reports taken from the page and not yet matched.
    reports: Vec<PageReport>,
}

impl Page {
    /// Waits until a report `matches` arrives and returns it, leaving the reports before it behind.
    ///
    /// # Panics
    ///
    /// When none arrives in time.
    pub fn report(&mut self, what: &str, matches: impl Fn(&PageReport) -> bool) -> PageReport {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.reports.extend(self.view.take_reports());
            if let Some(at) = self.reports.iter().position(&matches) {
                return self.reports.remove(at);
            }
            assert!(Instant::now() < deadline, "no report: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Presses and releases the primary button at `(x, y)`.
    pub fn click(&self, x: i32, y: i32) {
        self.view.pointer_moved(x, y, Modifiers(0), false);
        self.view
            .pointer_button(x, y, Button::Left, true, 1, Modifiers(0));
        self.view
            .pointer_button(x, y, Button::Left, false, 1, Modifiers(0));
    }

    /// Types `text` one key at a time, as a keyboard of the US layout would.
    pub fn type_text(&self, text: &str) {
        for character in text.chars() {
            let code = i32::from(character.to_ascii_uppercase() as u8);
            for pressed in [true, false] {
                self.view.key(&Key {
                    pressed,
                    code,
                    text: pressed.then(|| character.to_string()),
                    modifiers: Modifiers(0),
                });
            }
        }
    }

    /// Waits until the page is titled `title`.
    ///
    /// # Panics
    ///
    /// When it is not in time.
    pub fn wait_title(&self, title: &str) {
        wait(&format!("the title {title}"), || self.view.title() == title);
    }
}

/// Waits until `ready` is true.
///
/// # Panics
///
/// When it is not in time.
pub fn wait(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
