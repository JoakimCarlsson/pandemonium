//! Blocking ads and trackers: the filter lists the helper keeps, the sites the reader lets through, and what each page
//! is told about it.
//!
//! The engine's blocker decides each request; this module owns when it is on, which lists it is built from, how old
//! they may get, and the `Blocking` report of each page. Loopback addresses and sealed pages are left alone. Everything
//! here runs on the engine's UI thread, except the building of the filter engine, which runs on a thread of its own.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use hermit_engine::adblock::allow::{host_of, is_loopback};
use hermit_engine::adblock::blocker::Blocker;
use hermit_engine::adblock::engine;
use hermit_engine::adblock::lists::{self, ListSpec};
use hermit_engine::embed;
use pm_browser::chrome::PageReport;
use pm_browser::wire::Event;

use crate::control::Reporter;
use crate::{engine as pages, state};

/// The file, in the blocking folder, that holds the sites the reader let through.
const ALLOWED_FILE: &str = "allowed-sites.json";

/// The folder, in the blocking folder, that holds the cached lists and the compiled engine.
const LISTS_FOLDER: &str = "lists";

/// How often the counters of the pages are looked at, in milliseconds, so a page that blocks many requests is reported a few times a second and not once for each.
const REPORT_EVERY: i64 = 250;

/// How long a fetch of the lists may go on before it is given up, in milliseconds.
const FETCH_LIMIT: i64 = 120_000;

/// The folder inside the helper's profile folder that holds what blocking keeps.
pub const FOLDER: &str = "content-blocking";

/// What blocking keeps between calls.
struct Blocking {
    /// Whether blocking is on in the settings.
    enabled: bool,
    /// The engine's blocker, which holds the filter engine and the counters.
    blocker: Arc<Blocker>,
    /// The sites the reader let through.
    allowed: BTreeSet<String>,
    /// Where the allowed sites and the lists are kept.
    folder: PathBuf,
    /// Whether the filter engine was asked to load from what is cached.
    loaded: bool,
    /// The number of the fetch of the lists under way, if one is.
    refreshing: Option<u64>,
    /// The number the next fetch gets.
    generation: u64,
    /// When the last fetch failed, until it is time to try again.
    failed_at: Option<Instant>,
    /// Whether the thread of the report timer is running.
    ticking: bool,
    /// Whether a look at the age of the lists is scheduled.
    checking: bool,
}

thread_local! {
    /// The state of blocking; empty until [`install`] ran.
    static STATE: RefCell<Option<Blocking>> = const { RefCell::new(None) };
}

/// Runs `change` on the state of blocking, and returns what it returns; nothing when blocking was not installed.
fn with<R>(change: impl FnOnce(&mut Blocking) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(change))
}

/// The host of a web address, which is the site the reader lets through or not; empty for an address that is not `http` or `https`.
#[must_use]
pub fn site_of(url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        host_of(url).unwrap_or_default()
    } else {
        String::new()
    }
}

/// Whether blocking works on a page at `url`: it is on, the address is a web one that is not this machine, and its site was not let through.
#[must_use]
pub fn blocks_on(enabled: bool, url: &str, allowed: &BTreeSet<String>) -> bool {
    let site = site_of(url);
    enabled && !site.is_empty() && !is_loopback(&site) && !allowed.contains(&site)
}

/// The sites the reader let through, read from the text of the file they are kept in: a JSON list of hosts, of which the ones that are not empty text are used, in lower case.
#[must_use]
pub fn allowed_from(text: &str) -> BTreeSet<String> {
    serde_json::from_str::<Vec<serde_json::Value>>(text)
        .unwrap_or_default()
        .iter()
        .filter_map(|site| site.as_str())
        .map(|site| site.trim().to_lowercase())
        .filter(|site| !site.is_empty())
        .collect()
}

/// Prepares blocking, which is off until [`set_enabled`], keeping what it keeps in `folder`.
pub fn install(folder: PathBuf) {
    let allowed = fs::read_to_string(folder.join(ALLOWED_FILE))
        .map(|text| allowed_from(&text))
        .unwrap_or_default();
    let blocker = Arc::new(Blocker::new(false));
    blocker.set_allowlist(&allowed.iter().cloned().collect::<Vec<_>>());
    STATE.with(|state| {
        *state.borrow_mut() = Some(Blocking {
            enabled: false,
            blocker,
            allowed,
            folder,
            loaded: false,
            refreshing: None,
            generation: 0,
            failed_at: None,
            ticking: false,
            checking: false,
        });
    });
}

