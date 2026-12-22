//! Keeping and filling in logins.
//!
//! A script runs in a scripting world of its own in the top frame of every page
//! of the web that is kept on disk and tells the helper through a binding when
//! the reader sends a login form and when a field of one takes the keyboard.
//! After a send, the page's next navigation offers to keep the login
//! (`OfferPassword`); the reader's answer (`AnswerPassword`) keeps it in a
//! [`vault::Vault`] sealed by a key. When a field of a login form takes the
//! keyboard on an origin with logins kept, the window is told where it is and
//! which user names there are (`LoginField`); the reader's pick (`FillLogin`)
//! sends the login to the script, which fills the form.
//!
//! The key comes from the system's keychain. Where there is none, as on a
//! desktop without a keyring, the logins are sealed by a primary password
//! instead ([`primary`]): the window is asked for it (`PrimaryPassword`) the
//! first time a login is saved, to set it, and whenever the locked logins must
//! be opened to save or fill one; the answer unlocks them until the helper
//! ends.
//!
//! Passwords never leave the helper for the window. None of this works for
//! agents: a login sent or a field focused while a tool of an agent runs on the
//! page is ignored, a fill is refused then, sealed pages and private tabs never
//! run the script, and no tool reads the vault. Everything here runs on the
//! engine's UI thread.

pub mod keychain;
pub mod primary;
pub mod seal;
pub mod vault;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hermit_engine::embed;
use pm_browser::chrome::{LoginField, PageReport, PasswordOffer, PrimaryPasswordAsk};
use serde_json::{Value, json};

use self::primary::{PrimaryLock, Setup};
use self::seal::Key;
use self::vault::{Comparison, Login, Vault, origin_of};
use crate::control::Reporter;
use crate::{cdp, state};

/// The script that watches the login forms of a page.
const SCRIPT: &str = include_str!("../../assets/login.js");

/// The name of the scripting world the script runs in.
const WORLD: &str = "pm-login";

/// The name of the function that world reports through.
const BINDING: &str = "__pmLogin";

/// How long after a login was sent the page's next navigation still offers to keep it.
const SENT_PATIENCE: Duration = Duration::from_secs(60);

/// How long an offer stays open without an answer, in milliseconds.
const OFFER_PATIENCE_MS: i64 = 2 * 60 * 1000;

/// The longest user name or password taken from a page, in characters.
const LONGEST: usize = 1024;

/// What to do once the saved logins are unlocked.
type Then = Box<dyn FnOnce()>;

/// A login a page sent, waiting for the page's next navigation to be offered.
struct Sent {
    /// The origin it was sent from.
    origin: String,
    /// What was sent.
    login: Login,
    /// When it was sent.
    at: Instant,
}

/// An offer the reader has not answered.
struct Offer {
    /// The page it is shown on.
    page: u32,
    /// The origin the login is for.
    origin: String,
    /// The login, which stays here until the reader answers.
    login: Login,
}

/// A question for the primary password the reader has not answered.
struct Asking {
    /// The page it is shown on.
    page: u32,
    /// The origin of the login that needs the logins open.
    origin: String,
    /// Tells this question from an earlier one when an answer comes back.
    serial: u64,
    /// What to do once the logins are unlocked.
    then: Option<Then>,
}

/// How the saved logins are sealed.
enum Sealing {
    /// By a key the system's keychain holds.
    Keychain(Key),
    /// By a key derived from the primary password.
    Primary(PrimaryLock),
}

impl Sealing {
    /// The key, unless the logins are locked.
    fn key(&self) -> Option<Key> {
        match self {
            Self::Keychain(key) => Some(*key),
            Self::Primary(lock) => lock.key().copied(),
        }
    }
}

/// Everything the helper keeps for logins.
#[derive(Default)]
struct Passwords {
    /// Where reports go.
    reporter: Option<Reporter>,
    /// Whether the reader has saving passwords on in the settings; off until the window says.
    enabled: bool,
    /// The kept logins, once it is chosen how they are sealed.
    vault: Option<Vault>,
    /// How they are sealed.
    sealing: Option<Sealing>,
    /// The open question for the primary password, at most one.
    asking: Option<Asking>,
    /// The number of the next question.
    serial: u64,
    /// The pages whose reader turned down unlocking, not to be asked again on a login field before they navigate.
    declined: HashSet<u32>,
    /// The login each page sent last, until it is offered or too old.
    sent: HashMap<u32, Sent>,
    /// The open offers, by number.
    offers: BTreeMap<u64, Offer>,
    /// The number of the next offer.
    next_offer: u64,
    /// The pages whose window was told a login field holds the keyboard.
    focused: HashSet<u32>,
}

