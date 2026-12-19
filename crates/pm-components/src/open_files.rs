//! The files open in the window beside the conversation: one tab each, a file looked at in a tab that the next one replaces, and kept once it is changed.

use crate::areas::EditorEvent;
use crate::target::Target;
use pm_editor::Edit;

use crate::git_prompts::Prompt;
use crate::panes::Item;
use crate::preview::Rendering;
use crate::state::{Outgoing, Page, Tab, WorkspaceState};
use pm_editor::Document;

/// How tall the strip above the lines is, in logical pixels.
pub const STRIP: f32 = 40.0;

/// What a file open in the window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Contents {
    /// The server has not answered yet.
    Loading,
    /// The text of the file.
    Text(Box<Document>),
    /// The pixels of a picture file, decoded.
    Picture(rustle::ImageData),
    /// Why there is nothing to show.
    Message(String),
}

/// A file open in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewer {
    /// The file, from the root of the repository.
    pub path: String,
    /// Whether it is read from the last commit rather than from the folder.
    pub head: bool,
    /// What it holds.
    pub contents: Contents,
    /// The list of its lines, which says how far down it is scrolled; a file shown rendered scrolls by the list's scroll state.
    pub scroll: rustle::LazyListState,
    /// How far down the card about a place in it is scrolled, in logical pixels.
    pub hover_scroll: rustle::ScrollState,
    /// How far right its long lines are scrolled, shared by every line, whose scrollbar does not show since each line scrolls on its own.
    pub sideways: rustle::ScrollState,
    /// Whether it is only being looked at: its tab is given up to the next file looked at, until the file is changed.
    pub preview: bool,
    /// Where the file was left when the window last closed, put back once its text arrives.
    pub left: Option<Left>,
    /// The place the caret goes to once the text arrives, as when the file was opened to show where something is defined.
    pub jump: Option<pm_protocol::Position>,
    /// Whether the tab is pinned: kept at the start of the strip, and left open when the tabs around it are closed.
    pub pinned: bool,
    /// Whether a file that can be rendered shows its source instead.
    pub source: bool,
    /// Whether a markdown file shown as its source shows its rendering beside it too.
    pub split: bool,
    /// The text of a vector picture drawn, or why it could not be, once it has been tried.
    pub drawn: Option<Result<rustle::ImageData, String>>,
    /// Whether it is open only for the excerpts, which leaves its tab out of the strip.
    pub hidden: bool,
}

/// Where a file was left when the window closed: what it held that was not saved, and the caret.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Left {
    /// The text that was not written to the folder, when the file had changes.
    pub unsaved: Option<String>,
    /// The caret, as a byte offset into the text.
    pub caret: usize,
}

impl Left {
    /// Puts the unsaved text and the caret back into `document`, which was just read from the folder.
    fn put_back(self, document: &mut Document) {
        if let Some(text) = self.unsaved.filter(|_| !document.field.is_read_only()) {
            let before = document.field.text().to_owned();
            let before_lines = document.line_index().clone();
            document.field.apply(Edit::Place(0, false));
            document.field.apply(Edit::Place(before.len(), true));
            document.field.apply(Edit::Paste(text));
            document.refresh(&before, &before_lines);
        }
        let caret = self.caret.min(document.field.text().len());
        if document.field.text().is_char_boundary(caret) {
            document.field.apply(Edit::Place(caret, false));
        }
    }
}

/// Puts the caret of `document` at `position` and scrolls its list of lines `scroll` for its line to show a little below the top, rows `row` logical pixels tall holding `columns` characters when lines wrap.
pub(crate) fn jump(
    document: &mut Document,
    position: pm_protocol::Position,
    scroll: &rustle::LazyListState,
    row: f32,
    columns: Option<usize>,
) {
    let line = document.jump(position);
    let target = document.wrapped_row_of_line(line, columns) as f32 - 6.0;
    crate::viewer::scroll_document_to_row(scroll, document, target, columns, row);
}

/// A scroll state whose scrollbar never shows.
fn hidden_bar_scroll() -> rustle::ScrollState {
    let scroll = rustle::ScrollState::default();
    scroll.set_scrollbar(rustle::ScrollbarStyle {
        visibility: rustle::ScrollbarVisibility::Hidden,
        ..crate::theme::scrollbar()
    });
    scroll
}

