//! The phones page of the settings window: for every connected server, whether phones may connect to it, the code that pairs one, and the phones paired, each forgotten from its row.

use pm_protocol::{Phone, PhoneAccess};
use rustle::{Alignment, Arrangement, Color, Modifier};

use crate::areas::SettingsEvent;
use crate::button::{self, Variant};
use crate::parts::line;
use crate::settings_row::switch;
use crate::settings_rows::{PHONE_PAIRS, PHONE_REMOVES, PHONE_SWITCHES};
use crate::settings_servers::{boxed, flat_row, note, titled, wrapped_note};
use crate::state::{Outgoing, WorkspaceState};
use crate::target::Target;
use crate::theme::{self, Role};

/// How wide and tall the code is drawn, in logical pixels.
const CODE_SIZE: f32 = 184.0;

/// The least room the words beside the code are given, in logical pixels.
const LEAST_WORDS: f32 = 120.0;

/// What one server said of phones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostPhones {
    /// The machine the server is on, or nothing for this one.
    pub host: Option<String>,
    /// Whether phones may connect to it, and the ones paired.
    pub access: PhoneAccess,
    /// The link the code showing holds, while one is showing.
    pub pairing: Option<String>,
    /// Why the server could not do what was last asked of it.
    pub problem: Option<String>,
}

/// What a server is asked about phones.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PhoneOrder {
    /// To let phones connect, or not.
    Allow(bool),
    /// To make a code that pairs a phone.
    Pair,
    /// To forget the phone with this number.
    Forget(u64),
}

/// What a server answered about phones: how they may connect now, with the link that pairs one when it made one.
pub type PhoneAnswer = Result<(PhoneAccess, Option<String>), String>;

impl WorkspaceState {
    /// Asks every connected server about its phones.
    pub(crate) fn ask_phones(&mut self) {
        self.outbox.push(Outgoing::Phones);
    }

    /// Puts away every code showing.
    pub(crate) fn hide_phone_codes(&mut self) {
        for held in &mut self.settings_page.phones {
            held.pairing = None;
        }
    }

    /// What is held of the phones of the server on `host`, made when there is nothing yet.
    fn phones_of(&mut self, host: Option<String>) -> &mut HostPhones {
        let held = &mut self.settings_page.phones;
        let place = held
            .iter()
            .position(|held| held.host == host)
            .unwrap_or_else(|| {
                let place = held.partition_point(|known| known.host < host);
                held.insert(
                    place,
                    HostPhones {
                        host,
                        ..HostPhones::default()
                    },
                );
                place
            });
        &mut held[place]
    }

    /// The state with how phones may connect to the server on `host` now; the code showing is put away once a phone was paired with it or phones may not connect any more.
    pub fn with_phone_access(mut self, host: Option<String>, access: PhoneAccess) -> Self {
        let held = self.phones_of(host);
        let paired = access
            .phones
            .iter()
            .any(|phone| held.access.phones.iter().all(|known| known.id != phone.id));
        if paired || !access.allowed {
            held.pairing = None;
        }
        held.access = access;
        self
    }

    /// The state with what the server on `host` answered about phones.
    pub fn with_phone_answer(mut self, host: Option<String>, answer: PhoneAnswer) -> Self {
        match answer {
            Ok((access, link)) => {
                self = self.with_phone_access(host.clone(), access);
                let held = self.phones_of(host);
                held.problem = None;
                if link.is_some() {
                    held.pairing = link;
                }
            }
            Err(reason) => self.phones_of(host).problem = Some(reason),
        }
        self
    }

    /// Carries out pressing `id` on the phones page, and says whether it was something of it.
    pub(crate) fn phones_pressed(&mut self, id: Target) -> bool {
        if id == Target::Settings(SettingsEvent::PhoneCodeHide) {
            self.hide_phone_codes();
            return true;
        }
        let servers = &self.settings_page.phones;
        let asked = if let Some(place) = PHONE_SWITCHES.index_of(id) {
            servers
                .get(place)
                .map(|held| (held.host.clone(), PhoneOrder::Allow(!held.access.allowed)))
        } else if let Some(place) = PHONE_PAIRS.index_of(id) {
            servers
                .get(place)
                .map(|held| (held.host.clone(), PhoneOrder::Pair))
        } else if let Some(place) = PHONE_REMOVES.index_of(id) {
            servers
                .iter()
                .flat_map(|held| held.access.phones.iter().map(move |phone| (held, phone)))
                .nth(place)
                .map(|(held, phone)| (held.host.clone(), PhoneOrder::Forget(phone.id)))
        } else {
            return false;
        };
        if let Some((host, order)) = asked {
            self.outbox.push(Outgoing::PhoneOrder { host, order });
        }
        true
    }
}

