//! Shells the server runs in pseudo-terminals, kept going when no client is attached.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pm_protocol::{ServerMessage, TerminalInfo};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::core::{Connection, Core};
use crate::serving::{self, Found};

/// How many bytes of a shell's output are kept to show a client that attaches late.
const KEPT: usize = 256 * 1024;

/// How many bytes are read from a shell at a time.
const CHUNK: usize = 8 * 1024;

/// How many times the port of a page a shell printed is looked at before it is given up on.
const CONFIRMS: u32 = 20;

/// How long to wait between looking at the port of a page.
const CONFIRM_EVERY: Duration = Duration::from_millis(500);

/// The ports that were listening when the reader last pressed Enter in a shell.
#[derive(Clone, Default)]
enum Baseline {
    /// They are being read.
    #[default]
    Pending,
    /// The system could not say.
    Unavailable,
    /// These were listening.
    Ports(BTreeSet<u16>),
}

/// What a shell's programs serve, as far as what it printed and the ports say.
#[derive(Default)]
struct Watch {
    /// Counted up each time the reader presses Enter, so that what is found for an earlier command is dropped.
    epoch: u64,
    /// What listened when this command began.
    baseline: Baseline,
    /// What was printed since the last line ended.
    pending: String,
    /// The address last found for this command.
    last: Option<String>,
    /// The epoch a confirmation is under way for, so that output cannot start more than one at a time.
    confirming: Option<u64>,
}

/// What a shell printed that is still kept, and how much was printed before it.
#[derive(Default)]
struct Output {
    /// How many bytes were printed before the first of `bytes`.
    start: u64,
    /// The latest output.
    bytes: Vec<u8>,
    /// The connections told about new output.
    watchers: Vec<Arc<Connection>>,
}

/// One shell in a pseudo-terminal.
pub(crate) struct Terminal {
    /// The folder it was started in.
    directory: String,
    /// The session it belongs to, whose closing ends it.
    session: Mutex<Option<u64>>,
    /// The folder of the project it is kept with while pinned, which keeps it running when its session closes or its folder is removed.
    pinned: Mutex<Option<String>>,
    /// The size of its window, as columns and rows.
    size: Mutex<(u16, u16)>,
    /// The master side of the pseudo-terminal, which resizes it.
    master: Mutex<Box<dyn MasterPty + Send>>,
    /// Where bytes typed by the reader go.
    writer: Mutex<Box<dyn Write + Send>>,
    /// The shell's process.
    child: Mutex<Box<dyn Child + Send + Sync>>,
    /// What it printed.
    output: Mutex<Output>,
    /// What its programs serve.
    watch: Arc<Mutex<Watch>>,
}

