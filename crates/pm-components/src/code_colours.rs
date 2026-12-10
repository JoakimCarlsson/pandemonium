//! The syntax colours of a block of code in markdown: its text read by the grammar of the language its fence names, kept for the blocks coloured lately so a block drawn again is not read again.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex};

use pm_treesitter::{Syntax, registry};

use crate::theme::Role;
use crate::viewer::kind_role;

/// How many blocks keep their colours before all are worked out afresh.
const KEPT: usize = 256;

/// The stretches of a block's text that are coloured, as byte ranges, each with its colour.
pub(crate) type Colours = Arc<Vec<(Range<usize>, Role)>>;

/// The colours of the blocks coloured lately, by a fingerprint of the language and the text.
static PAINTED: LazyLock<Mutex<HashMap<u64, Colours>>> = LazyLock::new(Default::default);

thread_local! {
    /// How many grammars have been loaded, read by every block coloured so each is composed again when a grammar arrives.
    static LOADED: rustle::State<u64> = rustle::mutable_state(0);
}

/// Tells the blocks of code that a grammar was loaded, so those it answers to are coloured.
pub(crate) fn grammar_loaded() {
    LOADED.with(|loaded| loaded.set(loaded.get() + 1));
}

/// The coloured stretches of `text`, code written in `language`, in order; none when no grammar answering to `language` is loaded, which asks for one to be loaded and composes the reader again once one is.
pub(crate) fn colours(language: &str, text: &str) -> Colours {
    LOADED.with(|loaded| loaded.get());
    let name = language.split_whitespace().next().unwrap_or_default();
    let Some(grammar) = (!name.is_empty()).then(|| registry::find(name)).flatten() else {
        return Colours::default();
    };
    let mut hasher = DefaultHasher::new();
    grammar.name().hash(&mut hasher);
    text.hash(&mut hasher);
    let key = hasher.finish();
    if let Some(kept) = PAINTED.lock().ok().and_then(|held| held.get(&key).cloned()) {
        return kept;
    }
    let found: Colours = Arc::new(
        Syntax::parse(grammar, text)
            .map(|syntax| {
                syntax
                    .highlights(text, 0..text.len())
                    .into_iter()
                    .filter_map(|highlight| Some((highlight.range, kind_role(highlight.kind)?)))
                    .collect()
            })
            .unwrap_or_default(),
    );
    if let Ok(mut held) = PAINTED.lock() {
        if held.len() >= KEPT {
            held.clear();
        }
        held.insert(key, found.clone());
    }
    found
}