/// When `phone` was last connected, in words.
fn seen(phone: &Phone) -> String {
    if phone.connected {
        return "Connected now".to_owned();
    }
    let when = i64::try_from(phone.seen)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|when| when.with_timezone(&chrono::Local));
    match when {
        Some(when) => format!("Last connected {}", when.format("%-d %B %Y at %H:%M")),
        None => "Never connected".to_owned(),
    }
}

/// Emits the code holding `link` beside what to do with it, `room` logical pixels across.
#[track_caller]
fn code(link: &str, addresses: &[String], room: f32) {
    flat_row(3, || {
        rustle::qr_code(CODE_SIZE, link, Color::BLACK, Color::WHITE);
        rustle::column_arranged(
            Modifier::new().weight(1.0),
            Arrangement::SpacedBy(theme::sp(3)),
            Alignment::Start,
            || {
                let words = (room - CODE_SIZE - theme::sp(9)).max(LEAST_WORDS);
                line("Scan this code", 13, 1.4, Role::Text);
                wrapped_note(
                    "Open Pandemonium on your phone and choose Scan code. The code pairs one phone and is good for 5 minutes.",
                    words,
                );
                wrapped_note(
                    &format!(
                        "On the same network the phone connects to {}. That connection is not encrypted, so use a network you trust, such as your home Wi-Fi or Tailscale.",
                        addresses.join(" or ")
                    ),
                    words,
                );
                button::action(
                    "Hide Code",
                    Target::Settings(SettingsEvent::PhoneCodeHide),
                    Variant::Outline,
                );
            },
        );
    });
}

/// Emits the row of `phone`, forgotten by pressing `remove`.
#[track_caller]
fn paired(phone: &Phone, remove: Option<Target>) {
    flat_row(3, || {
        titled(&phone.name, Role::Text, || {}, || note(&seen(phone)));
        if let Some(remove) = remove {
            button::action("Remove", remove, Variant::Ghost);
        }
    });
}

/// Emits the body of the phones page, `room` logical pixels across: a box for each server.
#[track_caller]
pub(crate) fn body(state: &WorkspaceState, room: f32) {
    let mut before = 0;
    for (place, held) in state.settings_page.phones.iter().enumerate() {
        let access = &held.access;
        rustle::key(place, || {
            boxed(|| {
                flat_row(3, || {
                    titled(
                        held.host.as_deref().unwrap_or("This machine"),
                        Role::Text,
                        || {},
                        || {
                            note(if access.allowed {
                                "Paired phones can connect"
                            } else {
                                "Phones cannot connect"
                            });
                        },
                    );
                    if held.pairing.is_none()
                        && let Some(pair) = PHONE_PAIRS.id(place)
                    {
                        button::action("Pair a Phone", pair, Variant::Default);
                    }
                    switch(access.allowed, PHONE_SWITCHES.id(place));
                });
                if let Some(link) = &held.pairing {
                    code(link, &access.addresses, room);
                }
                for (row, phone) in access.phones.iter().enumerate() {
                    rustle::key(phone.id, || {
                        paired(phone, PHONE_REMOVES.id(before + row));
                    });
                }
            });
            if let Some(problem) = held.problem.as_ref().or(access.problem.as_ref()) {
                wrapped_note(problem, room);
            }
        });
        before += access.phones.len();
    }
}

/// Tests for the phones page.
#[cfg(test)]
mod tests {
    use super::*;

    /// Access with a phone for each of `ids`.
    fn access(ids: &[u64]) -> PhoneAccess {
        PhoneAccess {
            allowed: true,
            phones: ids
                .iter()
                .map(|id| Phone {
                    id: *id,
                    name: format!("Phone {id}"),
                    paired: 0,
                    seen: 0,
                    connected: false,
                })
                .collect(),
            ..PhoneAccess::default()
        }
    }

    /// The code goes away once a phone was paired with it, and not when one paired before comes or goes.
    #[test]
    fn the_code_goes_away_once_a_phone_is_paired() {
        let state = WorkspaceState::default()
            .with_phone_answer(None, Ok((access(&[1]), Some("link".to_owned()))))
            .with_phone_access(None, access(&[1]));
        assert!(state.settings_page.phones[0].pairing.is_some());
        let state = state.with_phone_access(None, access(&[1, 2]));
        assert!(state.settings_page.phones[0].pairing.is_none());
    }

    /// Removing a phone names the server it is paired with, counting the rows of the servers before it.
    #[test]
    fn a_phone_is_removed_from_its_own_server() {
        let lab = Some("lab".to_owned());
        let mut state = WorkspaceState::default()
            .with_phone_access(lab.clone(), access(&[7]))
            .with_phone_access(None, access(&[1, 2]));
        assert!(state.phones_pressed(PHONE_REMOVES.id(2).unwrap()));
        assert!(state.outbox.contains(&Outgoing::PhoneOrder {
            host: lab,
            order: PhoneOrder::Forget(7),
        }));
    }
}
