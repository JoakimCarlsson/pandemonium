//! The models page of the settings window: a line saying which model answers what, the main model, which is the `main` slot, the fusion roles, which are the `routine`, `review` and `fast` slots, and folded under Helpers the other job slots the harness asks a model for, such as `vision` for describing images, and the slots of the reader's own, each with its model, effort and backups; then the file a change is saved to, and the presets that set every slot at once.

use crate::areas::SettingsEvent;
use crate::button;
use crate::target::Target;
use crate::theme;
use crate::theme::Frame;
use crate::theme::{Radius, Role};
use pm_harness::{PresetInfo, SlotChange, SlotInfo, SlotScope, SlotSource};
use rustle::Modifier;
use rustle::TextFieldState;
use rustle::{Alignment, Arrangement, TextOverflow};
use rustle::{Icon, phosphor};

use crate::button::Variant;
use crate::input::Input;
use crate::parts::line;
use crate::settings_row::{PICKER_WIDTH, choices, picker, picker_list, picker_shown};
use crate::settings_rows::{BACKUP_CONTROLS, PICKS, PRESET_CONTROLS, SLOT_CONTROLS};
use crate::settings_servers::{boxed, folding_heading, heading_only, note, wrapped_note};
use crate::size::Size;
use crate::state::{Outgoing, WorkspaceState};
use crate::{Badge, Button};

/// What the provider list calls the any-provider assignments.
const ALL_PROVIDERS: &str = "All providers";

/// How wide the provider picker is, in logical pixels.
const PROVIDER_PICKER_WIDTH: f32 = 160.0;

/// How many controls each slot has in [`SLOT_CONTROLS`]: its model picker, its clear button, its backup picker, then one for each effort.
pub const SLOT_COLUMNS: usize = EFFORT_COLUMN + EFFORT_NAMES.len();

/// The column of a slot's model picker.
const MODEL_COLUMN: usize = 0;

/// The column of a slot's button that clears it.
const CLEAR_COLUMN: usize = 1;

/// The column of a slot's picker that adds a backup.
const BACKUP_COLUMN: usize = 2;

/// The column of a slot's first effort choice.
const EFFORT_COLUMN: usize = 3;

/// How much narrower than the page the boxes of a row are, in logical pixels: the row's padding and the outline around the rows.
const ROW_INSET: f32 = 26.0;

/// How many backups of a slot have controls.
pub const MOST_BACKUPS: usize = 16;

/// How many controls each backup has in [`BACKUP_CONTROLS`]: up, down and remove.
pub const BACKUP_COLUMNS: usize = 3;

/// How many controls each preset has in [`PRESET_CONTROLS`]: apply and delete.
pub const PRESET_COLUMNS: usize = 2;

/// The efforts a selector may end with, after a `:`, lowest first.
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The effort choices of a slot as they are shown: none, then each of [`EFFORTS`].
const EFFORT_NAMES: [&str; 6] = ["Auto", "Low", "Medium", "High", "X-high", "Max"];

/// The slot that is the conversation's own model, which leads.
pub(crate) const MAIN: &str = "main";

/// Which list of models is open on the page, for which row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotPicking {
    /// The model of the slot at this row.
    Model(usize),
    /// A backup to add to the slot at this row.
    Backup(usize),
    /// The provider whose assignments the page shows.
    Provider,
}

/// Whose assignments of the slots the page shows and edits.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum SlotView {
    /// The open session's provider, or the first one offered when no session is open.
    #[default]
    Auto,
    /// The any-provider assignments, used by every provider that has none of its own.
    Any,
    /// The assignments of the provider of this id, such as `codex`.
    Provider(String),
}

/// One slot as the page shows it for the provider viewed: that provider's assignment, or the any-provider one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SlotRow {
    /// The slot's name.
    pub name: String,
    /// The model selector the assignment sets; nothing when it sets none.
    pub model: Option<String>,
    /// The assignment's backups, in order.
    pub backups: Vec<String>,
    /// Where the model in use comes from, when the harness resolved the slot for the provider viewed.
    pub source: Option<SlotSource>,
    /// The model in use for the provider viewed, when the harness said what it is.
    pub resolved: Option<String>,
    /// What its model picker says when the assignment sets no model: the model recommended for it, or what applies instead.
    pub unset: String,
    /// The model the harness recommends for the slot, which clearing its own model returns it to; nothing when it recommends none.
    pub recommended: Option<String>,
}

/// What the models page keeps: the slots and presets as the harness told them, the slots added here and not saved yet, whether the helpers are open, where changes go, the list open, the boxes, and why the last change failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelSlots {
    /// Every slot, as the harness last told them.
    pub slots: Vec<SlotInfo>,
    /// Every preset, by name.
    pub presets: Vec<PresetInfo>,
    /// The slots the reader added on the models page and gave no model yet, which the harness does not keep until they are set; the models page lists them until then.
    pub plain: Vec<String>,
    /// The file changes are saved to.
    pub scope: SlotScope,
    /// Whose assignments are shown and edited.
    pub view: SlotView,
    /// The list of models open, while one is.
    pub picking: Option<SlotPicking>,
    /// The box a new slot is named in, on the models page.
    pub new_slot: TextFieldState,
    /// The box a new preset is named in.
    pub preset_name: TextFieldState,
    /// Why the slots could not be read or changed, when the last attempt failed.
    pub error: Option<String>,
    /// Whether the helpers, the slots other than the lead, are shown.
    pub helpers_open: bool,
    /// How current the slots held are, and which requests about them wait for an answer.
    pub watch: crate::slot_watch::SlotWatch,
}

impl ModelSlots {
    /// Every slot the page shows, the harness's, then the slots added here, as it stands for `provider`, or for any provider when it is nothing; `session` is the provider of the conversation the harness resolved the slots for, when one is open.
    pub fn rows(&self, provider: Option<&str>, session: Option<&str>) -> Vec<SlotRow> {
        let pending = |name: &String| SlotRow {
            name: name.clone(),
            unset: "Same as main".to_owned(),
            ..SlotRow::default()
        };
        self.slots
            .iter()
            .map(|slot| slot_row_of(slot, provider, session))
            .chain(self.plain.iter().map(pending))
            .collect()
    }
}

/// Whether the slot as the harness resolved it applies to the rows shown for `provider`, or for any provider when it is nothing, with the conversation of `session`'s provider open: for any provider, and for the conversation's provider; with no conversation open the slot is resolved for no provider, so a provider viewed reads its own entry.
fn resolved_here(provider: Option<&str>, session: Option<&str>) -> bool {
    provider.is_none() || provider == session
}

/// Where the model `slot` uses for `provider`, or for any provider when it is nothing, comes from and what that model is, with the conversation of `session`'s provider open: the provider's own entry when the harness resolved it, which it does with no conversation open too, else the slot as resolved for the conversation when that is the provider viewed; nothing when the harness did not say.
fn in_use(
    slot: &SlotInfo,
    provider: Option<&str>,
    session: Option<&str>,
) -> (Option<SlotSource>, Option<String>) {
    let entry =
        provider.and_then(|provider| slot.providers.iter().find(|held| held.provider == provider));
    if let Some(held) = entry
        && let Some(source) = held.source
    {
        return (Some(source), held.resolved.clone());
    }
    let told = slot.resolved.is_some() || slot.source == SlotSource::Main;
    if resolved_here(provider, session) && told {
        return (Some(slot.source), slot.resolved.clone());
    }
    (None, None)
}

/// What the picker of `slot` says when the assignment shown, for `provider` or for any provider when it is nothing, sets no model, given where the model in use comes from, `source`, and what it is, `resolved`: that fusion chooses it per message for a role it staffs from the pool unless the any-provider model pins it, else the recommended model, the any-provider model, the conversation's model when it is known, or main.
fn unset_of(
    slot: &SlotInfo,
    provider: Option<&str>,
    source: Option<SlotSource>,
    resolved: Option<&str>,
) -> String {
    let pinned_by_any = provider.and(slot.model.as_deref()).is_some();
    if crate::settings_fusion::staffed_from_pool(&slot.name) && !pinned_by_any {
        return crate::settings_fusion::FROM_POOL.to_owned();
    }
    if source == Some(SlotSource::Recommended)
        && let Some(resolved) = resolved
    {
        return split_effort(resolved).0.to_owned();
    }
    let main = resolved.filter(|_| source == Some(SlotSource::Main));
    match (provider.and(slot.model.as_deref()), main) {
        (Some(any), _) => format!("{ALL_PROVIDERS} ({})", split_effort(any).0),
        (None, Some(resolved)) if slot.name == MAIN => format!("Conversation's model ({resolved})"),
        (None, Some(resolved)) => format!("Same as main ({resolved})"),
        (None, None) => "Same as main".to_owned(),
    }
}

