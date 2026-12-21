//! What pages ask to use of the reader's machine: asked in the window, remembered per origin until the helper ends.
//!
//! The camera, the microphone, the location, notifications, the clipboard and
//! a few more are asked about; sharing the screen and anything unknown is
//! refused without a question. A question nobody answers is refused after
//! [`WAIT_MS`]. Everything here runs on the engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use hermit_engine::embed::{self, PermissionKind, PermissionReply, PermissionRequest};
use pm_browser::wire::Event;

use crate::address::origin_of;
use crate::control::Reporter;

/// How long a question may wait for the reader, in milliseconds.
const WAIT_MS: i64 = 120_000;

/// A question waiting for the reader.
struct Question {
    /// The window's page number.
    page: u32,
    /// The number the window knows the question by.
    id: u64,
    /// The engine's number for it, or nothing for one the engine cannot dismiss.
    engine: Option<u64>,
    /// What the answer is remembered under: the origin and each thing asked for.
    keys: Vec<String>,
    /// Every request the answer applies to, as a page that asks twice has both answered at once.
    replies: Vec<PermissionReply>,
}

thread_local! {
    /// The questions waiting for the reader.
    static OPEN: RefCell<Vec<Question>> = const { RefCell::new(Vec::new()) };
    /// What the reader answered, by origin and thing.
    static REMEMBERED: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
    /// The number of the next question.
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// The words for `kinds` as one phrase, or nothing when one of them is not to be asked about.
fn words_of(kinds: &[PermissionKind]) -> Option<String> {
    let askable = !kinds.is_empty()
        && kinds
            .iter()
            .all(|kind| !matches!(kind, PermissionKind::Other | PermissionKind::ScreenShare));
    askable.then(|| {
        kinds
            .iter()
            .map(|kind| kind.words())
            .collect::<Vec<_>>()
            .join(" and ")
    })
}

/// Handles a request of `page`: answers it from what the reader said before, or asks the window; returns whether it took charge, as it does unless the request is to be refused outright.
pub fn asked(reporter: &Reporter, page: u32, request: PermissionRequest) -> bool {
    let (Some(origin), Some(words)) = (origin_of(&request.origin), words_of(&request.kinds)) else {
        return false;
    };
    let keys: Vec<String> = request
        .kinds
        .iter()
        .map(|kind| format!("{origin}|{}", kind.words()))
        .collect();
    let remembered: Vec<Option<bool>> = REMEMBERED.with(|known| {
        let known = known.borrow();
        keys.iter().map(|key| known.get(key).copied()).collect()
    });
    if remembered.contains(&Some(false)) {
        request.reply.deny();
        return true;
    }
    if remembered.iter().all(|answer| *answer == Some(true)) {
        request.reply.allow();
        return true;
    }
    let joined = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        open.iter_mut()
            .find(|held| held.page == page && held.keys == keys)
            .map(|held| held.replies.push(request.reply.clone()))
            .is_some()
    });
    if joined {
        return true;
    }
    let id = NEXT.with(|next| next.replace(next.get() + 1));
    let engine = (request.id >> 63 == 0).then_some(request.id);
    OPEN.with(|open| {
        open.borrow_mut().push(Question {
            page,
            id,
            engine,
            keys,
            replies: vec![request.reply],
        });
    });
    reporter.send(&Event::PermissionAsked {
        page,
        id,
        origin,
        permission: words,
    });
    let waiting = reporter.clone();
    embed::post_later(WAIT_MS, move || settle(&waiting, id, false, false));
    true
}

/// Ends the question `id`: with `answered` the reader's `allow` is remembered and applied, otherwise the window is told it is no longer open and the page is refused.
fn settle(reporter: &Reporter, id: u64, allow: bool, answered: bool) {
    let question = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let at = open.iter().position(|held| held.id == id)?;
        Some(open.remove(at))
    });
    let Some(question) = question else { return };
    if answered {
        REMEMBERED.with(|known| {
            let mut known = known.borrow_mut();
            for key in &question.keys {
                known.insert(key.clone(), allow);
            }
        });
    } else {
        reporter.send(&Event::PermissionCancelled {
            page: question.page,
            id,
        });
    }
    for reply in &question.replies {
        if allow && answered {
            reply.allow();
        } else {
            reply.deny();
        }
    }
}

/// Applies the reader's answer to the question `id`.
pub fn answer(reporter: &Reporter, id: u64, allow: bool) {
    settle(reporter, id, allow, true);
}

/// Withdraws the question the engine numbered `engine`, which it no longer asks.
pub fn dismissed(reporter: &Reporter, page: u32, engine: u64) {
    let id = OPEN.with(|open| {
        open.borrow()
            .iter()
            .find(|held| held.page == page && held.engine == Some(engine))
            .map(|held| held.id)
    });
    if let Some(id) = id {
        settle(reporter, id, false, false);
    }
}

/// Withdraws every question of `page`, which moved on or closed.
pub fn forget(reporter: &Reporter, page: u32) {
    let ids: Vec<u64> = OPEN.with(|open| {
        open.borrow()
            .iter()
            .filter(|held| held.page == page)
            .map(|held| held.id)
            .collect()
    });
    for id in ids {
        settle(reporter, id, false, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Things asked together read as one phrase, and what is never asked has none.
    #[test]
    fn words_join_and_refuse() {
        assert_eq!(
            words_of(&[PermissionKind::Camera, PermissionKind::Microphone]).as_deref(),
            Some("camera and microphone")
        );
        assert_eq!(words_of(&[PermissionKind::ScreenShare]), None);
        assert_eq!(words_of(&[PermissionKind::Other]), None);
        assert_eq!(words_of(&[]), None);
    }
}