/// The size a pseudo-terminal of `columns` and `rows` is opened at.
fn size_of(columns: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(1),
        cols: columns.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// The shell the settings name, started with their arguments, or the reader's own login shell when they name none.
fn shell_command() -> CommandBuilder {
    let shell = crate::machine::settings().shell;
    let program = shell.program.trim();
    if program.is_empty() {
        return CommandBuilder::new_default_prog();
    }
    let mut command = CommandBuilder::new(program);
    command.args(pm_harness::command_words(&shell.arguments));
    command
}

/// The shell started in a dev container, the best the container has since the reader's own shell is a program of this machine.
fn container_shell(
    enclosed: &pm_transport::Enclosed,
    env: &BTreeMap<String, String>,
) -> CommandBuilder {
    let mut shell = std::process::Command::new("sh");
    shell.args([
        "-c",
        "if command -v bash >/dev/null 2>&1; then exec bash -l; else exec sh -l; fi",
    ]);
    shell.env("TERM", "xterm-256color");
    shell.env("COLORTERM", "truecolor");
    shell.envs(env);
    let wrapped = enclosed.wrap(&shell, true);
    let mut command = CommandBuilder::new(wrapped.get_program());
    command.args(wrapped.get_args());
    command
}

impl Terminal {
    /// Starts the reader's shell in `directory`, or in the dev container `enclosed` when there is one, called `label` to clients, belonging to `session`, `columns` wide and `rows` tall, with `env` added to its environment.
    fn start(
        directory: &Path,
        label: &str,
        session: Option<u64>,
        columns: u16,
        rows: u16,
        env: &BTreeMap<String, String>,
        enclosed: Option<&pm_transport::Enclosed>,
    ) -> Result<Self, String> {
        let pair = native_pty_system()
            .openpty(size_of(columns, rows))
            .map_err(|error| error.to_string())?;
        let command = match enclosed {
            Some(enclosed) => container_shell(enclosed, env),
            None => {
                let mut command = shell_command();
                command.cwd(directory);
                command.env("TERM", "xterm-256color");
                command.env("COLORTERM", "truecolor");
                for (name, value) in env {
                    command.env(name, value);
                }
                command
            }
        };
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| error.to_string())?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            directory: label.to_owned(),
            session: Mutex::new(session),
            pinned: Mutex::new(None),
            size: Mutex::new((columns, rows)),
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            child: Mutex::new(child),
            output: Mutex::new(Output::default()),
            watch: Arc::new(Mutex::new(Watch::default())),
        })
    }

    /// What the server tells a client about this shell, numbered `terminal`.
    fn info(&self, terminal: u64) -> TerminalInfo {
        let (columns, rows) = self.size.lock().map_or((80, 24), |size| *size);
        TerminalInfo {
            terminal,
            directory: self.directory.clone(),
            columns,
            rows,
            pinned: self.pinned.lock().ok().and_then(|pinned| pinned.clone()),
        }
    }

    /// Adds what the shell printed to what is kept and tells the connections watching.
    fn print(&self, terminal: u64, data: &[u8]) {
        let Ok(mut output) = self.output.lock() else {
            return;
        };
        let offset = output.start + output.bytes.len() as u64;
        output.bytes.extend_from_slice(data);
        if output.bytes.len() > KEPT {
            let excess = output.bytes.len() - KEPT;
            output.bytes.drain(..excess);
            output.start += excess as u64;
        }
        output.watchers.retain(|connection| {
            connection
                .outbox
                .send(ServerMessage::TerminalOutput {
                    terminal,
                    offset,
                    data: data.to_vec(),
                })
                .is_ok()
        });
    }

    /// Subscribes `connection` and sends it what was printed after the byte `after`.
    fn attach(&self, terminal: u64, connection: &Arc<Connection>, after: u64) {
        let Ok(mut output) = self.output.lock() else {
            return;
        };
        let from = after.max(output.start);
        let skipped = (from - output.start) as usize;
        if skipped < output.bytes.len() {
            let _ = connection.outbox.send(ServerMessage::TerminalOutput {
                terminal,
                offset: from,
                data: output.bytes[skipped..].to_vec(),
            });
        }
        if !output
            .watchers
            .iter()
            .any(|held| Arc::ptr_eq(held, connection))
        {
            output.watchers.push(connection.clone());
        }
    }

    /// Starts a command's watch: what it serves is what listens after now, so the ports listening now are read.
    fn begin_command(&self) {
        let epoch = match self.watch.lock() {
            Ok(mut watch) => {
                watch.epoch += 1;
                watch.baseline = Baseline::Pending;
                watch.last = None;
                watch.epoch
            }
            Err(_) => return,
        };
        let watch = self.watch.clone();
        std::thread::spawn(move || {
            let baseline =
                serving::listening_ports().map_or(Baseline::Unavailable, Baseline::Ports);
            if let Ok(mut watch) = watch.lock()
                && watch.epoch == epoch
            {
                watch.baseline = baseline;
            }
        });
    }

    /// Looks in what the shell printed for a web page its program serves, and confirms it in the background.
    fn watch_output(self: &Arc<Self>, number: u64, data: &[u8]) {
        let (epoch, found) = {
            let Ok(mut watch) = self.watch.lock() else {
                return;
            };
            let epoch = watch.epoch;
            let found = serving::scan(&mut watch.pending, data).filter(|found| {
                watch.confirming != Some(epoch) && watch.last.as_deref() != Some(found.url.as_str())
            });
            if let Some(found) = &found {
                watch.last = Some(found.url.clone());
                watch.confirming = Some(epoch);
            }
            (epoch, found)
        };
        if let Some(found) = found {
            let terminal = self.clone();
            std::thread::spawn(move || {
                terminal.confirm(number, epoch, &found);
                if let Ok(mut watch) = terminal.watch.lock()
                    && watch.confirming == Some(epoch)
                {
                    watch.confirming = None;
                }
            });
        }
    }

    /// Waits for the port of `found` to listen, which it did not when the command began, and then tells the connections watching; the port itself is never sent a request.
    fn confirm(&self, number: u64, epoch: u64, found: &Found) {
        for attempt in 0..CONFIRMS {
            if attempt > 0 {
                std::thread::sleep(CONFIRM_EVERY);
            }
            let baseline = match self.watch.lock() {
                Ok(watch) if watch.epoch == epoch => watch.baseline.clone(),
                _ => return,
            };
            match baseline {
                Baseline::Pending => {}
                Baseline::Unavailable => return,
                Baseline::Ports(before) => {
                    if before.contains(&found.port) {
                        return;
                    }
                    if serving::listening_ports().is_some_and(|now| now.contains(&found.port)) {
                        if self.watch.lock().is_ok_and(|watch| watch.epoch == epoch) {
                            self.announce(number, &found.url);
                        }
                        return;
                    }
                }
            }
        }
    }

    /// Tells the connections watching that the page at `url` is served.
    fn announce(&self, number: u64, url: &str) {
        let Ok(output) = self.output.lock() else {
            return;
        };
        for connection in &output.watchers {
            let _ = connection.outbox.send(ServerMessage::TerminalServing {
                terminal: number,
                url: url.to_owned(),
            });
        }
    }

    /// Hands the shell what the reader typed.
    fn write(&self, data: &[u8]) {
        if data.iter().any(|byte| matches!(byte, b'\r' | b'\n')) {
            self.begin_command();
        }
        if let Ok(mut writer) = self.writer.lock() {
            let _ = writer.write_all(data);
            let _ = writer.flush();
        }
    }

    /// Resizes the shell's window.
    fn resize(&self, columns: u16, rows: u16) {
        if let Ok(master) = self.master.lock() {
            let _ = master.resize(size_of(columns, rows));
        }
        if let Ok(mut size) = self.size.lock() {
            *size = (columns, rows);
        }
    }

    /// Ends the shell's process.
    fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }

    /// Whether it is pinned, so that closing its session or removing its folder leaves it running.
    fn is_pinned(&self) -> bool {
        self.pinned.lock().is_ok_and(|pinned| pinned.is_some())
    }
}