impl Viewer {
    /// A file looked at in a tab the next one replaces, at `path`, read from the last commit when `head`, holding `contents`.
    pub(crate) fn new(path: String, head: bool, contents: Contents) -> Self {
        Self {
            path,
            head,
            contents,
            scroll: rustle::LazyListState::default(),
            hover_scroll: rustle::ScrollState::default(),
            sideways: hidden_bar_scroll(),
            preview: true,
            left: None,
            jump: None,
            pinned: false,
            source: false,
            split: false,
            drawn: None,
            hidden: false,
        }
    }

    /// The text the file holds, when it holds text.
    pub fn document(&self) -> Option<&Document> {
        match &self.contents {
            Contents::Text(document) => Some(document),
            _ => None,
        }
    }

    /// The text the file holds, to change, when it holds text.
    pub(crate) fn document_mut(&mut self) -> Option<&mut Document> {
        match &mut self.contents {
            Contents::Text(document) => Some(document),
            _ => None,
        }
    }

    /// Whether the file has changes that were not written to the folder.
    pub fn is_dirty(&self) -> bool {
        self.document().is_some_and(|document| document.is_dirty())
    }

    /// How the file is shown rendered, or nothing when it is shown as its source.
    pub fn rendering(&self) -> Option<Rendering> {
        Rendering::of(&self.path).filter(|rendering| !rendering.has_source() || !self.source)
    }

    /// Whether the file is markdown shown as its source with its rendering beside it.
    pub fn shows_split(&self) -> bool {
        self.split && self.source && Rendering::of(&self.path) == Some(Rendering::Markdown)
    }

    /// What asks for the text of the file to be drawn as a vector picture, when it is one and is shown rendered.
    fn draw_request(&self, session: usize) -> Option<Outgoing> {
        let document = self.document()?;
        (self.rendering() == Some(Rendering::Vector)).then(|| Outgoing::DrawVector {
            session,
            path: self.path.clone(),
            head: self.head,
            text: document.field.text().to_owned(),
        })
    }
}

impl WorkspaceState {
    /// How many characters a row of the file shown holds when long lines wrap, as soft wrap and the view's width say, or nothing when they do not.
    pub fn wrap_columns(&self) -> Option<usize> {
        let fitting = self.code_size.get().map(|size| {
            let cell = crate::theme::code_cell(self.editor.font_size as f32);
            let scale = crate::theme::step_scale();
            let numbers = if self.editor.line_numbers { 13.0 } else { 2.0 };
            let runs = match self.git.shown {
                Some(file) if !self.run_lines_of(file).is_empty() => crate::viewer::RUN_CELL,
                _ => 0.0,
            };
            let gutter =
                3.0 + (numbers + 4.0) * 4.0 * scale + 12.0 + crate::viewer::BREAKPOINT_CELL + runs;
            (((size.width - gutter) / cell.max(1.0)).floor() as usize).max(10)
        });
        match self.editor.soft_wrap {
            pm_editor::SoftWrap::Off => None,
            pm_editor::SoftWrap::Edge => fitting,
            pm_editor::SoftWrap::LineLength => Some(
                fitting.map_or(self.editor.preferred_line_length, |fitting| {
                    fitting.min(self.editor.preferred_line_length)
                }),
            ),
        }
    }

    /// The file whose tab is showing, if one is.
    pub fn shown_viewer(&self) -> Option<&Viewer> {
        self.git
            .shown
            .and_then(|index| self.git.viewers.get(index))
            .filter(|_| matches!(self.tab, Tab::File | Tab::Excerpts))
    }

    /// The file of the tab chosen, to change, whichever view shows.
    pub(crate) fn chosen_viewer_mut(&mut self) -> Option<&mut Viewer> {
        self.git.viewers.get_mut(self.git.shown?)
    }

    /// The text of the file whose tab is showing, if it holds text.
    pub fn shown_document(&self) -> Option<&Document> {
        self.shown_viewer()?.document()
    }

