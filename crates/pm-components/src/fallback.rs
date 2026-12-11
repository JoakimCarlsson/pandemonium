//! The small notices in a conversation about which model answers its turn: that the turn moved to a backup model because the model of a slot kept failing, and how a small model rated the prompt when the turn was routed.

use crate::theme;
use crate::theme::Role;
use rustle::Modifier;
use rustle::phosphor;
use rustle::{Alignment, Arrangement};

use crate::parts::{clipped, glyph};

/// What became of the model that failed, in a few words, as `reason`, the provider's first line, says: overloaded, rate limited, not to be had, or failing.
pub fn cause(reason: &str) -> &'static str {
    let reason = reason.to_lowercase();
    if reason.contains("overload") || reason.contains("529") {
        "was overloaded"
    } else if reason.contains("rate limit") || reason.contains("429") {
        "was rate limited"
    } else if reason.contains("not found")
        || reason.contains("unavailable")
        || reason.contains("404")
        || reason.contains("503")
    {
        "could not be reached"
    } else {
        "kept failing"
    }
}

/// What the notice says: the backup `to` asked now, and what became of `from`, as `reason` says.
pub fn fallback_words(from: &str, to: &str, reason: &str) -> String {
    format!("Switched to {to}: {from} {}", cause(reason))
}

/// Emits the notice that the rest of the turn asks `to` because `from` failed for `reason`: one muted line with a bolt before it.
pub fn fallback_notice(from: &str, to: &str, reason: &str) {
    let words = fallback_words(from, to, reason);
    let padded = Modifier::new().padding_xy(theme::sp(1), theme::sp(0.5));
    rustle::row_arranged(
        padded,
        Arrangement::SpacedBy(theme::sp(1.5)),
        Alignment::Center,
        move || {
            glyph(phosphor::LIGHTNING, 3.5, Role::Warning);
            clipped(words, 12, Role::Muted);
        },
    );
}

/// What the routing notice says: whether the prompt was rated `routine`, and the `model` that answers it.
pub fn routed_words(routine: bool, model: &str) -> String {
    let rated = if routine { "Routine" } else { "Harder" };
    format!("{rated} request · answered by {model}")
}

/// Emits the notice that a small model rated the prompt `routine` or not and `model` answers it: one muted line with a path before it.
pub fn routed_notice(routine: bool, model: &str) {
    let words = routed_words(routine, model);
    let padded = Modifier::new().padding_xy(theme::sp(1), theme::sp(0.5));
    rustle::row_arranged(
        padded,
        Arrangement::SpacedBy(theme::sp(1.5)),
        Alignment::Center,
        move || {
            glyph(phosphor::PATH, 3.5, Role::Subtle);
            clipped(words, 12, Role::Muted);
        },
    );
}

#[cfg(test)]
/// Tests for the words of the notices.
mod tests {
    use super::*;

    /// The notice names the backup and says what became of the model that failed.
    #[test]
    fn the_notice_says_what_happened() {
        assert_eq!(
            fallback_words(
                "claude-opus-4-5",
                "openai/gpt-5",
                "provider returned 529: overloaded"
            ),
            "Switched to openai/gpt-5: claude-opus-4-5 was overloaded"
        );
        assert_eq!(cause("HTTP 429 Too Many Requests"), "was rate limited");
        assert_eq!(cause("model not found"), "could not be reached");
        assert_eq!(cause("internal error"), "kept failing");
    }

    /// The routing notice says how the prompt was rated and which model answers it.
    #[test]
    fn the_routing_notice_names_the_model() {
        assert_eq!(
            routed_words(true, "claude-sonnet-5-5"),
            "Routine request · answered by claude-sonnet-5-5"
        );
        assert_eq!(
            routed_words(false, "claude-opus-5-5"),
            "Harder request · answered by claude-opus-5-5"
        );
    }
}
