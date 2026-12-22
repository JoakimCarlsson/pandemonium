//! Scripts the helper runs inside pages, whose answers come back through the console.
//!
//! The engine runs a script without handing its value back, so a script writes
//! its value as one console message that starts with a prefix only this
//! process knows. The page listener recognises the prefix and keeps the
//! message out of the engine's log. A page cannot forge an answer without
//! knowing the prefix.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use serde_json::Value;

thread_local! {
    /// The secret part of the prefix, chosen once for this process.
    static SECRET: u64 = RandomState::new().build_hasher().finish();
}

/// The text every answer message starts with.
fn prefix() -> String {
    SECRET.with(|secret| format!("pm-answer-{secret:016x}:"))
}

/// A script that evaluates the expression `expression` and sends its value, as JSON, as the answer named `kind`; an expression that throws sends `null`.
#[must_use]
pub fn answering(kind: &str, expression: &str) -> String {
    let tag = format!("{}{kind}:", prefix());
    let tag = serde_json::to_string(&tag).unwrap_or_default();
    format!(
        "(() => {{ let value = null; try {{ value = ({expression}); }} catch (_) {{ value = null; }} console.debug({tag} + JSON.stringify(value === undefined ? null : value)); }})()"
    )
}

/// The kind and the value of the answer `message` carries, or nothing when the message is not an answer of this process.
#[must_use]
pub fn parse(message: &str) -> Option<(String, Value)> {
    let rest = message.strip_prefix(prefix().as_str())?;
    let (kind, json) = rest.split_once(':')?;
    let value = serde_json::from_str(json).ok()?;
    Some((kind.to_string(), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message written the way a script writes it parses back to its kind and value.
    #[test]
    fn answers_round_trip() {
        let message = format!("{}copy:{{\"text\":\"a\"}}", prefix());
        let (kind, value) = parse(&message).expect("an answer");
        assert_eq!(kind, "copy");
        assert_eq!(value["text"], "a");
    }

    /// A message without the secret prefix is not an answer.
    #[test]
    fn other_messages_are_not_answers() {
        assert!(parse("pm-answer-0000000000000000:copy:null").is_none());
        assert!(parse("hello").is_none());
    }
}