/// The row of `slot` for `provider`, or for any provider when it is nothing, with the conversation of `session`'s provider open.
fn slot_row_of(slot: &SlotInfo, provider: Option<&str>, session: Option<&str>) -> SlotRow {
    let (model, backups, recommended) = match provider {
        Some(provider) => slot
            .providers
            .iter()
            .find(|held| held.provider == provider)
            .map(|held| {
                (
                    held.model.clone(),
                    held.backups.clone(),
                    held.recommended.clone(),
                )
            })
            .unwrap_or_default(),
        None => (
            slot.model.clone(),
            slot.backups.clone(),
            slot.recommended.clone(),
        ),
    };
    let (source, resolved) = in_use(slot, provider, session);
    SlotRow {
        name: slot.name.clone(),
        source,
        unset: unset_of(slot, provider, source, resolved.as_deref()),
        resolved,
        recommended,
        model,
        backups,
    }
}

/// The model `selector` names and the effort it ends with, when it ends with one of [`EFFORTS`].
pub fn split_effort(selector: &str) -> (&str, Option<&str>) {
    match selector.rsplit_once(':') {
        Some((model, effort)) if EFFORTS.contains(&effort) => (model, Some(effort)),
        _ => (selector, None),
    }
}

/// The selector naming `model` with `effort` after it, when there is one.
pub fn with_effort(model: &str, effort: Option<&str>) -> String {
    match effort {
        Some(effort) => format!("{model}:{effort}"),
        None => model.to_owned(),
    }
}

/// Whether `name` can name a slot or a preset: letters, digits, `-` and `_`.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '-' || letter == '_')
}

/// Whether `id` names a box of the models page.
pub(crate) fn is_slot_field(id: Target) -> bool {
    id == Target::Settings(SettingsEvent::SlotNewName)
        || id == Target::Settings(SettingsEvent::PresetName)
}

impl WorkspaceState {
    /// The state with the slots and presets of `book`, as the harness holds them now; a slot added here that the harness now keeps is no longer held apart.
    pub fn with_model_slots(mut self, book: pm_harness::SlotBook) -> Self {
        let page = &mut self.settings_page.slots;
        let kept = |name: &String| !book.slots.iter().any(|slot| slot.name == *name);
        page.plain.retain(kept);
        page.slots = book.slots;
        page.presets = book.presets;
        page.error = None;
        self.slots_answered(true);
        self
    }

    /// The state after the slots could not be read or changed, saying why on the page.
    pub fn with_model_slots_failed(mut self, reason: String) -> Self {
        self.settings_page.slots.error = Some(reason);
        self.slots_answered(false);
        self
    }

    /// Asks for the slots and presets as they stand, through the open session's agent when there is one.
    pub(crate) fn ask_model_slots(&mut self) {
        let session = self.open_index();
        self.outbox.push(Outgoing::ModelSlots {
            session,
            change: None,
        });
        self.slots_asked(session, false);
    }

    /// Has the harness make `change`, through the open session's agent when there is one.
    pub(crate) fn change_slots(&mut self, change: SlotChange) {
        self.settings_page.slots.error = None;
        let session = self.open_index();
        self.outbox.push(Outgoing::ModelSlots {
            session,
            change: Some(change),
        });
        self.slots_asked(session, true);
    }

    /// The provider id of the agent at `index`: the harness provider a built-in agent runs on, or a declared server's own id.
    pub(crate) fn slot_provider_of(&self, index: usize) -> Option<String> {
        let entry = self.settings_servers.agents.get(index)?;
        Some(
            pm_harness::agents()
                .iter()
                .find(|agent| agent.id == entry.id)
                .map_or(entry.id.as_str(), |agent| agent.provider)
                .to_owned(),
        )
    }

    /// The agents whose models a slot can be given, signed in or declared servers, by position, with their provider ids and names.
    fn slot_agents(&self) -> Vec<(usize, String, String)> {
        self.offered_agents()
            .into_iter()
            .filter_map(|index| {
                let entry = self.settings_servers.agents.get(index)?;
                if !entry.server && !self.agent_ready(index) {
                    return None;
                }
                Some((index, self.slot_provider_of(index)?, entry.name.clone()))
            })
            .collect()
    }