    /// Puts `viewer` in the tab of the file only looked at, which it closes and returns, or in a new tab when there is none, and gives its position.
    pub(crate) fn take_preview_tab(
        &mut self,
        session: usize,
        viewer: Viewer,
    ) -> (usize, Option<Viewer>) {
        let Some(index) = self.git.viewers.iter().position(|held| held.preview) else {
            self.git.viewers.push(viewer);
            return (self.git.viewers.len() - 1, None);
        };
        let replaced = std::mem::replace(&mut self.git.viewers[index], viewer);
        self.close_document(session, &replaced);
        (index, Some(replaced))
    }

    /// Looks at the file at `path` in the window, as it is in the last commit when `head`, and asks the server for it; a file already open is shown, and any other takes the tab of the file looked at before.
    pub fn open_viewer(&mut self, path: String, head: bool) {
        let Some(session) = self.review_index() else {
            return;
        };
        self.recent_files.retain(|held| *held != path);
        self.recent_files.insert(0, path.clone());
        self.recent_files.truncate(crate::listing::RECENT_FILES);
        self.settle_panes();
        let held = self
            .git
            .viewers
            .iter()
            .position(|viewer| viewer.path == path && viewer.head == head);
        let shown = match held {
            Some(index) => {
                self.git.viewers[index].hidden = false;
                index
            }
            None => {
                let viewer = Viewer::new(path.clone(), head, Contents::Loading);
                self.outbox.push(match Rendering::of(&path) {
                    Some(Rendering::Picture) => Outgoing::ReadPicture {
                        session,
                        path,
                        head,
                    },
                    _ => Outgoing::ReadFile {
                        session,
                        path,
                        head,
                    },
                });
                let (index, replaced) = self.take_preview_tab(session, viewer);
                if let Some(replaced) = replaced {
                    self.replace_pane_item(
                        Item::File {
                            path: replaced.path,
                            head: replaced.head,
                        },
                        Item::File {
                            path: self.git.viewers[index].path.clone(),
                            head,
                        },
                    );
                }
                index
            }
        };
        self.git.shown = Some(shown);
        self.tab = Tab::File;
    }

    /// Makes sure the file at `path` of the session at `session` is open, reading it when it is not, in a tab that is left out of the strip, and returns its position.
    pub(crate) fn load_hidden_viewer(&mut self, session: usize, path: &str) -> usize {
        if let Some(index) = self
            .git
            .viewers
            .iter()
            .position(|viewer| viewer.path == path && !viewer.head)
        {
            return index;
        }
        self.outbox.push(Outgoing::ReadFile {
            session,
            path: path.to_owned(),
            head: false,
        });
        self.git.viewers.push(Viewer {
            preview: false,
            hidden: true,
            ..Viewer::new(path.to_owned(), false, Contents::Loading)
        });
        self.git.viewers.len() - 1
    }

    /// Starts the controls over, keeping the files open, which belong to the folder being worked in and are swapped by [`Self::sync_files_owner`].
    pub(crate) fn fresh_git(&mut self) {
        let viewers = std::mem::take(&mut self.git.viewers);
        let shown = self.git.shown;
        self.git = crate::git_controls::GitControls::default();
        self.git.viewers = viewers;
        self.git.shown = shown;
    }

    /// Makes the open files the ones of the folder the review panel is about: those of the folder left are kept aside, under its session, and those kept aside for the one arrived at are brought back, so every workspace and session shows its own files. A page with no folder, such as the one that starts a chat, keeps nothing aside, and arriving from it still brings back what the folder arrived at had.
    pub(crate) fn sync_files_owner(&mut self) {
        let now = self.review_index();
        if now == self.files_owner {
            return;
        }
        if self.excerpts.is_some() {
            *self = std::mem::replace(self, Self::new(&[])).excerpts_closed();
        }
        if let Some(before) = self.files_owner {
            let tabs = (std::mem::take(&mut self.git.viewers), self.git.shown.take());
            if !tabs.0.is_empty() {
                self.file_stash.insert(before, tabs);
            }
            self.pane_stash
                .insert(before, std::mem::take(&mut self.panes));
            self.search_stash
                .insert(before, std::mem::take(&mut self.project_search));
            let repository = self.git.take_repository();
            self.git_stash.insert(before, repository);
            let prompt = std::mem::replace(&mut self.prompt, crate::state::prompt_field(""));
            self.prompt_stash.insert(
                before,
                (
                    prompt,
                    std::mem::take(&mut self.attachments),
                    std::mem::take(&mut self.elements),
                    std::mem::take(&mut self.captures),
                ),
            );
        }
        if let Some((viewers, shown)) = now.and_then(|now| self.file_stash.remove(&now)) {
            self.git.viewers = viewers;
            self.git.shown = shown;
        }
        if let Some(panes) = now.and_then(|now| self.pane_stash.remove(&now)) {
            self.panes = panes;
        }
        if let Some(search) = now.and_then(|now| self.search_stash.remove(&now)) {
            self.project_search = search;
        }
        let repository = now
            .and_then(|now| self.git_stash.remove(&now))
            .unwrap_or_default();
        self.git.put_repository(repository);
        if let Some((prompt, attachments, elements, captures)) =
            now.and_then(|now| self.prompt_stash.remove(&now))
        {
            self.prompt = prompt;
            self.attachments = attachments;
            self.elements = elements;
            self.captures = captures;
        }
        self.files_owner = now;
        if let (Page::Session(session), Some(tab)) =
            (self.page, now.and_then(|now| self.tab_stash.remove(&now)))
            && Some(session) == now
            && (tab != Tab::File || self.git.shown.is_some())
        {
            self.tab = tab;
        }
    }

