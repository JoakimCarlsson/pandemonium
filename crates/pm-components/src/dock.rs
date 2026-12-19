//! The terminal dock's state: the shells open in each session and what is done to them.

use crate::areas::TerminalEvent;
use crate::target::Target;
use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;

use pm_buffer::Reach;
use pm_terminal::{Emulator, Link};

use crate::sample::Session;

use crate::state::{Outgoing, Page, ProblemsKey, WorkspaceState};

/// The tabs of the dock, one of which shows at a time.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BottomTab {
    /// What is wrong with the files of the project.
    Problems,
    /// The program being debugged.
    Debug,
    /// What the audit of the project's dependencies found.
    Dependencies,
    /// The shells.
    #[default]
    Terminal,
}

/// How many columns and lines a shell has before the dock has been measured.
pub const FIRST_SIZE: (u16, u16) = (80, 24);

/// An emulator that the state and what draws it share.
#[derive(Clone)]
pub struct Shared(Rc<RefCell<Emulator>>);

impl Shared {
    /// An emulator of `columns` by `rows`.
    fn new(columns: u16, rows: u16) -> Self {
        Self(Rc::new(RefCell::new(Emulator::new(
            columns as usize,
            rows as usize,
        ))))
    }

    /// Reads the emulator.
    pub fn read(&self) -> Ref<'_, Emulator> {
        self.0.borrow()
    }

    /// Changes the emulator.
    pub fn write(&self) -> RefMut<'_, Emulator> {
        self.0.borrow_mut()
    }
}

impl std::fmt::Debug for Shared {
    /// The emulator's size and version, which is all that tells two apart.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let held = self.read();
        write!(
            formatter,
            "Emulator({}x{} v{})",
            held.columns(),
            held.rows(),
            held.version()
        )
    }
}

impl PartialEq for Shared {
    /// Whether both are the same emulator.
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// One shell of a session's dock.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTab {
    /// What names it in this window, which the server's number for it is looked up by.
    pub id: u64,
    /// The number in its name, `Terminal 1` for one.
    pub label: usize,
    /// What it printed, as a window shows it.
    pub emulator: Shared,
    /// How many lines it is scrolled back from its end.
    pub back: usize,
    /// Whether the shell has ended.
    pub exited: bool,
    /// Text an input method is composing at the cursor, shown but not yet sent to the shell.
    pub composing: String,
    /// The link under the pointer while Ctrl is held, underlined as what a press opens.
    pub link: Option<Link>,
    /// What the task run in it is called, when it was started to run one.
    pub task: Option<String>,
    /// Whether it is pinned, so that it keeps running, kept with its project, when its session closes.
    pub pinned: bool,
}

impl TerminalTab {
    /// What the tab is called.
    pub fn name(&self) -> String {
        match &self.task {
            Some(task) => task.clone(),
            None => format!("Terminal {}", self.label),
        }
    }
}

impl WorkspaceState {
    /// Makes a tab for a new shell of the session at `session`, `columns` by `rows`, and makes it the one showing.
    pub(crate) fn add_terminal(&mut self, session: usize, columns: u16, rows: u16) -> Option<u64> {
        let id = self.next_terminal;
        let emulator = Shared::new(columns, rows);
        emulator
            .write()
            .set_scrollback(self.window.terminal.scrollback);
        let held = self.sessions.get_mut(session)?;
        let label = held
            .terminals
            .iter()
            .map(|tab| tab.label)
            .max()
            .unwrap_or(0)
            + 1;
        held.terminals.push(TerminalTab {
            id,
            label,
            emulator,
            back: 0,
            exited: false,
            composing: String::new(),
            link: None,
            task: None,
            pinned: false,
        });
        held.terminal_active = held.terminals.len() - 1;
        self.next_terminal += 1;
        Some(id)
    }

    /// Has every shell keep as many lines to scroll back to as the settings say.
    pub(crate) fn apply_scrollback(&mut self) {
        let lines = self.window.terminal.scrollback;
        for session in &self.sessions {
            for tab in &session.terminals {
                tab.emulator.write().set_scrollback(lines);
            }
        }
    }