    /// The providers the page's provider list offers, by id and name, each once, in the order the agents are listed.
    pub fn slot_providers(&self) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = Vec::new();
        for (_, provider, name) in self.slot_agents() {
            if !found.iter().any(|(held, _)| *held == provider) {
                found.push((provider, name));
            }
        }
        found
    }

    /// The provider of the open session's agent, which the harness resolved the slots for, when a session is open.
    fn session_provider(&self) -> Option<String> {
        self.open()
            .and_then(|session| self.slot_provider_of(session.agent))
    }

    /// The provider whose assignments the page shows, or nothing for the any-provider ones: the one picked, else the open session's, else the first offered.
    pub fn slot_provider(&self) -> Option<String> {
        match &self.settings_page.slots.view {
            SlotView::Any => None,
            SlotView::Provider(provider) => Some(provider.clone()),
            SlotView::Auto => self.session_provider().or_else(|| {
                self.slot_providers()
                    .into_iter()
                    .next()
                    .map(|(provider, _)| provider)
            }),
        }
    }

    /// The slots the models page lists, each with its place among [`WorkspaceState::slot_rows`]: the job slots, then the slots of the reader's own.
    pub fn model_rows(&self) -> Vec<(usize, SlotRow)> {
        self.slot_rows().into_iter().enumerate().collect()
    }

    /// Every slot the page shows, for the provider viewed.
    pub fn slot_rows(&self) -> Vec<SlotRow> {
        self.settings_page.slots.rows(
            self.slot_provider().as_deref(),
            self.session_provider().as_deref(),
        )
    }

    /// The choices of the provider list: all providers first, then each provider offered by name.
    fn provider_choices(&self) -> Vec<String> {
        std::iter::once(ALL_PROVIDERS.to_owned())
            .chain(self.slot_providers().into_iter().map(|(_, name)| name))
            .collect()
    }

    /// What the provider picker says: the name of the provider viewed, or all providers.
    fn provider_shown(&self) -> String {
        let viewed = self.slot_provider();
        viewed
            .as_ref()
            .and_then(|provider| {
                self.slot_providers()
                    .into_iter()
                    .find(|(held, _)| held == provider)
                    .map(|(_, name)| name)
                    .or_else(|| Some(provider.clone()))
            })
            .unwrap_or_else(|| ALL_PROVIDERS.to_owned())
    }

    /// The models a slot can be given for the provider viewed: those of its agents, or of every agent signed in and every declared server when all providers are viewed, as `provider/model`, each once.
    pub fn slot_model_choices(&self) -> Vec<String> {
        self.model_choices(self.slot_provider().as_deref())
    }

    /// The name the page shows the provider of id `provider` by: the name of its agent when one is offered, else the id with its first letter capitalised.
    pub fn provider_name(&self, provider: &str) -> String {
        self.slot_providers()
            .into_iter()
            .find(|(held, _)| held == provider)
            .map(|(_, name)| name)
            .unwrap_or_else(|| {
                let mut letters = provider.chars();
                letters.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(letters).collect()
                })
            })
    }

    /// The models of the agents of `viewed`, or of every agent signed in and every declared server when it is nothing, as `provider/model`, each once.
    pub(crate) fn model_choices(&self, viewed: Option<&str>) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for (index, provider, _) in self.slot_agents() {
            if viewed.is_some_and(|viewed| viewed != provider) {
                continue;
            }
            let models = self
                .agent_settings
                .get(index)
                .and_then(|settings| settings.iter().find(|setting| setting.category == "model"))
                .map(|setting| setting.picks.as_slice())
                .unwrap_or_default();
            for pick in models.iter().filter(|pick| !pick.value.starts_with('@')) {
                let selector = format!("{provider}/{}", pick.value);
                if !found.contains(&selector) {
                    found.push(selector);
                }
            }
        }
        found
    }

    /// Carries out pressing `id` on the models page, and says whether it was something of it.
    pub(crate) fn slots_pressed(&mut self, id: Target) -> bool {
        if let Some(picking) = self.settings_page.slots.picking {
            let row = if id == Target::Settings(SettingsEvent::SettingsPickFirst) {
                Some(0)
            } else {
                PICKS.index_of(id)
            };
            if let Some(row) = row {
                if picking == SlotPicking::Provider {
                    self.pick_slot_provider(row);
                } else {
                    self.pick_slot_model(picking, row);
                }
                return true;
            }
        }
        if id == Target::Settings(SettingsEvent::HelpersToggle) {
            let page = &mut self.settings_page.slots;
            page.helpers_open = !page.helpers_open;
            return true;
        }
        match id {
            Target::Settings(SettingsEvent::SlotsScopeUser) => {
                self.settings_page.slots.scope = SlotScope::User
            }
            Target::Settings(SettingsEvent::SlotsScopeProject) => {
                self.settings_page.slots.scope = SlotScope::Project
            }
            Target::Settings(SettingsEvent::SlotsProvider) => {
                self.toggle_list(SlotPicking::Provider)
            }
            Target::Settings(SettingsEvent::SlotAdd) => self.add_slot(),
            Target::Settings(SettingsEvent::PresetSave) => self.save_preset(),
            _ if let Some((row, column)) = SLOT_CONTROLS.cell_of(id, SLOT_COLUMNS) => {
                self.slot_control(row, column);
            }
            _ if let Some((cell, column)) = BACKUP_CONTROLS.cell_of(id, BACKUP_COLUMNS) => {
                self.backup_control(cell / MOST_BACKUPS, cell % MOST_BACKUPS, column);
            }
            _ if let Some((row, column)) = PRESET_CONTROLS.cell_of(id, PRESET_COLUMNS) => {
                self.preset_control(row, column);
            }
            _ => return false,
        }
        true
    }

    /// Carries out the control in `column` of the slot at `row`.
    fn slot_control(&mut self, row: usize, column: usize) {
        let Some(slot) = self.slot_rows().get(row).cloned() else {
            return;
        };
        let scope = self.settings_page.slots.scope;
        match column {
            MODEL_COLUMN => self.toggle_list(SlotPicking::Model(row)),
            BACKUP_COLUMN => self.toggle_list(SlotPicking::Backup(row)),
            CLEAR_COLUMN => {
                if clearing(&slot) == Clearing::Environment {
                    return;
                }
                let scope = set_in(&slot).unwrap_or(scope);
                let page = &mut self.settings_page.slots;
                page.plain.retain(|name| *name != slot.name);
                if page.slots.iter().any(|held| held.name == slot.name) {
                    let provider = self.slot_provider();
                    self.change_slots(SlotChange::Clear {
                        name: slot.name,
                        scope,
                        provider,
                    });
                }
            }
            effort if (EFFORT_COLUMN..SLOT_COLUMNS).contains(&effort) => {
                let Some(model) = slot.model.as_deref() else {
                    return;
                };
                let effort = effort - EFFORT_COLUMN;
                let (bare, _) = split_effort(model);
                let chosen = effort
                    .checked_sub(1)
                    .and_then(|place| EFFORTS.get(place))
                    .copied();
                self.set_slot(&slot, Some(with_effort(bare, chosen)), slot.backups.clone());
            }
            _ => {}
        }
    }

    /// Carries out the control in `column` of the backup at `place` of the slot at `row`: moves it up or down, or removes it.
    fn backup_control(&mut self, row: usize, place: usize, column: usize) {
        let Some(slot) = self.slot_rows().get(row).cloned() else {
            return;
        };
        if place >= slot.backups.len() {
            return;
        }
        let mut backups = slot.backups.clone();
        match column {
            0 if place > 0 => backups.swap(place, place - 1),
            1 if place + 1 < backups.len() => backups.swap(place, place + 1),
            2 => {
                backups.remove(place);
            }
            _ => return,
        }
        self.set_slot(&slot, slot.model.clone(), backups);
    }

    /// Carries out the control in `column` of the preset at `row`: applies it to the file changes go to, or deletes it.
    fn preset_control(&mut self, row: usize, column: usize) {
        let Some(name) = self
            .settings_page
            .slots
            .presets
            .get(row)
            .map(|preset| preset.name.clone())
        else {
            return;
        };
        let change = if column == 0 {
            SlotChange::ApplyPreset {
                name,
                scope: self.settings_page.slots.scope,
            }
        } else {
            SlotChange::DeletePreset { name }
        };
        self.change_slots(change);
    }

    /// Takes the model at `row` of the open list, as narrowed, for what `picking` is: the slot's model, keeping its effort, or a backup added after the others.
    fn pick_slot_model(&mut self, picking: SlotPicking, row: usize) {
        let (SlotPicking::Model(index) | SlotPicking::Backup(index)) = picking else {
            return;
        };
        let options = self.slot_model_choices();
        let place = self.close_list(&options, row);
        let Some(chosen) = place.and_then(|place| options.get(place)).cloned() else {
            return;
        };
        let Some(slot) = self.slot_rows().get(index).cloned() else {
            return;
        };
        match picking {
            SlotPicking::Model(_) => {
                let effort = slot
                    .model
                    .as_deref()
                    .and_then(|model| split_effort(model).1);
                self.set_slot(
                    &slot,
                    Some(with_effort(&chosen, effort)),
                    slot.backups.clone(),
                );
            }
            SlotPicking::Backup(_) => {
                let mut backups = slot.backups.clone();
                if !backups.contains(&chosen) {
                    backups.push(chosen);
                }
                self.set_slot(&slot, slot.model.clone(), backups);
            }
            SlotPicking::Provider => {}
        }
    }

    /// Shows the assignments of the provider at `row` of the provider list, as narrowed: all providers first, then each provider offered.
    fn pick_slot_provider(&mut self, row: usize) {
        let options = self.provider_choices();
        let Some(place) = self.close_list(&options, row) else {
            return;
        };
        self.settings_page.slots.view = match place.checked_sub(1) {
            None => SlotView::Any,
            Some(place) => match self.slot_providers().into_iter().nth(place) {
                Some((provider, _)) => SlotView::Provider(provider),
                None => return,
            },
        };
    }

    /// Opens the list `wanted` is, emptying the box that narrows lists, or closes it when it is the one open.
    pub(crate) fn toggle_list(&mut self, wanted: SlotPicking) {
        let page = &mut self.settings_page.slots;
        page.picking = (page.picking != Some(wanted)).then_some(wanted);
        self.settings_page.filter = TextFieldState::default();
    }

    /// Closes the open list of `options`, emptying the box that narrows it, and gives the place among them of the one at `row` of the list as it was narrowed.
    pub(crate) fn close_list(&mut self, options: &[String], row: usize) -> Option<usize> {
        let shown = picker_shown(options, &self.settings_page.filter);
        self.settings_page.slots.picking = None;
        self.settings_page.filter = TextFieldState::default();
        shown.get(row).copied()
    }

    /// Has the assignment of `slot` for the provider viewed set to `model` and `backups` in the file changes go to.
    fn set_slot(&mut self, slot: &SlotRow, model: Option<String>, backups: Vec<String>) {
        let scope = self.settings_page.slots.scope;
        let provider = self.slot_provider();
        self.change_slots(SlotChange::Set {
            name: slot.name.clone(),
            scope,
            model,
            backups,
            provider,
        });
    }

    /// The name written in `field` with the space around it taken off, when it can name a slot and no slot the pages show has it.
    fn new_name(&self, field: &TextFieldState) -> Option<String> {
        let name = field.text().trim().to_owned();
        (valid_name(&name) && !self.slot_rows().iter().any(|slot| slot.name == name))
            .then_some(name)
    }

    /// Adds the slot named in the box of the models page as a row to give a model, when the name is valid and not taken, and empties the box.
    fn add_slot(&mut self) {
        let Some(name) = self.new_name(&self.settings_page.slots.new_slot) else {
            return;
        };
        let page = &mut self.settings_page.slots;
        page.plain.push(name);
        page.new_slot = TextFieldState::default();
    }

    /// Saves the slots as they stand as the preset named in the box, when the name is valid, and empties the box.
    fn save_preset(&mut self) {
        let name = self
            .settings_page
            .slots
            .preset_name
            .text()
            .trim()
            .to_owned();
        if !valid_name(&name) {
            return;
        }
        self.settings_page.slots.preset_name = TextFieldState::default();
        self.change_slots(SlotChange::SavePreset { name, effort: None });
    }

    /// The box `id` of the page.
    pub(crate) fn slot_field(&self, id: Target) -> Option<&TextFieldState> {
        let page = &self.settings_page.slots;
        match id {
            Target::Settings(SettingsEvent::SlotNewName) => Some(&page.new_slot),
            Target::Settings(SettingsEvent::PresetName) => Some(&page.preset_name),
            _ => None,
        }
    }
}