thread_local! {
    /// The state of the logins.
    static PASSWORDS: RefCell<Passwords> = RefCell::new(Passwords::default());
}

/// Runs `change` on the state of the logins and returns what it returns; it must not call back into this module.
fn with<R>(change: impl FnOnce(&mut Passwords) -> R) -> R {
    PASSWORDS.with(|passwords| change(&mut passwords.borrow_mut()))
}

/// Tells the window something about `page`.
fn report(page: u32, report: PageReport) {
    if let Some(reporter) = with(|passwords| passwords.reporter.clone()) {
        reporter.chrome(page, report);
    }
}

/// Whether logins are kept and filled on `page`: a page of the web in a profile kept on disk, never a sealed page, the developer tools or a private tab, whose profile is kept in memory only.
#[must_use]
pub fn keeps(page: u32) -> bool {
    state::with(page, |state| {
        !state.sealed && !state.tools && !state.private
    })
}

/// A text a page gave, cut at [`LONGEST`] characters.
fn text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .take(LONGEST)
        .collect()
}

/// `value` rounded to a whole number of pixels; zero when it is not a number.
fn whole(value: f64) -> i32 {
    if value.is_finite() {
        value
            .round()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    } else {
        0
    }
}

/// The time now in milliseconds since the epoch.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

/// Starts keeping logins: finds out, off the UI thread, whether the keychain holds the key, then opens the vault under `profile` sealed by it or by a primary password.
pub fn install(reporter: Reporter, profile: PathBuf) {
    with(|passwords| passwords.reporter = Some(reporter));
    std::thread::spawn(move || {
        let key = keychain::vault_key();
        embed::post(move || choose(&profile, key));
    });
}

/// Opens the vault sealed by `key` from the keychain, or by a primary password when the keychain gave none.
fn choose(profile: &Path, key: Result<Key, String>) {
    match key {
        Ok(key) => {
            eprintln!("pandemonium-browser: saved logins are sealed by the system's keychain");
            with(|passwords| {
                passwords.vault = Some(Vault::new(profile.join("passwords.json")));
                passwords.sealing = Some(Sealing::Keychain(key));
            });
        }
        Err(why) => {
            eprintln!(
                "pandemonium-browser: saved logins are sealed by a primary password (no keychain: {why})"
            );
            with(|passwords| {
                passwords.vault = Some(Vault::new(profile.join("passwords-primary.json")));
                passwords.sealing = Some(Sealing::Primary(PrimaryLock::new(
                    profile.join("passwords-primary.key.json"),
                )));
            });
        }
    }
}

/// Starts watching the login forms of `page`, which the engine just made: a page that keeps no logins is left alone.
pub fn enable(page: u32) {
    if !keeps(page) {
        return;
    }
    cdp::fire(
        page,
        "Runtime.addBinding",
        &json!({ "name": BINDING, "executionContextName": WORLD }),
    );
    cdp::fire(
        page,
        "Page.addScriptToEvaluateOnNewDocument",
        &json!({ "source": SCRIPT, "worldName": WORLD, "runImmediately": true }),
    );
}

/// Takes the window's question about a login field away, when it was asked.
fn leave_field(page: u32) {
    if with(|passwords| passwords.focused.remove(&page)) {
        report(page, PageReport::LoginFieldLeft);
    }
}

/// Closes the offer `id`, and tells the window when it did not answer it itself; returns the offer when it was open.
fn close_offer(id: u64, answered: bool) -> Option<Offer> {
    let offer = with(|passwords| passwords.offers.remove(&id))?;
    if !answered {
        report(offer.page, PageReport::PasswordOfferClosed { id });
    }
    Some(offer)
}

/// Turns saving passwords on or off, as the reader's setting says; turning it off closes every offer and question.
pub fn set_enabled(on: bool) {
    let asked = with(|passwords| {
        passwords.enabled = on;
        if on {
            return None;
        }
        passwords.asking.take().map(|asking| asking.page)
    });
    if on {
        return;
    }
    if let Some(page) = asked {
        report(page, PageReport::PrimaryPasswordClosed);
    }
    let open: Vec<u64> = with(|passwords| passwords.offers.keys().copied().collect());
    for id in open {
        close_offer(id, false);
    }
    for page in state::pages() {
        leave_field(page);
    }
}

