//! What the settings window keeps while it is open, the settings it edits held together, and what is done once one of them changed.

use std::collections::HashMap;

use pm_config::WindowSettings;
use pm_editor::EditorSettings;
use pm_protocol::MachineSettings;
use rustle::TextFieldState;

use crate::settings_catalog::{Keeper, Setting};
use crate::state::{Outgoing, WorkspaceState};

/// What the settings window keeps beside the settings themselves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsPage {
    /// The box every setting is searched with.
    pub find: TextFieldState,
    /// How far the list of sections is scrolled, in logical pixels.
    pub nav_scroll: rustle::ScrollState,
    /// The boxes of the settings written as text, as they are being written.
    pub fields: HashMap<Setting, TextFieldState>,
    /// The line being written to be added to the list of each setting written as a list.
    pub list_adds: HashMap<Setting, TextFieldState>,
    /// The setting whose list of choices is open under it, when one is.
    pub picker: Option<Setting>,
    /// What the open list of choices is narrowed to.
    pub filter: TextFieldState,
    /// The language whose settings the languages page shows, by id; the first installed one when nothing.
    pub language: Option<String>,
    /// The box the keymap's actions are searched with.
    pub keymap_find: TextFieldState,
    /// The families of the fonts installed on this machine, by name.
    pub fonts: Vec<String>,
    /// The families among them whose letters are all as wide as each other.
    pub mono_fonts: Vec<String>,
    /// What looking for a newer release on the channel followed found, once it was looked for.
    pub release: Option<crate::update::Update>,
    /// What the embedded browser's install is doing, or has done, said in a line.
    pub browser: Option<String>,
    /// The form for adding or changing a server of the servers page, while it is open.
    pub server_form: Option<crate::settings_machines::MachineForm>,
    /// What the pages of what agents are given hold.
    pub library: crate::settings_library::Library,
    /// The model servers declared on the server, and the form one is declared or changed with.
    pub models: crate::settings_models::ModelServers,
    /// The model slots and presets, and what the models page has open.
    pub slots: crate::settings_slots::ModelSlots,
    /// What the usage page shows: the days it covers and what each server reported.
    pub usage: crate::settings_usage::UsagePage,
    /// What each connected server said of phones, this machine's first.
    pub phones: Vec<crate::settings_phones::HostPhones>,
    /// The form a server's relay is set with, while it is open.
    pub phone_relay: Option<crate::settings_phones::RelayForm>,
}

/// The settings the window edits, held together so one setting can be copied from one set to another.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Kept {
    /// How the editor looks and behaves.
    pub(crate) editor: EditorSettings,
    /// What the window keeps of its own.
    pub(crate) window: WindowSettings,
    /// What the server of each machine keeps.
    pub(crate) machine: MachineSettings,
}

impl Kept {
    /// The settings as they come.
    pub(crate) fn defaults() -> Self {
        Self::default()
    }
}

impl WorkspaceState {
    /// The settings the window edits, as they stand.
    pub(crate) fn kept(&self) -> Kept {
        Kept {
            editor: self.editor.clone(),
            window: self.window.clone(),
            machine: self.machine.clone(),
        }
    }

    /// Puts `kept` back as the settings the window edits.
    pub(crate) fn put_back(&mut self, kept: Kept) {
        self.editor = kept.editor;
        self.window = kept.window;
        self.machine = kept.machine;
    }

    /// Puts `setting` to work once it changed: a setting the servers keep is sent to them, and the open files take what changed of their indentation.
    pub(crate) fn setting_changed(&mut self, setting: Setting) {
        if setting.keeper() == Keeper::Machine && self.machine_loaded {
            self.outbox.push(Outgoing::SaveMachineSettings(Box::new(
                self.machine.clone(),
            )));
        }
        match setting {
            Setting::TabSize
            | Setting::HardTabs
            | Setting::LanguageTabSize
            | Setting::LanguageIndent => self.apply_indentation(),
            Setting::Scrollback => self.apply_scrollback(),
            Setting::VimMode | Setting::VimClipboard | Setting::VimBindings => self.apply_vim(),
            Setting::Channel | Setting::CheckUpdates => {
                self.settings_page.release = None;
                if self.window.general.check_updates {
                    self.outbox.push(Outgoing::LatestRelease {
                        channel: self.window.general.channel,
                    });
                }
            }
            _ => {}
        }
    }

    /// Gives every setting written as text that has no box yet one holding its text, and every setting written as a list an empty box for its next line.
    pub(crate) fn fill_fields(&mut self) {
        for setting in Setting::ALL.into_iter().filter(|setting| setting.is_text()) {
            if !self.settings_page.fields.contains_key(&setting) {
                let text = setting.text(self);
                self.settings_page
                    .fields
                    .insert(setting, TextFieldState::new(text));
            }
        }
        for listed in crate::settings_catalog::LISTS {
            self.settings_page.list_adds.entry(listed).or_default();
        }
    }

    /// The state with the window's own settings `settings`, read from where they were kept.
    pub fn with_window_settings(mut self, settings: WindowSettings) -> Self {
        self.window = settings;
        self.window_loaded = true;
        self.apply_scrollback();
        self
    }

    /// The state with the settings the server on this machine keeps, as it sent them, put to work.
    pub fn with_machine_settings(mut self, settings: MachineSettings) -> Self {
        self.machine = settings;
        self.machine_loaded = true;
        self.settings_page
            .fields
            .retain(|setting, _| setting.keeper() != Keeper::Machine);
        self.fill_fields();
        if self.sessions.is_empty() {
            let default = self.machine.agents.default_agent.as_deref();
            if let Some(agent) = default.and_then(|id| self.agent_position(id)) {
                self.agent = agent;
            }
            self.keep_startable_agent();
        }
        self.apply_indentation();
        self
    }

    /// The state knowing the font families installed on this machine: `all` of them, and the `mono` ones among them.
    pub fn with_fonts(mut self, all: Vec<String>, mono: Vec<String>) -> Self {
        self.settings_page.fonts = all;
        self.settings_page.mono_fonts = mono;
        self
    }

    /// The state knowing what looking for a newer release on the channel followed found, kept only while updates are looked for.
    pub fn with_release(mut self, update: crate::update::Update) -> Self {
        self.settings_page.release = self.window.general.check_updates.then_some(update);
        self
    }

    /// Records what the embedded browser's install is doing, or has done, for the General page to say.
    pub fn set_browser_status(&mut self, status: Option<String>) {
        self.settings_page.browser = status;
    }

    /// Whether a newer release than the running build is out.
    pub fn update_available(&self) -> bool {
        matches!(
            self.settings_page.release,
            Some(crate::update::Update::Newer { .. })
        )
    }

    /// Whether an installed language or language server has a newer version than the machine has.
    pub fn language_update_available(&self) -> bool {
        self.extensions
            .iter()
            .any(|extension| extension.installed && extension.update.is_some())
    }

    /// The language whose settings the languages page shows, by id, when any is installed.
    pub(crate) fn settings_language(&self) -> Option<String> {
        let installed = || self.installed_languages().into_iter().map(|(id, _)| id);
        match &self.settings_page.language {
            Some(id) if installed().any(|held| held == *id) => Some(id.clone()),
            _ => installed().next(),
        }
    }

    /// The languages installed on the server on this machine, by id and name, in the order of their names.
    pub(crate) fn installed_languages(&self) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = crate::extensions::pickable(&self.extensions)
            .filter(|extension| extension.installed && extension.kind != "theme")
            .map(|extension| (extension.id.clone(), extension.name.clone()))
            .collect();
        found.sort_by_key(|(_, name)| name.to_lowercase());
        found
    }
}