/// What the page calls where a slot's model comes from.
/// What the tag of a slot calls where its model in use comes from.
pub fn source_name(source: SlotSource) -> &'static str {
    match source {
        SlotSource::Environment => "Environment",
        SlotSource::Project => "Project",
        SlotSource::User => "Yours",
        SlotSource::Recommended => "Recommended",
        SlotSource::Main => "Same as main",
    }
}

/// What taking a slot's own model out of its file does, as its row offers it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Clearing {
    /// It goes back to this model, the harness's recommendation.
    Reset(String),
    /// It is set by an environment variable, which the page cannot change.
    Environment,
    /// It goes back to what applies when it sets none.
    Clear,
    /// Its own model is the recommended one, so taking it out changes nothing and nothing is offered.
    Nothing,
}

/// What taking `slot`'s own model out of its file does: nothing the page can do while the environment sets it, nothing worth offering when its own model is the recommended one, back to the recommendation when it is another, else a plain clear.
pub fn clearing(slot: &SlotRow) -> Clearing {
    match (&slot.source, &slot.recommended) {
        (Some(SlotSource::Environment), _) => Clearing::Environment,
        (_, Some(recommended))
            if slot
                .model
                .as_deref()
                .is_some_and(|own| split_effort(own).0 != split_effort(recommended).0) =>
        {
            Clearing::Reset(recommended.clone())
        }
        (_, Some(recommended))
            if slot
                .model
                .as_deref()
                .is_some_and(|own| split_effort(own).0 == split_effort(recommended).0) =>
        {
            Clearing::Nothing
        }
        _ => Clearing::Clear,
    }
}

/// The file `slot`'s model is set in, which clearing it takes it out of; nothing when the harness did not say it comes from a file.
fn set_in(slot: &SlotRow) -> Option<SlotScope> {
    match slot.source {
        Some(SlotSource::Project) => Some(SlotScope::Project),
        Some(SlotSource::User) => Some(SlotScope::User),
        _ => None,
    }
}

/// What the model picker of `slot` says: its model without its effort, which its own choices show, or what applies when it sets none.
fn model_shown(slot: &SlotRow) -> String {
    match &slot.model {
        Some(model) => split_effort(model).0.to_owned(),
        None => slot.unset.clone(),
    }
}

/// Emits the list of models open under the slot at `row`, when the one open is for it as `kind` says.
#[track_caller]
fn open_list(state: &WorkspaceState, row: usize, kind: SlotPicking) {
    if state.settings_page.slots.picking != Some(kind) {
        return;
    }
    let options = state.slot_model_choices();
    let picked = match kind {
        SlotPicking::Model(_) => state.slot_rows().get(row).and_then(|slot| {
            let model = split_effort(slot.model.as_deref()?).0;
            options.iter().position(|option| option == model)
        }),
        SlotPicking::Backup(_) | SlotPicking::Provider => None,
    };
    if options.is_empty() {
        note("No signed-in agent or declared server of this provider has listed its models yet.");
        return;
    }
    open_picks(state, &options, picked);
}

/// Emits the open list of `options` under a row, `picked` marked, narrowed by the box of the settings window that narrows lists.
#[track_caller]
pub(crate) fn open_picks(state: &WorkspaceState, options: &[String], picked: Option<usize>) {
    let filter = Target::Settings(SettingsEvent::SettingsPickFilter);
    picker_list(options, picked, (&state.settings_page.filter, filter));
}

/// How wide the button that opens the list of backups to add is, in logical pixels.
const BACKUP_PICKER_WIDTH: f32 = 132.0;

/// Emits a small muted icon button showing `name` that answers to `id`, greyed out while `disabled`, when there is an `id`.
#[track_caller]
fn backup_button(name: Icon, id: Option<Target>, disabled: bool) {
    if let Some(id) = id {
        Button::icon(name, id)
            .tone(Role::Muted)
            .disabled(disabled)
            .build();
    }
}

/// Emits one backup of a slot as a chip: its place counted from one, `backup` itself, and the buttons `ids` names to move it up, move it down and remove it, the first greyed out when `first` and the second when `last`.
fn backup_chip(place: usize, backup: &str, ids: [Option<Target>; 3], first: bool, last: bool) {
    rustle::row_arranged(
        Modifier::new()
            .outlined(Radius::Md)
            .padding_each(theme::sp(2), 0.0, 0.0, 0.0),
        Arrangement::SpacedBy(theme::sp(0.5)),
        Alignment::Center,
        || {
            line(format!("{}", place + 1), 11, 1.4, Role::Subtle);
            rustle::basic_text(
                Modifier::new(),
                backup,
                theme::code(12, Role::Text),
                TextOverflow::Ellipsis,
            );
            backup_button(phosphor::ARROW_UP, ids[0], first);
            backup_button(phosphor::ARROW_DOWN, ids[1], last);
            backup_button(phosphor::X, ids[2], false);
        },
    );
}

/// Emits the backups of the slot at `row`, in order, side by side, each with buttons that move it up and down and remove it, then the picker that adds one.
fn backups_node(state: &WorkspaceState, row: usize, slot: &SlotRow) {
    let cell = |place: usize, column: usize| {
        let index = row.checked_mul(MOST_BACKUPS)?.checked_add(place)?;
        (place < MOST_BACKUPS)
            .then(|| BACKUP_CONTROLS.cell(index, column, BACKUP_COLUMNS))
            .flatten()
    };
    let last = slot.backups.len().saturating_sub(1);
    let open = state.settings_page.slots.picking == Some(SlotPicking::Backup(row));
    rustle::column_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::SpacedBy(theme::sp(1)),
        Alignment::Start,
        || {
            rustle::flow_row_with(
                Modifier::new(),
                rustle::FlowOptions::new(theme::sp(2), theme::sp(2))
                    .item_alignment(Alignment::Center),
                || {
                    line("Backups", 12, 1.4, Role::Muted);
                    for (place, backup) in slot.backups.iter().enumerate() {
                        backup_chip(
                            place,
                            backup,
                            [cell(place, 0), cell(place, 1), cell(place, 2)],
                            place == 0,
                            place == last,
                        );
                    }
                    if let Some(id) = SLOT_CONTROLS.cell(row, BACKUP_COLUMN, SLOT_COLUMNS) {
                        picker("Add backup", BACKUP_PICKER_WIDTH, id, open);
                    }
                },
            );
            open_list(state, row, SlotPicking::Backup(row));
        },
    );
}

/// Emits the button of the slot at `row` when it applies: one that resets it to its recommendation or clears it, or a note in its place while the environment sets it.
pub(crate) fn slot_actions(state: &WorkspaceState, row: usize, slot: &SlotRow) {
    let id = |column: usize| SLOT_CONTROLS.cell(row, column, SLOT_COLUMNS);
    let page = &state.settings_page.slots;
    let clear =
        (slot.model.is_some() || !slot.backups.is_empty() || page.plain.contains(&slot.name))
            .then(|| id(CLEAR_COLUMN))
            .flatten();
    rustle::row_arranged(
        Modifier::new(),
        Arrangement::SpacedBy(theme::sp(1)),
        Alignment::Center,
        || {
            let Some(button) = clear else {
                return;
            };
            match clearing(slot) {
                Clearing::Environment => line("Set by the environment", 12, 1.4, Role::Muted),
                Clearing::Reset(to) => {
                    button::small_button("Reset to recommended", button, Variant::Ghost)
                        .tooltip(format!("Back to {to}"))
                        .build();
                }
                Clearing::Clear => button::action("Clear", button, Variant::Ghost),
                Clearing::Nothing => {}
            }
        },
    );
}