    /// Starts a shell in the session the dock is about and shows the dock.
    fn open_terminal(&mut self) {
        self.bottom = BottomTab::Terminal;
        if let Some(session) = self.docked_position() {
            self.open_terminal_in(session, String::new());
        }
    }

    /// Starts a shell in the folder of the file at `path`, from the root of
    /// the folder of the session at `session`, and shows the dock.
    pub(crate) fn open_terminal_beside(&mut self, session: usize, path: &str) {
        let folder = path
            .rsplit_once('/')
            .map(|(folder, _)| folder.to_owned())
            .unwrap_or_default();
        self.open_terminal_in(session, folder);
    }

    /// Starts a shell in `folder`, from the root of the folder of the session at `session`, and shows the dock. Nothing is started for a chat whose scratch folder its server has yet to make.
    pub(crate) fn open_terminal_in(&mut self, session: usize, folder: String) {
        let unplaced = self
            .sessions
            .get(session)
            .is_some_and(|held| held.is_chat() && held.directory.is_empty());
        if unplaced {
            return;
        }
        let (columns, rows) = self.terminal_size;
        if let Some(tab) = self.add_terminal(session, columns, rows) {
            self.terminal = true;
            self.outbox.push(Outgoing::OpenTerminal {
                session,
                folder,
                tab,
                columns,
                rows,
            });
        }
    }

    /// The position of the session the dock is about: the open one, or, on the page for starting work or a project's overview, the stand-in for the project's own folder.
    fn docked_position(&self) -> Option<usize> {
        self.review_index()
            .filter(|position| *position < self.sessions.len())
    }

    /// Whether the dock is about the session whose folder a program is debugged in, so that it has the debug tab.
    pub fn debug_docked(&self) -> bool {
        match (&self.debug.run, self.docked_position()) {
            (Some(run), Some(position)) => run.session == position,
            _ => false,
        }
    }

    /// The session the dock is about, if there is one.
    pub fn docked(&self) -> Option<&Session> {
        self.docked_position()
            .and_then(|position| self.sessions.get(position))
    }

    /// The tab of the dock showing: the one chosen, or the shells when the one chosen is the program being debugged and none is.
    pub fn bottom_tab(&self) -> BottomTab {
        match self.bottom {
            BottomTab::Debug if !self.debug_docked() => BottomTab::Terminal,
            tab => tab,
        }
    }

    /// Shows or hides the dock, starting a first shell when it is shown for a session with none and the shells are what it shows.
    fn toggle_terminal(&mut self) {
        if self.terminal {
            self.terminal = false;
        } else if self.bottom_tab() == BottomTab::Terminal {
            self.reveal_shells();
        } else {
            self.terminal = true;
        }
    }

    /// Shows the dock with the shells in it, starting one when the session the dock is about has none.
    fn show_terminal_tab(&mut self) {
        self.bottom = BottomTab::Terminal;
        self.reveal_shells();
    }

    /// Shows the dock, starting a shell when the session the dock is about has none.
    fn reveal_shells(&mut self) {
        if self
            .docked()
            .is_none_or(|session| session.terminals.is_empty())
        {
            self.open_terminal();
        } else {
            self.terminal = true;
        }
    }

    /// Starts a first shell when the dock is open on the shells of a session that has none, as after another session was brought into view, so that it never shows an empty window.
    pub(crate) fn ensure_terminal(&mut self) {
        if !self.terminal || self.bottom_tab() != BottomTab::Terminal {
            return;
        }
        if let Some(position) = self.docked_position()
            && self.sessions[position].terminals.is_empty()
        {
            self.open_terminal_in(position, String::new());
        }
    }

    /// Shows the dock with the list of problems in it, asking the server what is wrong.
    pub fn show_problems(&mut self) {
        self.bottom = BottomTab::Problems;
        self.terminal = true;
        self.problems_scroll.jump_to(0.0);
        self.ask_problems();
    }

    /// The folder, and the machine it is on, of the session at `session`.
    fn problems_key(&self, session: usize) -> Option<ProblemsKey> {
        let held = self.sessions.get(session)?;
        let host = self.machine_of(held)?;
        Some((host, held.directory.clone()))
    }