impl Core {
    /// The running dev container of the session that works in `directory`, when it has one, so that a shell opened there runs in it as the agent does.
    fn container_of(&self, directory: &Path) -> Result<Option<pm_transport::Enclosed>, String> {
        let folder = directory.to_string_lossy();
        let enclosed = self.sessions.lock().is_ok_and(|sessions| {
            sessions
                .values()
                .any(|session| session.meta.container && session.meta.directory == folder)
        });
        Ok(if enclosed {
            pm_transport::running_session_container(&folder)
        } else {
            None
        })
    }

    /// Starts a shell in `directory`, which clients know by `label`, belonging to `session`, and returns its number.
    pub(crate) fn open_terminal(
        self: &Arc<Self>,
        directory: &Path,
        label: &str,
        session: Option<u64>,
        columns: u16,
        rows: u16,
    ) -> Result<u64, String> {
        self.open_shell(
            directory,
            label,
            session,
            (columns, rows),
            &BTreeMap::new(),
            None,
        )
    }

    /// Starts a shell in `directory`, which clients know by `label`, belonging to `session`, `size` columns by rows, with `env` added to its environment and `command`, when there is one, typed into it as the reader would type it; returns its number.
    pub(crate) fn open_shell(
        self: &Arc<Self>,
        directory: &Path,
        label: &str,
        session: Option<u64>,
        size: (u16, u16),
        env: &BTreeMap<String, String>,
        command: Option<&str>,
    ) -> Result<u64, String> {
        let enclosed = self.container_of(directory)?;
        let terminal = Arc::new(Terminal::start(
            directory,
            label,
            session,
            size.0,
            size.1,
            env,
            enclosed.as_ref(),
        )?);
        let mut reader = terminal
            .master
            .lock()
            .map_err(|_| "the server is shutting down".to_owned())?
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let number = self.next_terminal();
        if let Ok(mut held) = self.terminals.lock() {
            held.insert(number, terminal.clone());
        }
        if let Some(command) = command {
            terminal.write(format!("{command}\n").as_bytes());
        }
        let core = self.clone();
        std::thread::spawn(move || {
            let mut buffer = [0u8; CHUNK];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                terminal.print(number, &buffer[..count]);
                terminal.watch_output(number, &buffer[..count]);
            }
            if let Ok(mut held) = core.terminals.lock() {
                held.remove(&number);
            }
            core.broadcast(&ServerMessage::TerminalExited { terminal: number }, None);
        });
        Ok(number)
    }

    /// The shell numbered `number`, if the server still holds it.
    fn terminal(&self, number: u64) -> Option<Arc<Terminal>> {
        self.terminals.lock().ok()?.get(&number).cloned()
    }

    /// Subscribes `connection` to the shell numbered `number`; false when there is none.
    pub(crate) fn attach_terminal(
        &self,
        connection: &Arc<Connection>,
        number: u64,
        after: u64,
    ) -> bool {
        match self.terminal(number) {
            Some(terminal) => {
                terminal.attach(number, connection, after);
                true
            }
            None => false,
        }
    }

    /// Types `data` into the shell numbered `number`; false when there is none.
    pub(crate) fn type_into_terminal(&self, number: u64, data: &[u8]) -> bool {
        self.terminal(number)
            .map(|terminal| terminal.write(data))
            .is_some()
    }

    /// Resizes the window of the shell numbered `number`; false when there is none.
    pub(crate) fn resize_terminal(&self, number: u64, columns: u16, rows: u16) -> bool {
        self.terminal(number)
            .map(|terminal| terminal.resize(columns, rows))
            .is_some()
    }

    /// Makes the shell numbered `number` belong to session `session`, as when it was opened on the page for starting work and handed to the session started there; returns whether there is such a shell.
    pub(crate) fn claim_terminal(&self, number: u64, session: u64) -> bool {
        let terminal = self
            .terminals
            .lock()
            .ok()
            .and_then(|held| held.get(&number).cloned());
        match terminal
            .as_ref()
            .and_then(|terminal| terminal.session.lock().ok())
        {
            Some(mut owner) => {
                *owner = Some(session);
                true
            }
            None => false,
        }
    }

    /// Pins the shell numbered `number` to the project folder `project`, so that closing its session or removing its folder leaves it running, or unpins it when `project` is nothing; returns whether there is such a shell.
    pub(crate) fn pin_terminal(&self, number: u64, project: Option<String>) -> bool {
        match self
            .terminal(number)
            .as_ref()
            .and_then(|terminal| terminal.pinned.lock().ok())
        {
            Some(mut pinned) => {
                *pinned = project;
                true
            }
            None => false,
        }
    }

    /// Ends the shell numbered `number` and forgets it; false when there is none.
    pub(crate) fn close_terminal(&self, number: u64) -> bool {
        let removed = self
            .terminals
            .lock()
            .ok()
            .and_then(|mut held| held.remove(&number));
        match removed {
            Some(terminal) => {
                terminal.kill();
                true
            }
            None => false,
        }
    }

    /// Ends, with [`Core::close_terminal`], every shell whose label is exactly `directory`, the folder a client opened it in, except those pinned, and returns how many it ended.
    pub(crate) fn close_terminals_in(&self, directory: &str) -> usize {
        let numbers: Vec<u64> = self.terminals.lock().map_or_else(
            |_| Vec::new(),
            |held| {
                held.iter()
                    .filter(|(_, terminal)| {
                        terminal.directory == directory && !terminal.is_pinned()
                    })
                    .map(|(number, _)| *number)
                    .collect()
            },
        );
        numbers
            .into_iter()
            .filter(|number| self.close_terminal(*number))
            .count()
    }

    /// Ends, with [`Core::close_terminal`], every shell that belongs to session `session`, except those pinned, and returns how many it ended.
    pub(crate) fn close_terminals_of(&self, session: u64) -> usize {
        let numbers: Vec<u64> = self.terminals.lock().map_or_else(
            |_| Vec::new(),
            |held| {
                held.iter()
                    .filter(|(_, terminal)| {
                        !terminal.is_pinned()
                            && terminal
                                .session
                                .lock()
                                .is_ok_and(|owner| *owner == Some(session))
                    })
                    .map(|(number, _)| *number)
                    .collect()
            },
        );
        numbers
            .into_iter()
            .filter(|number| self.close_terminal(*number))
            .count()
    }

    /// What the server knows about each shell, oldest first.
    pub(crate) fn terminal_infos(&self) -> Vec<TerminalInfo> {
        let Ok(held) = self.terminals.lock() else {
            return Vec::new();
        };
        let mut infos: Vec<TerminalInfo> = held
            .iter()
            .map(|(number, terminal)| terminal.info(*number))
            .collect();
        infos.sort_by_key(|info| info.terminal);
        infos
    }
}

#[cfg(test)]
mod tests;