    /// The open file at `path` of the session at `session`, read from the last commit when `head`, whether it is showing or kept aside.
    fn viewer_of(&mut self, session: usize, path: &str, head: bool) -> Option<&mut Viewer> {
        self.viewers_of(session)?
            .iter_mut()
            .find(|viewer| viewer.path == path && viewer.head == head)
    }

    /// The open files of the session at `session`, whether they are showing or kept aside.
    fn viewers_of(&mut self, session: usize) -> Option<&mut Vec<Viewer>> {
        if self.files_owner == Some(session) {
            Some(&mut self.git.viewers)
        } else {
            self.file_stash.get_mut(&session).map(|tabs| &mut tabs.0)
        }
    }

    /// The state after the file shown is kept open because the reader pressed its tab or its row twice in quick succession, which is how a file looked at is kept without changing it.
    pub fn with_file_kept(mut self, id: Target) -> Self {
        let tab = match id {
            Target::Editor(EditorEvent::FileTab(index)) if index < self.git.viewers.len() => {
                Some(index)
            }
            _ => None,
        };
        let row = (self.tree_row_of(id).is_some_and(|target| !target.folder))
            .then_some(self.git.shown)
            .flatten();
        if let Some(viewer) = tab
            .or(row)
            .and_then(|index| self.git.viewers.get_mut(index))
        {
            viewer.preview = false;
        }
        self
    }

    /// The state after the server answered for the file at `path` of the session at `session`: its text, whether it was cut short and the installed language it is written in, or why there is none. A file already showing its text, read again, keeps its caret, and is left alone when it has unsaved changes or the text did not change.
    pub fn with_file(
        mut self,
        session: usize,
        path: &str,
        head: bool,
        read: Result<(Option<String>, bool, Option<String>), String>,
    ) -> Self {
        let current = self.viewer_of(session, path, head).is_some_and(|viewer| {
            viewer.document().is_some_and(|document| {
                document.is_dirty()
                    || matches!(&read, Ok((Some(text), _, _)) if text == document.field.text())
            })
        });
        if current {
            return self;
        }
        let row = self.editor.row_height();
        let columns = self.wrap_columns();
        let language = read
            .as_ref()
            .ok()
            .and_then(|(text, _, language)| text.as_ref().and(language.clone()));
        let mut draw = None;
        if let Some(viewer) = self.viewer_of(session, path, head) {
            if let Some(shown) = viewer.document() {
                let caret = shown.field.caret();
                viewer.left.get_or_insert(Left {
                    unsaved: None,
                    caret,
                });
            }
            viewer.contents = match read {
                Ok((Some(text), truncated, _)) => {
                    let mut document = Document::new(&text, head, truncated);
                    if let Some(left) = viewer.left.take() {
                        left.put_back(&mut document);
                    }
                    if let Some(position) = viewer.jump.take() {
                        jump(&mut document, position, &viewer.scroll, row, columns);
                    }
                    Contents::Text(Box::new(document))
                }
                Ok((None, _, _)) => Contents::Message("This file is not text.".to_owned()),
                Err(reason) => Contents::Message(reason),
            };
            draw = viewer.draw_request(session);
        }
        self.outbox.extend(draw);
        self.ask_shown_figures();
        let opened = !head
            && self
                .viewer_of(session, path, false)
                .is_some_and(|viewer| viewer.document().is_some());
        if opened {
            self.outbox.push(Outgoing::ReadBase {
                session,
                path: path.to_owned(),
            });
        }
        self.took_language(session, path, head, language);
        self
    }