/// Turns blocking on or off as the reader's settings say, and reports every page again.
pub fn set_enabled(reporter: &Reporter, on: bool) {
    let Some(blocker) = with(|state| {
        state.enabled = on;
        Arc::clone(&state.blocker)
    }) else {
        return;
    };
    if on {
        embed::set_blocker(Some(blocker));
        freshen();
        start_ticker(reporter);
    } else {
        embed::set_blocker(None);
    }
    for page in state::pages() {
        report(reporter, page);
    }
}

/// Lets blocking work on the site of `page` again, or stops it there, keeps the choice, and loads the page again.
pub fn set_site(reporter: &Reporter, page: u32, on: bool) {
    let site = site_of(&state::with(page, |state| state.url.clone()));
    if site.is_empty() {
        return;
    }
    let kept = with(|state| {
        if on {
            state.allowed.remove(&site);
        } else {
            state.allowed.insert(site);
        }
        let sites: Vec<String> = state.allowed.iter().cloned().collect();
        state.blocker.set_allowlist(&sites);
        (state.folder.join(ALLOWED_FILE), sites)
    });
    if let Some((file, sites)) = kept {
        let text = serde_json::to_string(&sites).unwrap_or_default();
        if let Err(error) = lists::write_atomic(&file, text.as_bytes()) {
            eprintln!("pandemonium-browser: the sites let through could not be kept: {error}");
        }
    }
    report(reporter, page);
    embed::reload(pages::id(page));
}

/// Reports how blocking stands on `page`: whether it works on the page's site and how many requests it stopped. A sealed page is not reported.
pub fn report(reporter: &Reporter, page: u32) {
    let (url, sealed) = state::with(page, |state| (state.url.clone(), state.sealed));
    if sealed {
        return;
    }
    let Some((on, blocker)) = with(|state| {
        (
            blocks_on(state.enabled, &url, &state.allowed),
            Arc::clone(&state.blocker),
        )
    }) else {
        return;
    };
    let blocked = if on {
        embed::browser_identifier(pages::id(page)).map_or(0, |tab| blocker.blocked_count(tab))
    } else {
        0
    };
    reporter.send(&Event::Chrome {
        page,
        report: PageReport::Blocking {
            on,
            blocked: u32::try_from(blocked).unwrap_or(u32::MAX),
        },
    });
}

/// Reports the pages whose counters changed since the last look.
fn report_changed(reporter: &Reporter) {
    let Some(blocker) = with(|state| Arc::clone(&state.blocker)) else {
        return;
    };
    let Some(changed) = blocker.take_changed_counts() else {
        return;
    };
    for page in state::pages() {
        let tab = embed::browser_identifier(pages::id(page));
        if tab.is_some_and(|tab| changed.iter().any(|count| count.tab == tab)) {
            report(reporter, page);
        }
    }
}

/// Starts the timer that reports changed counters, unless it is running.
fn start_ticker(reporter: &Reporter) {
    let start = with(|state| !std::mem::replace(&mut state.ticking, true)).unwrap_or(false);
    if start {
        schedule_tick(reporter.clone());
    }
}

/// Looks at the counters after the report interval.
fn schedule_tick(reporter: Reporter) {
    embed::post_later(REPORT_EVERY, move || tick(reporter));
}

/// Reports changed counters and goes on while blocking is on.
fn tick(reporter: Reporter) {
    let enabled = with(|state| {
        if !state.enabled {
            state.ticking = false;
        }
        state.enabled
    })
    .unwrap_or(false);
    if enabled {
        report_changed(&reporter);
        schedule_tick(reporter);
    }
}

/// Loads the filter engine from what is cached when that was not asked yet, fetches the lists that are missing or old, and schedules the next look at their age.
fn freshen() {
    let Some((load, due, folder, blocker, schedule)) = with(|state| {
        let load = !std::mem::replace(&mut state.loaded, true);
        let retry = state
            .failed_at
            .is_none_or(|at| at.elapsed() >= lists::RETRY_AFTER);
        let schedule = !std::mem::replace(&mut state.checking, true);
        (
            load,
            state.refreshing.is_none() && retry,
            state.folder.join(LISTS_FOLDER),
            Arc::clone(&state.blocker),
            schedule,
        )
    }) else {
        return;
    };
    if load {
        let (folder, blocker) = (folder.clone(), Arc::clone(&blocker));
        std::thread::spawn(move || {
            if let Some(engine) =
                engine::load_compiled(&folder).or_else(|| engine::rebuild_compiled(&folder))
            {
                blocker.set_engine(engine);
            }
        });
    }
    if due {
        let stale = lists::stale_lists(&folder, SystemTime::now());
        if !stale.is_empty() {
            refresh(folder, stale);
        }
    }
    if schedule {
        let wait = i64::try_from(lists::RECHECK_EVERY.as_millis()).unwrap_or(i64::MAX);
        embed::post_later(wait, recheck);
    }
}

