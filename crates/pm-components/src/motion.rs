//! How things move: what floats over the screen fades and slides into place when it
//! appears, and the rows of a list slide to their new places when rows come, go or move,
//! unless motion is turned off below, as snapshots turn it off to draw everything at rest.

use rustle::{
    CompositionLocal, LazyContent, Modifier, launched_effect, remember_animatable, tween,
};

/// How long something takes to move in, in milliseconds.
const ENTER_MS: u64 = 140;

/// How far something slides as it moves in, in logical pixels.
const ENTER_SLIDE: f32 = 4.0;

/// How long the rows of a list take to slide to their new places, in milliseconds.
const SLIDE_MS: u64 = 180;

/// Whether what is composed below moves; snapshots compose without motion.
static LOCAL_MOTION: CompositionLocal<bool> = CompositionLocal::new(|| true);

/// Composes `content` with motion on when `on`, and with everything drawn at rest otherwise.
pub fn provide_motion<R>(on: bool, content: impl FnOnce() -> R) -> R {
    LOCAL_MOTION.provide(on, content)
}

/// `content` with its rows sliding to their new places when rows are inserted, removed or
/// reordered, while motion is on.
pub fn sliding_rows(content: LazyContent) -> LazyContent {
    if LOCAL_MOTION.current() {
        content.animate_item(tween(SLIDE_MS))
    } else {
        content
    }
}

/// Emits `content` fading in and sliding the last few pixels into place the first time it
/// is composed, or at rest at once when motion is off.
#[track_caller]
pub fn entering(content: impl FnOnce()) {
    let moving = LOCAL_MOTION.current();
    let shown = remember_animatable(if moving { 0.0_f32 } else { 1.0 });
    let fade = shown.clone();
    launched_effect((), move |scope| async move {
        fade.animate_to(&scope, 1.0, tween(ENTER_MS)).await;
    });
    let progress = shown.value();
    let modifier = if progress >= 1.0 {
        Modifier::new()
    } else {
        Modifier::new()
            .alpha(progress)
            .offset(0.0, -ENTER_SLIDE * (1.0 - progress))
    };
    rustle::stack_with(modifier, content);
}