    /// Asks the server what is wrong with the files of the folder of the session the dock is about, unless it was asked about that folder and has not answered.
    pub(crate) fn ask_problems(&mut self) {
        let Some(session) = self.docked_position() else {
            return;
        };
        let key = self.problems_key(session);
        if key.is_none() || self.problems_asked == key {
            return;
        }
        self.problems_asked = key;
        self.outbox.push(Outgoing::Problems { session });
    }

    /// Asks again when the list of problems is showing but is about another folder than the one the dock is about, as after another session was brought into view.
    pub(crate) fn ask_problems_again(&mut self) {
        if !self.terminal || self.bottom != BottomTab::Problems {
            return;
        }
        let key = self.docked_position().and_then(|at| self.problems_key(at));
        if self.problems_of != key {
            self.ask_problems();
        }
    }

    /// The problems of the folder of the session the dock is about, none while the list held is about another folder.
    pub fn current_problems(&self) -> &[pm_protocol::Problem] {
        let key = self.docked_position().and_then(|at| self.problems_key(at));
        match &self.problems_of {
            Some(held) if key.as_ref() == Some(held) => &self.problems,
            _ => &[],
        }
    }

    /// The state after the server said what is wrong with the files of the folder of the session at `session`; an answer about a folder the dock is no longer about is dropped.
    pub fn with_problems(mut self, session: usize, problems: Vec<pm_protocol::Problem>) -> Self {
        let key = self.problems_key(session);
        if self.problems_asked == key {
            self.problems_asked = None;
        }
        if key.is_some() && self.docked_position().and_then(|at| self.problems_key(at)) == key {
            if self.problems_of != key {
                self.problems_scroll.jump_to(0.0);
            }
            self.problems = problems;
            self.problems_of = key;
        }
        self
    }

    /// Goes to the place of the problem the reader pressed in the list, when they pressed one.
    pub(crate) fn problem_revealed(mut self) -> Self {
        let Some(index) = self.problem_picked.take() else {
            return self;
        };
        let (Some(session), Some(problem)) = (
            self.docked_position(),
            self.current_problems().get(index).cloned(),
        ) else {
            return self;
        };
        self.go_to_location(
            session,
            pm_protocol::Location {
                path: problem.path,
                span: problem.diagnostic.span,
                inside: true,
                ..pm_protocol::Location::default()
            },
        )
    }

    /// Ends the shell at `index` of the session the dock is about, hiding the dock when it was the last.
    pub(crate) fn close_terminal_tab(&mut self, index: usize) {
        let Some(position) = self.docked_position() else {
            return;
        };
        if let Some(tab) = self.drop_shell(position, index) {
            self.outbox.push(Outgoing::CloseTerminal { tab: tab.id });
        }
    }

    /// Takes the shell at `index` out of the session at `position` and returns it, hiding the dock when it was the last shell showing in it.
    fn drop_shell(&mut self, position: usize, index: usize) -> Option<TerminalTab> {
        let session = &mut self.sessions[position];
        if index >= session.terminals.len() {
            return None;
        }
        let tab = session.terminals.remove(index);
        session.terminal_active = session
            .terminal_active
            .min(session.terminals.len().saturating_sub(1));
        if session.terminals.is_empty()
            && self.docked_position() == Some(position)
            && self.bottom_tab() == BottomTab::Terminal
        {
            self.terminal = false;
            self.sizes.terminal_maximized.set(false);
        }
        Some(tab)
    }