/// Looks at the age of the lists again, when blocking is still on.
fn recheck() {
    let enabled = with(|state| {
        state.checking = false;
        state.enabled
    })
    .unwrap_or(false);
    if enabled {
        freshen();
    }
}

/// A fetch of the lists under way.
struct Round {
    /// The number of the fetch, so a late answer of one that was given up is ignored.
    generation: u64,
    /// The folder the lists go into.
    folder: PathBuf,
    /// The lists still to fetch.
    queue: VecDeque<ListSpec>,
    /// Whether a list was replaced.
    changed: bool,
    /// Whether a list could not be fetched.
    failed: bool,
}

/// Fetches `specs` one after the other into `folder`, giving up on the whole fetch when it goes on too long.
fn refresh(folder: PathBuf, specs: Vec<ListSpec>) {
    let Some(generation) = with(|state| {
        state.generation += 1;
        state.refreshing = Some(state.generation);
        state.generation
    }) else {
        return;
    };
    embed::post_later(FETCH_LIMIT, move || give_up(generation));
    fetch_next(Round {
        generation,
        folder,
        queue: specs.into(),
        changed: false,
        failed: false,
    });
}

/// Ends the fetch `generation` as failed when it is still under way.
fn give_up(generation: u64) {
    let ended = with(|state| {
        let under_way = state.refreshing == Some(generation);
        if under_way {
            state.refreshing = None;
            state.failed_at = Some(Instant::now());
        }
        under_way
    });
    if ended == Some(true) {
        eprintln!("pandemonium-browser: the filter lists took too long to fetch");
    }
}

/// Whether the fetch `generation` is the one under way.
fn current(generation: u64) -> bool {
    with(|state| state.refreshing == Some(generation)).unwrap_or(false)
}

/// Fetches the next list of `round`, or ends the fetch when none is left.
fn fetch_next(mut round: Round) {
    let Some(spec) = round.queue.pop_front() else {
        finish(round);
        return;
    };
    embed::fetch(spec.url, lists::MAX_LIST_BYTES, move |result| {
        if !current(round.generation) {
            return;
        }
        let stored = result
            .and_then(|body| lists::validate_download(&body).map(|()| body))
            .and_then(|body| {
                lists::write_atomic(&lists::list_path(&round.folder, &spec), &body)
                    .map_err(|error| error.to_string())
            });
        match stored {
            Ok(()) => round.changed = true,
            Err(reason) => {
                round.failed = true;
                eprintln!(
                    "pandemonium-browser: keeping the old {} list: {reason}",
                    spec.id
                );
            }
        }
        fetch_next(round);
    });
}

/// Ends a fetch: builds the filter engine again when a list was replaced, and remembers a failure so the next try waits.
fn finish(round: Round) {
    let blocker = with(|state| {
        if state.refreshing == Some(round.generation) {
            state.refreshing = None;
            state.failed_at = round.failed.then(Instant::now);
        }
        Arc::clone(&state.blocker)
    });
    if let (true, Some(blocker)) = (round.changed, blocker) {
        let folder = round.folder;
        std::thread::spawn(move || {
            if let Some(engine) = engine::rebuild_compiled(&folder) {
                blocker.set_engine(engine);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blocking works on web addresses that are not this machine and not let through, and only while on.
    #[test]
    fn blocking_works_on_the_open_web() {
        let allowed = BTreeSet::from(["let.test".to_string()]);
        assert!(blocks_on(true, "https://news.test/a", &allowed));
        assert!(!blocks_on(false, "https://news.test/a", &allowed));
        assert!(!blocks_on(true, "https://let.test/", &allowed));
        assert!(!blocks_on(true, "http://localhost:3000/", &allowed));
        assert!(!blocks_on(true, "http://127.0.0.1:3000/", &allowed));
        assert!(!blocks_on(true, "data:text/html,x", &allowed));
        assert!(!blocks_on(true, "about:blank", &allowed));
    }

    /// The kept sites are read as lower case hosts, and anything else in the file is left out.
    #[test]
    fn kept_sites_are_hosts() {
        let sites = allowed_from(r#"["A.test", " ", 3, "b.test"]"#);
        assert_eq!(
            sites.into_iter().collect::<Vec<_>>(),
            vec!["a.test".to_string(), "b.test".to_string()]
        );
        assert!(allowed_from("not json").is_empty());
    }
}