    /// The state after the server answered for the picture file at `path` of the session at `session` with its pixels decoded, or why there are none.
    pub fn with_picture(
        mut self,
        session: usize,
        path: &str,
        head: bool,
        read: Result<rustle::ImageData, String>,
    ) -> Self {
        if let Some(viewer) = self.viewer_of(session, path, head) {
            viewer.contents = match read {
                Ok(picture) => Contents::Picture(picture),
                Err(reason) => Contents::Message(reason),
            };
        }
        self
    }

    /// The state after the text of the vector picture at `path` of the session at `session` was drawn, or could not be.
    pub fn with_drawn(
        mut self,
        session: usize,
        path: &str,
        head: bool,
        drawn: Result<rustle::ImageData, String>,
    ) -> Self {
        if let Some(viewer) = self.viewer_of(session, path, head) {
            viewer.drawn = Some(drawn);
        }
        self
    }

    /// Shows the file shown as its source when `source`, or else rendered, beside its rendering too when `split`, drawing it again as its text now stands.
    fn show_source(&mut self, source: bool, split: bool) {
        let Some(session) = self.review_index() else {
            return;
        };
        let Some(viewer) = self.chosen_viewer_mut() else {
            return;
        };
        viewer.source = source;
        viewer.split = split;
        viewer.scroll.scroll().jump_to(0.0);
        let draw = viewer.draw_request(session);
        self.outbox.extend(draw);
        self.ask_shown_figures();
    }

    /// Asks for every figure of the markdown file shown rendered, alone or beside its source, that is neither drawn nor asked for yet.
    pub(crate) fn ask_shown_figures(&mut self) {
        let Some(session) = self.review_index() else {
            return;
        };
        let Some(viewer) = self.shown_viewer().filter(|viewer| {
            viewer.rendering() == Some(Rendering::Markdown) || viewer.shows_split()
        }) else {
            return;
        };
        let Some(document) = viewer.document() else {
            return;
        };
        let wanted = crate::figures::figures_of(document.field.text(), Some(&viewer.path));
        self.ask_figures(wanted, Some(session));
    }

    /// Follows the link at `place` among those of the markdown file shown rendered: an address on the web opens in the browser, and a file of the repository opens in a tab.
    fn follow_preview_link(&mut self, place: usize) {
        let Some(viewer) = self.shown_viewer() else {
            return;
        };
        let Some(document) = viewer.document() else {
            return;
        };
        let Some(address) = pm_markdown::links(document.field.text())
            .into_iter()
            .nth(place)
        else {
            return;
        };
        if pm_harness::is_web_address(&address) {
            self.outbox.push(Outgoing::Open { address });
        } else if let Some(path) = crate::preview::linked_path(&viewer.path, &address) {
            let head = viewer.head;
            self.open_viewer(path, head);
        }
    }

    /// The state with the file shown scrolled just far enough to show the caret, in a view `height` logical pixels tall.
    pub fn with_caret_shown(mut self, height: f32) -> Self {
        let row = self.editor.row_height();
        let columns = self.wrap_columns();
        let wanted_margin = self.editor.vertical_scroll_margin;
        let Some(viewer) = self.chosen_viewer_mut() else {
            return self;
        };
        let Some(document) = viewer.document() else {
            return self;
        };
        let caret = document.caret_row(columns) as f32;
        let view = (height - STRIP).max(row) / row;
        let room = (view / 2.0).floor().max(0.0) as usize;
        let margin = wanted_margin.min(room) as f32;
        let top = viewer.top_row(columns, row);
        if caret - margin < top {
            viewer.scroll_to_row(caret - margin, columns, row);
        } else if caret + 1.0 + margin > top + view {
            viewer.scroll_to_row(caret + 1.0 + margin - view, columns, row);
        }
        self
    }