/// Emits the controls of the slot at `row`, with `room` logical pixels across for its boxes: its model with its effort, the list of models while it is open, and its backups.
pub(crate) fn slot_controls(state: &WorkspaceState, row: usize, slot: &SlotRow, room: f32) {
    let id = |column: usize| SLOT_CONTROLS.cell(row, column, SLOT_COLUMNS);
    let open = state.settings_page.slots.picking == Some(SlotPicking::Model(row));
    let effort = slot.model.as_deref().map(|model| {
        split_effort(model)
            .1
            .and_then(|effort| EFFORTS.iter().position(|held| *held == effort))
            .map_or(0, |place| place + 1)
    });
    let width = (PICKER_WIDTH * 1.4).min(room);
    rustle::column_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Start,
        || {
            rustle::flow_row_with(
                Modifier::new(),
                rustle::FlowOptions::new(theme::sp(2), theme::sp(2))
                    .item_alignment(Alignment::Center),
                || {
                    if let Some(button) = id(MODEL_COLUMN) {
                        picker(&model_shown(slot), width, button, open);
                    }
                    if let Some(picked) = effort {
                        choices(&EFFORT_NAMES, picked, |option| id(EFFORT_COLUMN + option));
                    }
                },
            );
            open_list(state, row, SlotPicking::Model(row));
            backups_node(state, row, slot);
        },
    );
}

/// Emits the row of the slot at `row` on the models page, `room` logical pixels across: its name, where its model comes from and what it is for, its clear button, then its controls.
#[track_caller]
pub(crate) fn slot_row(state: &WorkspaceState, row: usize, slot: &SlotRow, room: f32) {
    rustle::column_arranged(
        Modifier::new().padding(theme::sp(3)),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Start,
        || {
            rustle::flow_row_with(
                Modifier::new().fill_max_width(),
                rustle::FlowOptions::new(theme::sp(2), theme::sp(2))
                    .item_alignment(Alignment::Center)
                    .arrangement(Arrangement::SpaceBetween),
                || {
                    rustle::row_arranged(
                        Modifier::new(),
                        Arrangement::SpacedBy(theme::sp(2)),
                        Alignment::Center,
                        || {
                            let role = crate::settings_fusion::fusion_role(&slot.name);
                            rustle::basic_text(
                                Modifier::new(),
                                role.map_or_else(
                                    || format!("@{}", slot.name),
                                    |role| role.0.to_owned(),
                                ),
                                theme::strong(13, Role::Text),
                                TextOverflow::Ellipsis,
                            );
                            if role.is_some() {
                                rustle::basic_text(
                                    Modifier::new(),
                                    format!("@{}", slot.name),
                                    theme::code(12, Role::Muted),
                                    TextOverflow::Ellipsis,
                                );
                            }
                            if let Some(source) = slot.source.filter(|source| {
                                (slot.name != MAIN || *source != SlotSource::Main)
                                    && !(*source == SlotSource::Recommended
                                        && crate::settings_fusion::staffed_from_pool(&slot.name))
                            }) {
                                Badge::new(source_name(source)).build();
                            }
                        },
                    );
                    slot_actions(state, row, slot);
                },
            );
            wrapped_note(role_note(slot), room - ROW_INSET);
            slot_controls(state, row, slot, room - ROW_INSET);
        },
    );
}

/// What the row of `slot` says it is for: what pinning its Fusion role does while its own model pins it, else the Fusion role's purpose, or the slot's.
fn role_note(slot: &SlotRow) -> &'static str {
    crate::settings_fusion::pinned_model(slot)
        .and_then(|_| crate::settings_fusion::pinned_note(&slot.name))
        .or_else(|| crate::settings_fusion::fusion_role(&slot.name).map(|role| role.1))
        .unwrap_or_else(|| pm_harness::slot_purpose(&slot.name))
}

/// What `preset` sets, in a line: each slot's model, and the effort.
fn preset_summary(preset: &PresetInfo) -> String {
    let mut parts: Vec<String> = preset
        .slots
        .iter()
        .map(|slot| {
            let mut said = match &slot.model {
                Some(model) => format!("@{} {model}", slot.name),
                None => format!("@{} same as main", slot.name),
            };
            for held in &slot.providers {
                if let Some(model) = &held.model {
                    said.push_str(&format!(", {} {model}", held.provider));
                }
            }
            said
        })
        .collect();
    if let Some(effort) = &preset.effort {
        parts.push(format!("effort {effort}"));
    }
    if parts.is_empty() {
        "Sets no slot".to_owned()
    } else {
        parts.join(" · ")
    }
}

/// Emits the row of the preset at `row`: its name and what it sets, with its apply and delete buttons.
fn preset_row(row: usize, preset: &PresetInfo) {
    let id = |column: usize| PRESET_CONTROLS.cell(row, column, PRESET_COLUMNS);
    rustle::row_arranged(
        Modifier::new().padding(theme::sp(3)),
        Arrangement::SpacedBy(theme::sp(3)),
        Alignment::Center,
        || {
            rustle::column_arranged(
                Modifier::new().weight(1.0),
                Arrangement::SpacedBy(theme::sp(0.5)),
                Alignment::Start,
                || {
                    rustle::basic_text(
                        Modifier::new(),
                        preset.name.clone(),
                        theme::strong(13, Role::Text),
                        TextOverflow::Ellipsis,
                    );
                    rustle::basic_text(
                        Modifier::new(),
                        preset_summary(preset),
                        theme::line(12, Role::Muted),
                        TextOverflow::Ellipsis,
                    );
                },
            );
            rustle::row_arranged(
                Modifier::new(),
                Arrangement::SpacedBy(theme::sp(1)),
                Alignment::Center,
                || {
                    if let Some(button) = id(0) {
                        button::action("Apply", button, Variant::Outline);
                    }
                    if let Some(button) = id(1) {
                        button::action("Delete", button, Variant::Ghost);
                    }
                },
            );
        },
    );
}

/// Emits a box and the button beside it that hands in what is written in it.
#[track_caller]
pub(crate) fn entry(field: &TextFieldState, id: Target, placeholder: &str, button: (&str, Target)) {
    rustle::row_arranged(
        Modifier::new(),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Center,
        || {
            Input::new(field, id)
                .size(Size::Sm)
                .placeholder(placeholder)
                .submits(button.1)
                .modifier(Modifier::new().weight(1.0))
                .build();
            button::small_button(button.0, button.1, Variant::Outline)
                .disabled(!valid_name(field.text().trim()))
                .build();
        },
    );
}

/// What the page says about itself under its heading.
pub(crate) const SUMMARY: &str = "Which model answers your requests, the model Fusion plans with and the models that pin its roles, and the models asked for other jobs.";

/// What the helpers say about themselves once opened.
const HELPERS_NOTE: &str = "The models asked for other jobs, for each provider: a provider's slot left unset uses the one set for all providers, else the lead's model. Name a slot as @name wherever a model is named, such as @fast in an agent definition.";

/// Emits the choice of the file changes are saved to, after what it chooses.
#[track_caller]
pub(crate) fn scope_choice(state: &WorkspaceState) {
    let picked = usize::from(state.settings_page.slots.scope == SlotScope::Project);
    rustle::row_arranged(
        Modifier::new(),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Center,
        || {
            line("Save changes to", 12, 1.4, Role::Muted);
            choices(&["User", "Project"], picked, |option| {
                [
                    Target::Settings(SettingsEvent::SlotsScopeUser),
                    Target::Settings(SettingsEvent::SlotsScopeProject),
                ]
                .get(option)
                .copied()
            });
        },
    );
}