    /// Carries out a press on one of the dock's controls, and says whether `id` was one.
    pub(crate) fn press_terminal(&mut self, id: Target) -> bool {
        match id {
            Target::Terminal(TerminalEvent::Terminal) => self.toggle_terminal(),
            Target::Terminal(TerminalEvent::NewTerminal) => self.open_terminal(),
            Target::Terminal(TerminalEvent::BottomTerminal) => self.show_terminal_tab(),
            Target::Terminal(TerminalEvent::BottomProblems)
            | Target::Terminal(TerminalEvent::BottomProblemsCount) => self.show_problems(),
            Target::Terminal(TerminalEvent::BottomDependencies) => self.show_dependencies(),
            Target::Terminal(TerminalEvent::MaximizeTerminal) => {
                self.sizes
                    .terminal_maximized
                    .set(!self.sizes.terminal_maximized.get());
            }
            Target::Terminal(TerminalEvent::TerminalTab(index))
                if index < self.docked().map_or(0, |session| session.terminals.len()) =>
            {
                self.bottom = BottomTab::Terminal;
                if let Some(position) = self.docked_position() {
                    self.sessions[position].terminal_active = index;
                }
            }
            Target::Terminal(TerminalEvent::TerminalClose(index))
                if index < self.docked().map_or(0, |session| session.terminals.len()) =>
            {
                self.close_terminal_tab(index);
            }
            Target::Terminal(TerminalEvent::TerminalPin(index))
                if index < self.docked().map_or(0, |session| session.terminals.len()) =>
            {
                self.toggle_shell_pin(index);
            }
            Target::Terminal(TerminalEvent::ProblemRow(index))
                if index < self.current_problems().len() =>
            {
                self.problem_picked = Some(index);
            }
            _ => return false,
        }
        true
    }

    /// Pins the shell at `index` of the session the dock is about, or unpins it when it is pinned, and tells its server.
    fn toggle_shell_pin(&mut self, index: usize) {
        let Some(position) = self.docked_position() else {
            return;
        };
        let Some(tab) = self.sessions[position].terminals.get_mut(index) else {
            return;
        };
        tab.pinned = !tab.pinned;
        let (tab, pinned) = (tab.id, tab.pinned);
        self.outbox.push(Outgoing::PinTerminal {
            session: position,
            tab,
            pinned,
        });
    }

    /// Moves the pinned shells of the session at `position`, which is closing, to the stand-in for its project's folder, so that they still show on the project's page; the shell shown there is kept when it had one.
    pub(crate) fn keep_pinned_shells(&mut self, position: usize) {
        let Some(project) = self.sessions.get(position).and_then(|held| held.project) else {
            return;
        };
        let source = &mut self.sessions[position];
        let (pinned, kept): (Vec<TerminalTab>, Vec<TerminalTab>) =
            std::mem::take(&mut source.terminals)
                .into_iter()
                .partition(|tab| tab.pinned);
        source.terminals = kept;
        source.terminal_active = source
            .terminal_active
            .min(source.terminals.len().saturating_sub(1));
        if pinned.is_empty() {
            return;
        }
        let Some(home) = self.home_position(project) else {
            return;
        };
        let target = &mut self.sessions[home];
        if target.terminals.is_empty() {
            target.terminal_active = 0;
        }
        target.terminals.extend(pinned);
    }

    /// The position of the stand-in for the folder of the project at `project`, made when there is none; nothing when there is no such project.
    fn home_position(&mut self, project: usize) -> Option<usize> {
        if let Some(home) = self.review_of(Page::New(project)) {
            return Some(home);
        }
        let directory = self
            .projects
            .get(project)?
            .directory()
            .to_string_lossy()
            .into_owned();
        self.sessions.push(Session::home(project, &directory));
        Some(self.sessions.len() - 1)
    }

    /// The position of the stand-in for the folder of the project on the machine `host` whose folder is `folder`, made when there is none, which a pinned shell kept with that project shows in.
    pub fn pinned_home(&mut self, host: &Option<String>, folder: &str) -> Option<usize> {
        let project = self.projects.iter().position(|project| {
            project.host() == *host && project.directory().to_string_lossy() == folder
        })?;
        self.home_position(project)
    }

    /// The shell showing for the session the dock is about.
    pub fn active_terminal(&self) -> Option<&TerminalTab> {
        let session = self.docked()?;
        session.terminals.get(session.terminal_active)
    }

    /// The shell showing for the session the dock is about, to change.
    pub(crate) fn active_terminal_mut(&mut self) -> Option<&mut TerminalTab> {
        let position = self.docked_position()?;
        let session = &mut self.sessions[position];
        session.terminals.get_mut(session.terminal_active)
    }

    /// Types `data` into the shell showing, which scrolls it back to its end.
    pub fn type_into_terminal(&mut self, data: Vec<u8>) {
        if let Some(tab) = self.active_terminal_mut() {
            tab.back = 0;
            tab.emulator.write().clear_selection();
            let id = tab.id;
            self.outbox.push(Outgoing::TerminalInput { tab: id, data });
        }
    }