/// Drops what is kept about `page`, which closed; the window drops its own offers and questions with the page.
pub fn forget(page: u32) {
    with(|passwords| {
        if passwords
            .asking
            .as_ref()
            .is_some_and(|asking| asking.page == page)
        {
            passwords.asking = None;
        }
        passwords.offers.retain(|_, offer| offer.page != page);
        passwords.sent.remove(&page);
        passwords.focused.remove(&page);
        passwords.declined.remove(&page);
    });
}

/// Runs `expression` in the script's world of the top frame of `page`.
fn in_world(page: u32, expression: String) {
    cdp::send(page, "Page.getFrameTree", &json!({}), move |tree| {
        let frame = tree.ok().and_then(|tree| {
            tree.pointer("/frameTree/frame/id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
        let Some(frame) = frame else {
            return;
        };
        let params = json!({ "frameId": frame, "worldName": WORLD });
        cdp::send(page, "Page.createIsolatedWorld", &params, move |world| {
            let context = world
                .ok()
                .and_then(|world| world.get("executionContextId").and_then(Value::as_i64));
            if let Some(context) = context {
                cdp::fire(
                    page,
                    "Runtime.evaluate",
                    &json!({ "contextId": context, "expression": expression }),
                );
            }
        });
    });
}

/// Whether messages of the script of `page` may be heard: saving is on, the vault is open, the page keeps logins and no tool of an agent runs on it.
fn listening(page: u32) -> bool {
    with(|passwords| passwords.enabled && passwords.vault.is_some())
        && keeps(page)
        && !crate::browser_agent::busy(page)
}

/// Handles an event of `page`'s protocol: the script reporting a login sent or a field focused through its binding.
pub fn heard(page: u32, method: &str, params: &Value) {
    if method != "Runtime.bindingCalled"
        || params.get("name").and_then(Value::as_str) != Some(BINDING)
    {
        return;
    }
    let Some(message) = params
        .get("payload")
        .and_then(Value::as_str)
        .and_then(|payload| serde_json::from_str::<Value>(payload).ok())
    else {
        return;
    };
    let kind = message.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind == "left" {
        leave_field(page);
        return;
    }
    let origin = origin_of(message.get("origin").and_then(Value::as_str).unwrap_or(""));
    if origin.is_empty() || !listening(page) {
        return;
    }
    match kind {
        "sent" => {
            let password = text(message.get("password"));
            if password.is_empty() {
                return;
            }
            let login = Login {
                username: text(message.get("username")),
                password,
            };
            with(|passwords| {
                passwords.sent.insert(
                    page,
                    Sent {
                        origin,
                        login,
                        at: Instant::now(),
                    },
                );
            });
        }
        "focus"
            if with(|passwords| {
                passwords
                    .vault
                    .as_ref()
                    .is_some_and(|vault| vault.has(&origin))
            }) =>
        {
            suggest(page, origin, &message);
        }
        _ => {}
    }
}

/// Offers the login a page sent a moment ago, now that the page moved on, and takes the window's question about a login field away.
pub fn moved(page: u32) {
    leave_field(page);
    let sent = with(|passwords| {
        passwords.declined.remove(&page);
        passwords.sent.remove(&page)
    });
    if let Some(sent) = sent.filter(|sent| sent.at.elapsed() <= SENT_PATIENCE) {
        offer(page, sent);
    }
}

/// Offers to keep the login a page sent, when it is not kept as it is and its origin is not refused.
fn offer(page: u32, sent: Sent) {
    let known = with(|passwords| {
        if !passwords.enabled {
            return None;
        }
        let vault = passwords.vault.as_ref()?;
        if vault.refused(&sent.origin) {
            return None;
        }
        Some(match passwords.sealing.as_ref()?.key() {
            None => Comparison::New,
            Some(key) => vault.compare(&sent.origin, &sent.login, &key),
        })
    });
    let Some(known) = known.filter(|known| *known != Comparison::Same) else {
        return;
    };
    let earlier: Vec<u64> = with(|passwords| {
        passwords
            .offers
            .iter()
            .filter(|(_, open)| open.page == page)
            .map(|(id, _)| *id)
            .collect()
    });
    for id in earlier {
        close_offer(id, false);
    }
    let (id, username) = with(|passwords| {
        passwords.next_offer += 1;
        let id = passwords.next_offer;
        let username = sent.login.username.clone();
        passwords.offers.insert(
            id,
            Offer {
                page,
                origin: sent.origin.clone(),
                login: sent.login,
            },
        );
        (id, username)
    });
    embed::post_later(OFFER_PATIENCE_MS, move || {
        close_offer(id, false);
    });
    report(
        page,
        PageReport::OfferPassword(Box::new(PasswordOffer {
            id,
            origin: sent.origin,
            username,
            update: known == Comparison::Update,
        })),
    );
}

/// Tells the window a field of a login form holds the keyboard on `page`, with where it is, as `message` from the script says, and the user names kept for `origin`.
fn suggest(page: u32, origin: String, message: &Value) {
    let again = message.clone();
    let locked = with(|passwords| {
        passwords
            .sealing
            .as_ref()
            .is_some_and(|sealing| sealing.key().is_none())
    });
    if locked {
        if !with(|passwords| passwords.declined.contains(&page)) {
            let asked = origin.clone();
            ask(
                page,
                &asked,
                Box::new(move || suggest(page, origin, &again)),
                "",
            );
        }
        return;
    }
    let usernames: Vec<String> = with(|passwords| {
        let (Some(vault), Some(key)) = (
            passwords.vault.as_ref(),
            passwords.sealing.as_ref().and_then(Sealing::key),
        ) else {
            return Vec::new();
        };
        vault
            .logins_of(&origin, &key)
            .into_iter()
            .map(|login| login.username)
            .collect()
    });
    let here = origin_of(&state::with(page, |state| state.url.clone())) == origin;
    if usernames.is_empty() || !here {
        return;
    }
    let zoom = state::with(page, |state| state.zoom);
    let scaled =
        |name: &str| whole(message.get(name).and_then(Value::as_f64).unwrap_or(0.0) * zoom);
    with(|passwords| passwords.focused.insert(page));
    report(
        page,
        PageReport::LoginField(Box::new(LoginField {
            x: scaled("x"),
            y: scaled("y"),
            width: scaled("width"),
            height: scaled("height"),
            usernames,
        })),
    );
}

/// Asks the reader, on `page`, for the primary password: to set one when none is, otherwise to unlock the logins. An open question on another page is closed first; `problem` says why the last answer was refused, or is empty.
fn ask(page: u32, origin: &str, then: Then, problem: &str) {
    let asked = with(|passwords| {
        let Some(Sealing::Primary(lock)) = &passwords.sealing else {
            return None;
        };
        let create = !lock.is_set();
        let superseded = passwords
            .asking
            .take()
            .map(|asking| asking.page)
            .filter(|other| *other != page);
        passwords.serial += 1;
        passwords.asking = Some(Asking {
            page,
            origin: origin.to_string(),
            serial: passwords.serial,
            then: Some(then),
        });
        Some((create, superseded))
    });
    let Some((create, superseded)) = asked else {
        return;
    };
    if let Some(other) = superseded {
        report(other, PageReport::PrimaryPasswordClosed);
    }
    report(
        page,
        PageReport::PrimaryPassword(Box::new(PrimaryPasswordAsk {
            create,
            origin: origin.to_string(),
            problem: problem.to_string(),
        })),
    );
}

/// Does `then` with the logins open: at once with the keychain or an unlocked primary password, otherwise after the reader gave the primary password on `page`.
fn when_unlocked(page: u32, origin: &str, then: Then) {
    let state = with(|passwords| {
        passwords
            .sealing
            .as_ref()
            .map(|sealing| sealing.key().is_some())
    });
    match state {
        Some(true) => then(),
        Some(false) => ask(page, origin, then, ""),
        None => {}
    }
}

/// Carries out the reader's answer to the question for the primary password on `page`: sets it or unlocks the logins with it and does what waited for it, asks again saying why when it was refused, or drops the question when the reader turned it down.
pub fn primary_password(page: u32, password: Option<String>) {
    let step = with(|passwords| {
        let Some(Sealing::Primary(lock)) = &passwords.sealing else {
            return None;
        };
        let asking = passwords.asking.as_ref()?;
        if asking.page != page {
            return None;
        }
        let serial = asking.serial;
        let Some(password) = password else {
            passwords.asking = None;
            passwords.declined.insert(page);
            return None;
        };
        let setup = if lock.is_set() {
            lock.unlock_setup().ok_or_else(String::new)
        } else {
            lock.begin_create(&password)
        };
        Some((serial, password, setup, lock.is_set()))
    });
    let Some((serial, password, setup, was_set)) = step else {
        return;
    };
    match setup {
        Err(problem) => ask_again(page, &problem),
        Ok(setup) => {
            std::thread::spawn(move || {
                let key = primary::derive(&password, &setup);
                let created = (!was_set).then(|| setup.clone());
                embed::post(move || derived(page, serial, created, key));
            });
        }
    }
}

/// Asks again on `page`, keeping what the open question waits for and saying `problem`.
fn ask_again(page: u32, problem: &str) {
    let open = with(|passwords| passwords.asking.take());
    if let Some(Asking {
        origin,
        then: Some(then),
        ..
    }) = open
    {
        ask(page, &origin, then, problem);
    }
}

/// Takes the key derived from what the reader typed for the question `serial`: `created` is the setup when a primary password is to be set, and nothing when the logins are to be unlocked.
fn derived(page: u32, serial: u64, created: Option<Setup>, key: Result<Key, String>) {
    let outcome = with(|passwords| {
        if passwords
            .asking
            .as_ref()
            .is_none_or(|asking| asking.serial != serial)
        {
            return None;
        }
        let Some(Sealing::Primary(lock)) = &mut passwords.sealing else {
            return None;
        };
        Some(match (key, created) {
            (Err(why), _) => Err(why),
            (Ok(key), Some(setup)) => lock
                .finish_create(setup, key)
                .map_err(|error| format!("The primary password could not be kept: {error}.")),
            (Ok(key), None) => {
                if lock.finish_unlock(key) {
                    Ok(())
                } else {
                    Err("That is not the primary password.".to_string())
                }
            }
        })
    });
    match outcome {
        None => {}
        Some(Err(problem)) => ask_again(page, &problem),
        Some(Ok(())) => {
            let open = with(|passwords| passwords.asking.take());
            report(page, PageReport::PrimaryPasswordClosed);
            if let Some(then) = open.and_then(|asking| asking.then) {
                then();
            }
        }
    }
}

/// Carries out the reader's answer to the offer `id`: keeps the login, refuses its origin for good, or neither.
pub fn answer(id: u64, save: bool, never: bool) {
    let Some(offer) = close_offer(id, true) else {
        return;
    };
    if save {
        let page = offer.page;
        let origin = offer.origin.clone();
        when_unlocked(page, &origin, Box::new(move || keep(&offer)));
    } else if never {
        let done = with(|passwords| {
            passwords
                .vault
                .as_mut()
                .map(|vault| vault.refuse(&offer.origin))
        });
        if let Some(Err(error)) = done {
            eprintln!("pandemonium-browser: the origin could not be refused: {error}");
        }
    }
}

/// Keeps the login of `offer` in the vault, which must be open.
fn keep(offer: &Offer) {
    let done = with(|passwords| {
        let key = passwords.sealing.as_ref().and_then(Sealing::key)?;
        let vault = passwords.vault.as_mut()?;
        Some(vault.save(&offer.origin, &offer.login, now_ms(), &key))
    });
    if let Some(Err(error)) = done {
        eprintln!("pandemonium-browser: the login could not be kept: {error}");
    }
}

/// Fills the login form of `page` with the login kept for `username` on the page's origin, when no tool of an agent runs on the page.
pub fn fill(page: u32, username: String) {
    if !listening(page) {
        return;
    }
    let origin = origin_of(&state::with(page, |state| state.url.clone()));
    leave_field(page);
    if origin.is_empty() {
        return;
    }
    let asked = origin.clone();
    when_unlocked(
        page,
        &asked,
        Box::new(move || fill_now(page, &origin, &username)),
    );
}

/// Sends the login kept for `username` on `origin` to the form of `page`, when the page is still on `origin` and no tool of an agent runs on it.
fn fill_now(page: u32, origin: &str, username: &str) {
    let login = with(|passwords| {
        let key = passwords.sealing.as_ref().and_then(Sealing::key)?;
        passwords
            .vault
            .as_ref()?
            .logins_of(origin, &key)
            .into_iter()
            .find(|login| login.username == username)
    });
    let here = origin_of(&state::with(page, |state| state.url.clone())) == origin;
    let Some(login) = login else {
        return;
    };
    if !here || crate::browser_agent::busy(page) {
        return;
    }
    in_world(
        page,
        format!(
            "window.__pmLoginFill({}, {}, {})",
            json!(origin),
            json!(login.username),
            json!(login.password)
        ),
    );
}
