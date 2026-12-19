//! What the app does with the selections of the conversation's text, of the rendering of a
//! markdown file and of the card about a place, which their selection containers make as the
//! pointer presses and drags: letting go of them on a press elsewhere, the keys that select
//! all and copy outside a text field, and the menu over a message that copies or selects all.

use pm_components::areas::{EditorEvent, MenuEvent};
use pm_components::events::Event;
use pm_components::message_menu::is_message_menu_item;
use pm_components::target::Target;
use pm_editor::Edit;
use pm_pages::Screen;
use rustle::{Key, KeyEvent, SelectionPoint};

use super::App;
use crate::keys::{self, Clip};

impl App {
    /// Lets go of the selections a primary press on `on`, or on no control, lands outside
    /// of, as a press elsewhere takes focus from a selection container: the conversation's
    /// unless the conversation said the press is in it, the rendering's unless the rendering
    /// said so, the card's unless it is on the card, and none when the press is on a row of
    /// the menu over a message, which may act on the selection.
    pub(super) fn text_press(&mut self, on: Option<Target>) {
        let in_conversation = std::mem::take(&mut self.pressed_in_conversation);
        let in_preview = std::mem::take(&mut self.pressed_in_preview);
        if on.is_some_and(is_message_menu_item) {
            return;
        }
        if in_conversation || in_preview {
            self.preview_text_last = in_preview;
        }
        if !in_conversation {
            self.chat_selection().clear();
        }
        if !in_preview {
            self.model.read(Screen::preview_selection).clear();
        }
        if on != Some(Target::Editor(EditorEvent::HoverCard)) {
            self.model.read(Screen::hover_selection).clear();
        }
    }

    /// Selects the whole text last pressed in, copies the selected text or lets go of it
    /// when a key asks for that outside a text field, or over one while text of the
    /// rendering of a markdown file is selected, and says whether it did.
    pub(super) fn text_key(&mut self, event: &KeyEvent) -> bool {
        let area = self.text_area();
        if self.typing() && !(self.preview_text_last && area.selection().is_some()) {
            return false;
        }
        if matches!(keys::edit(event), Some(Edit::SelectAll)) {
            area.select_all();
            return area.selection().is_some();
        }
        if area.selection().is_none() {
            return false;
        }
        if event.key == Key::Escape {
            area.clear();
            return true;
        }
        if keys::clip(event) != Some(Clip::Copy) {
            return false;
        }
        self.copy_selection(&area);
        true
    }

    /// The selection of the text last pressed in: the rendering of a markdown file or the
    /// conversation.
    fn text_area(&self) -> rustle::SelectionState {
        match self.preview_text_last {
            true => self.model.read(Screen::preview_selection),
            false => self.chat_selection(),
        }
    }

    /// The selection of the conversation's text.
    pub(super) fn chat_selection(&self) -> rustle::SelectionState {
        self.model.read(Screen::chat_selection)
    }

    /// The two ends of the selected stretch of the conversation's text, if any is selected.
    pub(super) fn text_selection(&self) -> Option<(SelectionPoint, SelectionPoint)> {
        self.chat_selection().selection()
    }

    /// The selected text of the text last pressed in, as it is copied, or nothing when none is selected.
    #[cfg(test)]
    pub(super) fn selected_text(&self) -> String {
        self.text_area().selected_text().unwrap_or_default()
    }

    /// Puts the text selected in `area` on the clipboard, when some is selected.
    pub(super) fn copy_selection(&mut self, area: &rustle::SelectionState) {
        let Some(text) = area.selected_text() else {
            return;
        };
        if let Some(clipboard) = self.clipboard() {
            clipboard.set_text(&text);
        }
    }

    /// Opens the menu over the message `message` at `at`, in the window, as a secondary press
    /// there asks, and closes any other menu; with no message, only closes the menus.
    pub(super) fn open_message_menu(&mut self, message: Option<usize>, at: (f32, f32)) {
        self.note_press();
        let at = self.framed_point(at);
        let selected = self.text_selection().is_some();
        self.model.update(|state| {
            let closed = std::mem::take(state).in_workspace(|state| state.without_menu());
            *state = match message {
                Some(message) => {
                    closed.in_workspace(|state| state.with_message_menu(message, at, selected))
                }
                None => closed,
            };
        });
    }

    /// Carries out the row `row` of the menu over a message, and closes the menu.
    pub(super) fn message_menu_action(&mut self, row: Target) {
        match row {
            Target::Menu(MenuEvent::MessageMenuCopy) => self.copy_selection(&self.chat_selection()),
            Target::Menu(MenuEvent::MessageMenuSelectAll) => self.chat_selection().select_all(),
            _ => {}
        }
        self.model.update(|state| {
            *state = std::mem::take(state).in_workspace(|state| state.handle(Event::pressing(row)))
        });
        self.deliver();
    }
}
