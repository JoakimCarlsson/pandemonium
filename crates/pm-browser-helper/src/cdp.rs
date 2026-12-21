//! Commands to a page's DevTools protocol that answer to a closure, and the routing of the events a page sends.
//!
//! The engine hands every DevTools message of a page to the page's view. A
//! message with an `id` answers a command sent through [`send`]; one with a
//! `method` is an event, which goes to the features that listen for it. Every
//! command of the helper takes its number from [`next_id`], so answers never
//! meet the wrong closure. Everything here runs on the engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use hermit_engine::embed::send_devtools_message;
use serde_json::{Value, json};

use crate::control::Reporter;
use crate::{capture, console, engine, pick};

/// What becomes of a command: its `result` object, or the engine's error message.
pub type Outcome = Result<Value, String>;

/// A closure waiting for the answer of one command.
type Reply = Box<dyn FnOnce(Outcome)>;

thread_local! {
    /// The closures waiting for answers, by page and message number.
    static WAITING: RefCell<HashMap<(u32, u64), Reply>> = RefCell::new(HashMap::new());
    /// The number of the next command.
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
}

/// The number the next command of any feature is sent under.
pub fn next_id() -> u64 {
    NEXT_ID.with(|next| next.replace(next.get() + 1))
}

/// Sends the command `method` with `params` to `page` and calls `reply` with its answer.
///
/// When the command cannot be handed to the engine, `reply` is called at once
/// with an error; when the page closes first, with an error from [`abandon`].
pub fn send(page: u32, method: &str, params: &Value, reply: impl FnOnce(Outcome) + 'static) {
    let id = next_id();
    let message = json!({ "id": id, "method": method, "params": params })
        .to_string()
        .into_bytes();
    WAITING.with(|waiting| waiting.borrow_mut().insert((page, id), Box::new(reply)));
    if !send_devtools_message(engine::id(page), &message) {
        let reply = WAITING.with(|waiting| waiting.borrow_mut().remove(&(page, id)));
        if let Some(reply) = reply {
            reply(Err("the page is not ready".to_string()));
        }
    }
}

/// Sends the command `method` with `params` to `page` and ignores the answer.
pub fn fire(page: u32, method: &str, params: &Value) {
    send(page, method, params, |_| {});
}

/// What an answer of the engine holds: the `result` object, or the error's message.
fn outcome_of(message: &Value) -> Outcome {
    if let Some(error) = message.get("error") {
        let text = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the command failed");
        return Err(text.to_string());
    }
    Ok(message.get("result").cloned().unwrap_or(Value::Null))
}

/// Handles a DevTools message of `page`: calls the closure an answer is for, or hands an event to the features that listen; returns whether the message was one of those.
pub fn dispatch(reporter: &Reporter, page: u32, message: &[u8]) -> bool {
    let Ok(parsed) = serde_json::from_slice::<Value>(message) else {
        return false;
    };
    if let Some(id) = parsed.get("id").and_then(Value::as_u64) {
        let reply = WAITING.with(|waiting| waiting.borrow_mut().remove(&(page, id)));
        return match reply {
            Some(reply) => {
                reply(outcome_of(&parsed));
                true
            }
            None => false,
        };
    }
    let Some(method) = parsed.get("method").and_then(Value::as_str) else {
        return false;
    };
    let params = parsed.get("params").unwrap_or(&Value::Null);
    console::heard(page, method, params);
    crate::browser_agent::heard(page, method, message);
    pick::heard(reporter, page, method, params);
    crate::passwords::heard(page, method, params);
    capture::heard(reporter, page, method, params);
    true
}

/// Fails every closure still waiting on `page`, which closed.
pub fn abandon(page: u32) {
    let replies: Vec<Reply> = WAITING.with(|waiting| {
        let mut waiting = waiting.borrow_mut();
        let keys: Vec<(u32, u64)> = waiting
            .keys()
            .filter(|key| key.0 == page)
            .copied()
            .collect();
        keys.iter().filter_map(|key| waiting.remove(key)).collect()
    });
    for reply in replies {
        reply(Err("the page closed".to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An error answer gives its message and a result answer gives its object.
    #[test]
    fn answers_are_results_or_errors() {
        let failed = json!({"id": 1, "error": {"message": "no such frame"}});
        assert_eq!(outcome_of(&failed), Err("no such frame".to_string()));
        let worked = json!({"id": 2, "result": {"data": "abc"}});
        assert_eq!(outcome_of(&worked).unwrap()["data"], "abc");
    }

    /// Message numbers only go up.
    #[test]
    fn numbers_increase() {
        let first = next_id();
        assert!(next_id() > first);
    }
}