/// Emits the picker of the provider whose assignments are shown, after what it picks, then the list of providers while it is open.
#[track_caller]
pub(crate) fn provider_choice(state: &WorkspaceState) {
    let open = state.settings_page.slots.picking == Some(SlotPicking::Provider);
    rustle::flow_row_with(
        Modifier::new(),
        rustle::FlowOptions::new(theme::sp(2), theme::sp(2)).item_alignment(Alignment::Center),
        || {
            line("Settings for conversations on", 12, 1.4, Role::Muted);
            let id = Target::Settings(SettingsEvent::SlotsProvider);
            picker(&state.provider_shown(), PROVIDER_PICKER_WIDTH, id, open);
        },
    );
    if open {
        let picked = match state.slot_provider() {
            None => Some(0),
            Some(viewed) => state
                .slot_providers()
                .iter()
                .position(|(held, _)| *held == viewed)
                .map(|place| place + 1),
        };
        open_picks(state, &state.provider_choices(), picked);
    }
}

/// Emits the line saying why the slots could not be read or changed, in no more than `room` logical pixels across, when the last attempt failed.
#[track_caller]
pub(crate) fn error_note(state: &WorkspaceState, room: f32) {
    if let Some(reason) = state.settings_page.slots.error.as_deref() {
        wrapped_note(&format!("Could not change the slots: {reason}"), room);
    }
}

/// Emits the body of the models page, `room` logical pixels across, after what `page` emits, into the box the caller holds it in: which model answers what, the provider and where changes go, the slots fusion gives roles to, the helpers folded until opened with the box that adds a slot, and the presets.
#[track_caller]
pub(crate) fn body(state: &WorkspaceState, page: impl FnOnce(), room: f32) {
    use crate::settings_fusion::{FUSION_SLOTS, fusion_section, summary_line};
    let slots = &state.settings_page.slots;
    let rows = state.model_rows();
    let row_of = |name: &str| rows.iter().find(|(_, slot)| slot.name == name);
    let roles: Vec<_> = FUSION_SLOTS
        .iter()
        .filter_map(|name| row_of(name))
        .collect();
    let helpers: Vec<_> = rows
        .iter()
        .filter(|(_, slot)| slot.name != MAIN && !FUSION_SLOTS.contains(&slot.name.as_str()))
        .collect();
    page();
    summary_line(state, room);
    rustle::flow_row_with(
        Modifier::new().fill_max_width(),
        rustle::FlowOptions::new(theme::sp(2), theme::sp(2))
            .item_alignment(Alignment::Center)
            .arrangement(Arrangement::SpaceBetween),
        || {
            provider_choice(state);
            scope_choice(state);
        },
    );
    error_note(state, room);
    if rows.is_empty() {
        note("The agent has not told its slots yet.");
    }
    fusion_section(state, &roles, room);
    folding_heading(
        "Helpers",
        helpers.len(),
        slots.helpers_open,
        Target::Settings(SettingsEvent::HelpersToggle),
    );
    if slots.helpers_open {
        wrapped_note(HELPERS_NOTE, room);
        if !helpers.is_empty() {
            boxed(|| {
                for (row, slot) in helpers.iter() {
                    rustle::key(*row, || slot_row(state, *row, slot, room));
                }
            });
        }
        entry(
            &slots.new_slot,
            Target::Settings(SettingsEvent::SlotNewName),
            "Add a slot of your own, e.g. docs",
            ("Add Slot", Target::Settings(SettingsEvent::SlotAdd)),
        );
    }
    heading_only("Presets", slots.presets.len());
    if slots.presets.is_empty() {
        note("No presets are saved.");
    } else {
        boxed(|| {
            for (row, preset) in slots.presets.iter().enumerate() {
                preset_row(row, preset);
            }
        });
    }
    entry(
        &slots.preset_name,
        Target::Settings(SettingsEvent::PresetName),
        "Name the slots as they stand, e.g. cheap",
        ("Save Preset", Target::Settings(SettingsEvent::PresetSave)),
    );
}

/// How many slots set a model of their own, in words, for the page's card on the Agents overview.
pub(crate) fn count(state: &WorkspaceState) -> String {
    let set = state
        .settings_page
        .slots
        .slots
        .iter()
        .filter(|slot| !slot.inherited)
        .count();
    format!("{set} set")
}

#[cfg(test)]
/// Tests for the models page: setting and clearing a slot, its effort and backups, what each provider uses, slots of the reader's own, and presets.
mod tests {
    use super::*;
    use crate::settings::Section;

    /// A slot as the harness tells it: set to `model` from the user's file, or left to main when there is none.
    fn slot(name: &str, model: Option<&str>) -> SlotInfo {
        SlotInfo {
            name: name.to_owned(),
            model: model.map(str::to_owned),
            backups: Vec::new(),
            resolved: Some(model.unwrap_or("claude-opus-4-5").to_owned()),
            source: if model.is_some() {
                SlotSource::User
            } else {
                SlotSource::Main
            },
            inherited: model.is_none(),
            recommended: None,
            providers: Vec::new(),
        }
    }

    /// The state with the settings window open on the models page, holding a set `fast` slot with two backups, an inheriting `vision` slot, and one preset, with nothing waiting to be sent.
    fn open() -> WorkspaceState {
        let mut fast = slot("fast", Some("claude/haiku:low"));
        fast.backups = vec!["openai/gpt-5-mini".to_owned(), "ollama/llama3".to_owned()];
        let book = pm_harness::SlotBook {
            slots: vec![slot("main", None), fast, slot("vision", None)],
            presets: vec![PresetInfo {
                name: "cheap".to_owned(),
                slots: Vec::new(),
                effort: Some("low".to_owned()),
            }],
        };
        let mut state = WorkspaceState::new(&[])
            .with_settings()
            .settings_pressed(Section::ModelSlots.id())
            .with_model_slots(book);
        state.take_outbox();
        state
    }