    /// Shows `text` an input method is composing at the cursor of the shell showing, or stops showing it when empty.
    pub fn compose_in_terminal(&mut self, text: &str) {
        if let Some(tab) = self.active_terminal_mut() {
            tab.composing = text.chars().filter(|c| !c.is_control()).collect();
        }
    }

    /// Scrolls the shell showing `lines` lines back up, or down when negative.
    pub fn scroll_terminal(&mut self, lines: isize) {
        if let Some(tab) = self.active_terminal_mut() {
            let history = tab.emulator.read().history();
            tab.back = tab.back.saturating_add_signed(lines).min(history);
        }
    }

    /// Tells the shell showing, and the server, that its window is `columns` by `rows` now, when it was not that already.
    pub fn fit_terminal(&mut self, columns: u16, rows: u16) {
        self.terminal_size = (columns, rows);
        let Some(tab) = self.active_terminal_mut() else {
            return;
        };
        let fits = {
            let held = tab.emulator.read();
            (held.columns(), held.rows()) == (columns as usize, rows as usize)
        };
        if fits {
            return;
        }
        tab.emulator.write().resize(columns as usize, rows as usize);
        tab.back = tab.back.min(tab.emulator.read().history());
        let id = tab.id;
        self.outbox.push(Outgoing::ResizeTerminal {
            tab: id,
            columns,
            rows,
        });
    }

    /// Reads what the shell `tab` printed, and answers what the program in it asked.
    pub fn terminal_output(&mut self, tab: u64, data: &[u8]) {
        let Some(found) = self
            .sessions
            .iter_mut()
            .flat_map(|session| session.terminals.iter_mut())
            .find(|held| held.id == tab)
        else {
            return;
        };
        let replies = {
            let mut emulator = found.emulator.write();
            emulator.feed(data);
            emulator.take_replies()
        };
        if found.back > 0 {
            found.back = found.back.min(found.emulator.read().history());
        }
        if !replies.is_empty() {
            self.outbox
                .push(Outgoing::TerminalInput { tab, data: replies });
        }
    }

    /// Takes the shell `tab` out of its session because it ended, hiding the dock when it was the last of the session the dock is about.
    pub fn terminal_exited(&mut self, tab: u64) {
        let found = self
            .sessions
            .iter()
            .enumerate()
            .find_map(|(position, session)| {
                let index = session.terminals.iter().position(|held| held.id == tab)?;
                Some((position, index))
            });
        if let Some((position, index)) = found {
            self.drop_shell(position, index);
        }
    }

    /// Adds a tab for a shell the server already runs for the session at `session`, pinned when `pinned` is set, and returns the name it is known by here.
    pub fn adopt_terminal(
        &mut self,
        session: usize,
        columns: u16,
        rows: u16,
        pinned: bool,
    ) -> Option<u64> {
        let showing = self.terminal;
        let active = self.sessions.get(session)?.terminal_active;
        let had = !self.sessions.get(session)?.terminals.is_empty();
        let id = self.add_terminal(session, columns, rows)?;
        if let Some(tab) = self.sessions[session].terminals.last_mut() {
            tab.pinned = pinned;
        }
        if had {
            self.sessions[session].terminal_active = active;
        }
        self.terminal = showing;
        Some(id)
    }

    /// The web address the cell at `at` of the window of the shell showing is part of, as a line of the window and a column.
    fn terminal_link_at(&self, at: (usize, usize)) -> Option<Link> {
        let tab = self.active_terminal()?;
        let emulator = tab.emulator.read();
        let line = emulator.first_line(tab.back) + at.0;
        emulator
            .link_at((line, at.1), pm_markdown::bare_address)
            .filter(|link| pm_harness::is_web_address(&link.target))
    }

    /// Underlines the web address at `at` of the window of the shell showing, or none when `at` is nothing or holds none.
    pub fn reach_terminal_link(&mut self, at: Option<(usize, usize)>) {
        let link = at.and_then(|at| self.terminal_link_at(at));
        if let Some(tab) = self.active_terminal_mut() {
            tab.link = link;
        }
    }