    /// Writes the file shown to the folder.
    pub(crate) fn save_file(&mut self) {
        let Some(session) = self.review_index() else {
            return;
        };
        let (trim, final_newline) = (
            self.editor.remove_trailing_whitespace_on_save,
            self.editor.ensure_final_newline_on_save,
        );
        self.edit_shown(|document| {
            (!document.field.is_read_only())
                .then(|| document.tidy_edit(trim, final_newline))
                .flatten()
        });
        let Some(viewer) = self.chosen_viewer_mut() else {
            return;
        };
        let Some(document) = viewer.document_mut() else {
            return;
        };
        if document.field.is_read_only() || !document.is_dirty() {
            return;
        }
        document.mark_saved();
        let text = document.to_save();
        let path = viewer.path.clone();
        self.git.trouble = None;
        self.outbox.push(Outgoing::Write {
            session,
            path,
            text,
        });
    }

    /// The state after the server answered a write of the file at `path` of the session at `session`: a file that could not be written is changed again as far as the window can tell.
    pub fn with_file_written(mut self, session: usize, path: &str, failed: bool) -> Self {
        if failed && let Some(viewers) = self.viewers_of(session) {
            for viewer in viewers
                .iter_mut()
                .filter(|viewer| viewer.path == path && !viewer.head)
            {
                if let Some(document) = viewer.document_mut() {
                    document.mark_unsaved();
                }
            }
        }
        self
    }

    /// Closes the tab at `index`, first asking when its file has changes that were not saved.
    pub(crate) fn close_file(&mut self, index: usize) {
        if self.git.viewers.get(index).is_some_and(Viewer::is_dirty) {
            self.git.shown = Some(index);
            self.tab = Tab::File;
            self.ask(Prompt::Unsaved(index));
        } else {
            self.discard_file(index);
        }
    }

    /// Closes the tab at `index`, whatever its file holds, and shows the tab beside it or else the view before.
    pub(crate) fn discard_file(&mut self, index: usize) {
        if index >= self.git.viewers.len() {
            return;
        }
        let closed = self.git.viewers.remove(index);
        if let Some(session) = self.review_index() {
            self.close_document(session, &closed);
            self.remember_closed_tab(session, &closed);
        }
        self.git.shown = match self.git.shown {
            _ if self.git.viewers.is_empty() => None,
            Some(shown) if shown > index => Some(shown - 1),
            Some(shown) if shown == index => Some(index.min(self.git.viewers.len() - 1)),
            other => other,
        };
        if self.git.shown.is_none() && self.tab == Tab::File {
            self.tab = match self.review_session() {
                Some(session) if !session.changes.is_empty() => Tab::Diff,
                _ => Tab::Chat,
            };
        }
    }

    /// Closes every tab of the file at `path`, or of a file in it, because it was renamed or taken off the disk.
    pub(crate) fn drop_viewer_of(&mut self, path: &str) {
        let inside = |held: &str| {
            held == path
                || held
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        while let Some(index) = self
            .git
            .viewers
            .iter()
            .position(|viewer| !viewer.head && inside(&viewer.path))
        {
            self.discard_file(index);
        }
        self.forget_closed_tabs(path);
    }

    /// Carries out `action` if it is a tab of an open file, a button of one or the file's own keys, and says whether it was.
    pub(crate) fn press_files(&mut self, action: Target) -> bool {
        let count = self.git.viewers.len();
        match action {
            Target::Editor(EditorEvent::FileTab(index)) if index < count => {
                self.git.shown = Some(index);
                self.tab = Tab::File;
                self.ask_shown_figures();
            }
            Target::Editor(EditorEvent::FileClose(index)) if index < count => {
                if self.git.viewers[index].pinned {
                    self.git.viewers[index].pinned = false;
                } else {
                    self.close_file(index);
                }
            }
            Target::Editor(EditorEvent::PreviewLink(place)) => self.follow_preview_link(place),
            Target::Editor(EditorEvent::PreviewShow) => self.show_source(false, false),
            Target::Editor(EditorEvent::SourceShow) => self.show_source(true, false),
            Target::Editor(EditorEvent::SplitShow) => self.show_source(true, true),
            Target::Editor(EditorEvent::EditorSave) => self.format_then_save(true, None),
            Target::Editor(EditorEvent::EditorField) => {}
            _ if self.offer_pressed(action) => {}
            _ => return false,
        }
        true
    }
}