    /// The one change sent since the last look, failing when there is none or more than one.
    fn sent(state: &mut WorkspaceState) -> SlotChange {
        let sent = state.take_outbox();
        let changes: Vec<SlotChange> = sent
            .into_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::ModelSlots {
                    change: Some(change),
                    ..
                } => Some(change),
                _ => None,
            })
            .collect();
        assert_eq!(changes.len(), 1, "{changes:?}");
        changes.into_iter().next().unwrap()
    }

    /// Opening the page asks for the slots.
    #[test]
    fn opening_the_page_asks_for_the_slots() {
        let mut state = WorkspaceState::new(&[]).with_settings();
        state.take_outbox();
        let mut state = state.settings_pressed(Section::ModelSlots.id());
        assert!(
            state
                .take_outbox()
                .iter()
                .any(|outgoing| matches!(outgoing, Outgoing::ModelSlots { change: None, .. }))
        );
    }

    /// Picking an effort keeps the slot's model and backups and saves to the scope chosen.
    #[test]
    fn an_effort_is_set_on_the_model() {
        let mut state = open()
            .settings_pressed(Target::Settings(SettingsEvent::SlotsScopeProject))
            .settings_pressed(
                SLOT_CONTROLS
                    .cell(1, EFFORT_COLUMN + 3, SLOT_COLUMNS)
                    .unwrap(),
            );
        assert_eq!(
            sent(&mut state),
            SlotChange::Set {
                name: "fast".to_owned(),
                scope: SlotScope::Project,
                model: Some("claude/haiku:high".to_owned()),
                backups: vec!["openai/gpt-5-mini".to_owned(), "ollama/llama3".to_owned()],
                provider: None,
            }
        );
    }

    /// Clearing a slot takes it out of the file chosen, so it inherits again.
    #[test]
    fn clearing_a_slot_inherits_again() {
        let mut state =
            open().settings_pressed(SLOT_CONTROLS.cell(1, CLEAR_COLUMN, SLOT_COLUMNS).unwrap());
        assert_eq!(
            sent(&mut state),
            SlotChange::Clear {
                name: "fast".to_owned(),
                scope: SlotScope::User,
                provider: None,
            }
        );
    }

    /// A slot as the harness tells it with `resolved` coming from `source`, and `model` set in a file when it is one.
    fn told(name: &str, model: Option<&str>, resolved: &str, source: SlotSource) -> SlotInfo {
        SlotInfo {
            name: name.to_owned(),
            model: model.map(str::to_owned),
            backups: Vec::new(),
            resolved: Some(resolved.to_owned()),
            source,
            inherited: source == SlotSource::Main,
            recommended: None,
            providers: Vec::new(),
        }
    }

    /// A slot as the harness tells it before any conversation is open: resolved for no provider, so left to main, with Claude's entry setting `model` and saying a Claude conversation uses `resolved` from `source`, recommending `recommended`.
    fn unopened(
        name: &str,
        model: Option<&str>,
        resolved: Option<&str>,
        source: SlotSource,
        recommended: Option<&str>,
    ) -> SlotInfo {
        SlotInfo {
            name: name.to_owned(),
            model: None,
            backups: Vec::new(),
            resolved: None,
            source: SlotSource::Main,
            inherited: true,
            recommended: None,
            providers: vec![pm_harness::SlotProvider {
                provider: "claude".to_owned(),
                model: model.map(str::to_owned),
                backups: Vec::new(),
                resolved: resolved.map(str::to_owned),
                source: Some(source),
                recommended: recommended.map(str::to_owned),
            }],
        }
    }

    /// With no conversation open and Claude viewed, as the installed app showed it: the drafts and the judge are tagged Recommended and their pickers say Fusion chooses them per message from the pool, the planner the user set for Claude is tagged Yours with its model and a reset to the recommendation, and only a slot that truly falls to main reads Same as main.
    #[test]
    fn rows_show_what_the_provider_viewed_uses_with_no_conversation_open() {
        let routine = slot_row_of(
            &unopened(
                "routine",
                None,
                Some("claude/claude-sonnet-5-5"),
                SlotSource::Recommended,
                Some("claude/claude-sonnet-5-5"),
            ),
            Some("claude"),
            None,
        );
        assert_eq!(routine.source, Some(SlotSource::Recommended));
        assert_eq!(model_shown(&routine), "Chosen per message from the pool");
        assert_eq!(clearing(&routine), Clearing::Clear);
        for judge in ["codex/gpt-6.2-sol", "claude/claude-opus-5-5"] {
            let review = slot_row_of(
                &unopened(
                    "review",
                    None,
                    Some(judge),
                    SlotSource::Recommended,
                    Some(judge),
                ),
                Some("claude"),
                None,
            );
            assert_eq!(review.source, Some(SlotSource::Recommended));
            assert_eq!(model_shown(&review), "Chosen per message from the pool");
        }
        let fast = slot_row_of(
            &unopened(
                "fast",
                Some("claude/claude-haiku-5-5"),
                Some("claude/claude-haiku-5-5"),
                SlotSource::User,
                Some("claude/claude-haiku-5-5"),
            ),
            Some("claude"),
            None,
        );
        assert_eq!(fast.source, Some(SlotSource::User));
        assert_eq!(source_name(SlotSource::User), "Yours");
        assert_eq!(model_shown(&fast), "claude/claude-haiku-5-5");
        assert_eq!(clearing(&fast), Clearing::Nothing);
        let vision = slot_row_of(
            &unopened("vision", None, None, SlotSource::Main, None),
            Some("claude"),
            None,
        );
        assert_eq!(vision.source, Some(SlotSource::Main));
        assert_eq!(model_shown(&vision), "Same as main");
    }

    /// Each source is tagged by where the model in use comes from, and a recommended slot's picker shows the recommended model rather than main.
    #[test]
    fn rows_are_tagged_by_source() {
        assert_eq!(source_name(SlotSource::Recommended), "Recommended");
        assert_eq!(source_name(SlotSource::User), "Yours");
        assert_eq!(source_name(SlotSource::Project), "Project");
        assert_eq!(source_name(SlotSource::Environment), "Environment");
        assert_eq!(source_name(SlotSource::Main), "Same as main");
        let row = slot_row_of(
            &told(
                "fast",
                None,
                "claude/claude-haiku-5-5",
                SlotSource::Recommended,
            ),
            None,
            Some("claude"),
        );
        assert_eq!(row.source, Some(SlotSource::Recommended));
        assert_eq!(model_shown(&row), "claude/claude-haiku-5-5");
        let row = slot_row_of(
            &told("vision", None, "claude/claude-fable-5-2", SlotSource::Main),
            None,
            Some("claude"),
        );
        assert_eq!(row.source, Some(SlotSource::Main));
        assert_eq!(model_shown(&row), "Same as main (claude/claude-fable-5-2)");
    }

    /// A slot set in a file with a recommendation behind it offers to reset to that model and clears the file it is set in; one without keeps a plain clear, and one set by the environment cannot be cleared.
    #[test]
    fn an_overridden_slot_resets_to_the_recommendation() {
        let routine = SlotInfo {
            recommended: Some("claude/claude-haiku-5-5".to_owned()),
            ..told(
                "routine",
                Some("claude/claude-opus-5-5"),
                "claude/claude-opus-5-5",
                SlotSource::Project,
            )
        };
        let row = slot_row_of(&routine, None, Some("claude"));
        assert_eq!(row.source, Some(SlotSource::Project));
        assert_eq!(
            clearing(&row),
            Clearing::Reset("claude/claude-haiku-5-5".to_owned())
        );
        let vision = told("vision", Some("claude/x"), "claude/x", SlotSource::User);
        assert_eq!(
            clearing(&slot_row_of(&vision, None, Some("claude"))),
            Clearing::Clear
        );
        let docs = SlotInfo {
            recommended: Some("claude/y".to_owned()),
            ..told(
                "docs",
                Some("claude/x"),
                "claude/x",
                SlotSource::Environment,
            )
        };
        assert_eq!(
            clearing(&slot_row_of(&docs, None, Some("claude"))),
            Clearing::Environment
        );
        let mut state = open();
        state.settings_page.slots.slots.insert(0, routine);
        state.settings_page.slots.slots.insert(1, docs);
        let mut state =
            state.settings_pressed(SLOT_CONTROLS.cell(0, CLEAR_COLUMN, SLOT_COLUMNS).unwrap());
        assert_eq!(
            sent(&mut state),
            SlotChange::Clear {
                name: "routine".to_owned(),
                scope: SlotScope::Project,
                provider: None,
            }
        );
        let mut state =
            state.settings_pressed(SLOT_CONTROLS.cell(1, CLEAR_COLUMN, SLOT_COLUMNS).unwrap());
        assert!(state.take_outbox().is_empty());
    }

    /// A backup moves down, and another is removed, each keeping the slot's model.
    #[test]
    fn backups_are_reordered_and_removed() {
        let backup = |place: usize, column: usize| {
            BACKUP_CONTROLS
                .cell(MOST_BACKUPS + place, column, BACKUP_COLUMNS)
                .unwrap()
        };
        let mut state = open().settings_pressed(backup(0, 1));
        let SlotChange::Set { backups, model, .. } = sent(&mut state) else {
            panic!("the slot was not set");
        };
        assert_eq!(backups, ["ollama/llama3", "openai/gpt-5-mini"]);
        assert_eq!(model.as_deref(), Some("claude/haiku:low"));
        let mut state = state.settings_pressed(backup(0, 2));
        let SlotChange::Set { backups, .. } = sent(&mut state) else {
            panic!("the slot was not set");
        };
        assert_eq!(backups, ["ollama/llama3"]);
        let mut state = state.settings_pressed(backup(0, 0));
        assert!(state.take_outbox().is_empty());
    }

    /// A declared server of id `id` at a local address.
    fn server(id: &str) -> pm_harness::ModelServer {
        pm_harness::ModelServer {
            id: id.to_owned(),
            label: None,
            base_url: "http://localhost:8000/v1".to_owned(),
            wire: pm_harness::ServerWire::ChatCompletions,
            api_key_env: Vec::new(),
            api_key: None,
            has_api_key: false,
            headers: Vec::new(),
            default_model: None,
            models: Vec::new(),
            replay_reasoning: false,
        }
    }

    /// `state` with a declared server for each of `servers`, by id, each listing its one model, and nothing waiting to be sent.
    fn with_servers(state: WorkspaceState, servers: &[(&str, &str)]) -> WorkspaceState {
        let mut state =
            state.with_model_servers(servers.iter().map(|(id, _)| server(id)).collect());
        for (id, model) in servers {
            let place = state.agent_position(id).unwrap();
            state = state.with_discovery(
                place,
                pm_harness::Discovery {
                    settings: vec![pm_harness::Setting {
                        id: "model".to_owned(),
                        category: "model".to_owned(),
                        name: "Model".to_owned(),
                        current: (*model).to_owned(),
                        picks: vec![pm_harness::Pick {
                            value: (*model).to_owned(),
                            name: (*model).to_owned(),
                            description: String::new(),
                        }],
                    }],
                    commands: Vec::new(),
                },
            );
        }
        state.take_outbox();
        state
    }

    /// `state` with a declared server, `gateway`, that lists the model `qwen3-coder`, and nothing waiting to be sent.
    fn with_server_models(state: WorkspaceState) -> WorkspaceState {
        with_servers(state, &[("gateway", "qwen3-coder")])
    }

    /// `state` with the provider at `place` of the provider list picked: 0 for all providers, then each provider offered.
    fn viewing(state: WorkspaceState, place: usize) -> WorkspaceState {
        let state = state.settings_pressed(Target::Settings(SettingsEvent::SlotsProvider));
        assert_eq!(
            state.settings_page.slots.picking,
            Some(SlotPicking::Provider)
        );
        state.settings_pressed(PICKS.at(place))
    }

    /// A backup is added from the list of models, which lists the models of the agents ready, after the others.
    #[test]
    fn a_backup_is_added_from_the_list() {
        let state = viewing(with_server_models(open()), 0);
        assert_eq!(state.settings_page.slots.view, SlotView::Any);
        let state =
            state.settings_pressed(SLOT_CONTROLS.cell(1, BACKUP_COLUMN, SLOT_COLUMNS).unwrap());
        assert_eq!(
            state.settings_page.slots.picking,
            Some(SlotPicking::Backup(1))
        );
        let mut state = state.settings_pressed(PICKS.at(0));
        let SlotChange::Set { backups, .. } = sent(&mut state) else {
            panic!("the slot was not set");
        };
        assert_eq!(
            backups,
            ["openai/gpt-5-mini", "ollama/llama3", "gateway/qwen3-coder"]
        );
        assert_eq!(state.settings_page.slots.picking, None);
    }

    /// A slot of the reader's own shows until it is set, and a name that is not valid or taken is refused.
    #[test]
    fn a_slot_of_ones_own_is_added() {
        let state = open().typed(Target::Settings(SettingsEvent::SlotNewName), "docs");
        let state = state.settings_pressed(Target::Settings(SettingsEvent::SlotAdd));
        let added = state.model_rows().pop().unwrap().1;
        assert_eq!(added.name, "docs");
        let state = state
            .typed(Target::Settings(SettingsEvent::SlotNewName), "fast")
            .settings_pressed(Target::Settings(SettingsEvent::SlotAdd));
        assert_eq!(state.slot_rows().len(), 4);
        let mut book = pm_harness::SlotBook {
            slots: state.settings_page.slots.slots.clone(),
            presets: Vec::new(),
        };
        book.slots.push(slot("docs", Some("claude/sonnet")));
        let state = state.with_model_slots(book);
        assert!(state.settings_page.slots.plain.is_empty());
        assert_eq!(state.slot_rows().len(), 4);
    }

    /// Presets are saved under the name written, applied to the file chosen and deleted.
    #[test]
    fn presets_are_saved_applied_and_deleted() {
        let mut state = open()
            .typed(Target::Settings(SettingsEvent::PresetName), "night")
            .settings_pressed(Target::Settings(SettingsEvent::PresetSave));
        assert_eq!(
            sent(&mut state),
            SlotChange::SavePreset {
                name: "night".to_owned(),
                effort: None,
            }
        );
        let mut state = state
            .settings_pressed(Target::Settings(SettingsEvent::SlotsScopeProject))
            .settings_pressed(PRESET_CONTROLS.cell(0, 0, PRESET_COLUMNS).unwrap());
        assert_eq!(
            sent(&mut state),
            SlotChange::ApplyPreset {
                name: "cheap".to_owned(),
                scope: SlotScope::Project,
            }
        );
        let mut state = state.settings_pressed(PRESET_CONTROLS.cell(0, 1, PRESET_COLUMNS).unwrap());
        assert_eq!(
            sent(&mut state),
            SlotChange::DeletePreset {
                name: "cheap".to_owned()
            }
        );
    }

    /// A failure is shown on the page until the slots are told again.
    #[test]
    fn a_failure_is_shown_until_the_slots_come() {
        let state = open().with_model_slots_failed("no trusted project".to_owned());
        assert_eq!(
            state.settings_page.slots.error.as_deref(),
            Some("no trusted project")
        );
        let state = state.with_model_slots(pm_harness::SlotBook::default());
        assert!(state.settings_page.slots.error.is_none());
    }

    /// A slot set to the very model recommended for it offers a plain clear, not a reset to the same model.
    #[test]
    fn the_recommended_model_chosen_offers_no_reset() {
        let mut row = slot_row_of(&slot("fast", Some("claude/claude-haiku-5-5")), None, None);
        row.recommended = Some("claude/claude-haiku-5-5".to_owned());
        assert_eq!(clearing(&row), Clearing::Nothing);
        row.model = Some("claude/claude-haiku-5-5:low".to_owned());
        assert_eq!(clearing(&row), Clearing::Nothing);
        row.model = Some("claude/claude-sonnet-5-5".to_owned());
        assert_eq!(
            clearing(&row),
            Clearing::Reset("claude/claude-haiku-5-5".to_owned())
        );
    }

    /// A selector's effort is read only when it is one, so an id with a colon stays whole.
    #[test]
    fn efforts_are_split_off_selectors() {
        assert_eq!(
            split_effort("claude/haiku:low"),
            ("claude/haiku", Some("low"))
        );
        assert_eq!(split_effort("ollama/llama3:8b"), ("ollama/llama3:8b", None));
        assert_eq!(with_effort("a", Some("max")), "a:max");
    }

    /// The page shows the first provider offered while no session is open; switching providers shows and edits that provider's assignments, lists only its models, says what applies instead when it sets none, and all providers edits the any-provider assignment.
    #[test]
    fn switching_providers_shows_their_assignments() {
        let mut state = open();
        let fast = &mut state.settings_page.slots.slots[1];
        fast.providers = vec![
            pm_harness::SlotProvider {
                provider: "gateway".to_owned(),
                model: Some("gateway/qwen3-coder:high".to_owned()),
                backups: vec!["gateway/qwen3-small".to_owned()],
                resolved: None,
                source: None,
                recommended: None,
            },
            pm_harness::SlotProvider {
                provider: "box".to_owned(),
                model: None,
                backups: Vec::new(),
                resolved: None,
                source: None,
                recommended: None,
            },
        ];
        let state = with_servers(state, &[("gateway", "qwen3-coder"), ("box", "llama3")]);
        assert_eq!(state.settings_page.slots.view, SlotView::Auto);
        assert_eq!(state.slot_provider().as_deref(), Some("gateway"));
        let rows = state.slot_rows();
        assert_eq!(rows[1].model.as_deref(), Some("gateway/qwen3-coder:high"));
        assert_eq!(rows[1].backups, ["gateway/qwen3-small"]);
        assert_eq!(rows[2].unset, "Same as main");
        assert_eq!(state.slot_model_choices(), ["gateway/qwen3-coder"]);

        let state = viewing(state, 2);
        assert_eq!(
            state.settings_page.slots.view,
            SlotView::Provider("box".to_owned())
        );
        assert_eq!(state.provider_shown(), "box");
        let rows = state.slot_rows();
        assert_eq!(rows[1].model, None);
        assert!(rows[1].backups.is_empty());
        assert_eq!(rows[1].unset, "All providers (claude/haiku)");
        assert_eq!(model_shown(&rows[0]), "Same as main");
        assert_eq!(state.slot_model_choices(), ["box/llama3"]);

        let state = viewing(state, 0);
        assert_eq!(state.slot_provider(), None);
        assert_eq!(state.provider_shown().as_str(), ALL_PROVIDERS);
        assert_eq!(state.slot_model_choices().len(), 2);
        let mut state =
            state.settings_pressed(SLOT_CONTROLS.cell(1, CLEAR_COLUMN, SLOT_COLUMNS).unwrap());
        assert_eq!(
            sent(&mut state),
            SlotChange::Clear {
                name: "fast".to_owned(),
                scope: SlotScope::User,
                provider: None,
            }
        );
    }
}