    /// Whether a web address of the shell showing is underlined as what a press opens.
    pub fn reaching_terminal_link(&self) -> bool {
        self.active_terminal().is_some_and(|tab| tab.link.is_some())
    }

    /// Opens in the browser the web address at `at` of the window of the shell showing, and says whether there was one.
    pub fn open_terminal_link(&mut self, at: (usize, usize)) -> bool {
        let Some(link) = self.terminal_link_at(at) else {
            return false;
        };
        self.outbox.push(Outgoing::Open {
            address: link.target,
        });
        true
    }

    /// The marked text of the shell showing.
    pub fn terminal_selection(&self) -> Option<String> {
        self.active_terminal()?.emulator.read().selected_text()
    }

    /// Marks text in the shell showing, from `anchor` to `head`, each as a line of the window and a column.
    pub fn select_in_terminal(&mut self, anchor: (usize, usize), head: (usize, usize)) {
        if let Some(tab) = self.active_terminal() {
            let first = tab.emulator.read().first_line(tab.back);
            tab.emulator
                .write()
                .select((first + anchor.0, anchor.1), (first + head.0, head.1));
        }
    }

    /// The line counted from the oldest kept that is the first of the window of the shell showing.
    pub fn terminal_first_line(&self) -> Option<usize> {
        let tab = self.active_terminal()?;
        let first = tab.emulator.read().first_line(tab.back);
        Some(first)
    }

    /// What `reach` takes around the cell at `at`, a line counted from the oldest kept and a column, of the shell showing, as its first and last cell.
    pub fn terminal_reach(&self, reach: Reach, at: (usize, usize)) -> Option<pm_terminal::Span> {
        let tab = self.active_terminal()?;
        Some(tab.emulator.read().reach_around(reach, at))
    }

    /// Marks text in the shell showing, from `anchor` to `head`, each a line counted from the oldest kept and a column.
    pub fn select_terminal_span(&mut self, anchor: (usize, usize), head: (usize, usize)) {
        if let Some(tab) = self.active_terminal() {
            tab.emulator.write().select(anchor, head);
        }
    }

    /// Unmarks the text of the shell showing.
    pub fn clear_terminal_selection(&mut self) {
        if let Some(tab) = self.active_terminal() {
            tab.emulator.write().clear_selection();
        }
    }

    /// What the shell showing asks of the keys: whether the arrows send the application form, and whether a paste is wrapped in markers; nothing while no shell shows.
    pub fn terminal_modes(&self) -> Option<(bool, bool)> {
        if !self.terminal {
            return None;
        }
        let emulator = self.active_terminal()?.emulator.read();
        Some((emulator.application_cursor(), emulator.bracketed_paste()))
    }

    /// The position of the session on the machine `host` whose folder holds `directory`, the innermost when several do.
    pub fn session_in(&self, host: &Option<String>, directory: &str) -> Option<usize> {
        self.sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| !session.home)
            .filter_map(|(position, session)| {
                if !self.is_on(session, host) {
                    return None;
                }
                let root = self.debug_root(position)?;
                within(directory, &root).then_some((position, root.len()))
            })
            .max_by_key(|(_, length)| *length)
            .map(|(position, _)| position)
    }

    /// Whether the dock shows a shell, and what its window holds: columns, lines and how far it is scrolled back.
    pub fn terminal_window(&self) -> Option<(usize, usize, usize)> {
        if self.bottom_tab() != BottomTab::Terminal {
            return None;
        }
        let tab = self.active_terminal()?;
        let emulator = tab.emulator.read();
        Some((emulator.columns(), emulator.rows(), tab.back))
    }

    /// Whether pressing `id` shows a shell that should then take the keyboard.
    pub fn takes_keyboard(id: Target) -> bool {
        matches!(
            id,
            Target::Terminal(
                TerminalEvent::Terminal
                    | TerminalEvent::NewTerminal
                    | TerminalEvent::BottomTerminal
                    | TerminalEvent::TerminalTab(_)
            )
        )
    }
}

/// Whether `directory` is `root` or a folder inside it.
fn within(directory: &str, root: &str) -> bool {
    let root = root.trim_end_matches(['/', '\\']);
    directory
        .strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}
