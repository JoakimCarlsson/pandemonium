//! The zoom of a page: the steps a request moves through, and the reports of the zoom that results.
//!
//! A page keeps the zoom the reader chose across navigations. The engine
//! remembers zoom per site, which the helper overrides: the window holds the
//! reader's zoom per site and sends it back with `SetZoom`.

use hermit_engine::embed;
use pm_browser::wire::{Event, ZoomAction};

use crate::control::Reporter;
use crate::{engine, state};

/// The zoom factors a zoom request steps through.
const STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

/// How far a factor may be from a step and still count as being on it.
const TOLERANCE: f64 = 0.001;

/// The zoom factor `action` leads to from `now`: the next step up or down, or 1 to reset.
#[must_use]
pub fn next_factor(action: ZoomAction, now: f64) -> f64 {
    match action {
        ZoomAction::Reset => 1.0,
        ZoomAction::In => STEPS
            .iter()
            .copied()
            .find(|step| *step > now + TOLERANCE)
            .unwrap_or(STEPS[STEPS.len() - 1]),
        ZoomAction::Out => STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < now - TOLERANCE)
            .unwrap_or(STEPS[0]),
    }
}

/// Tells the window the zoom `page` has.
pub fn report(reporter: &Reporter, page: u32) {
    let factor = state::with(page, |state| state.zoom);
    reporter.send(&Event::Zoomed {
        page,
        factor: factor as f32,
    });
}

/// Zooms `page` to `factor`, keeps it there across navigations and reports it. A factor that is not above zero is ignored.
pub fn set(reporter: &Reporter, page: u32, factor: f64) {
    if !(factor.is_finite() && factor > 0.0) {
        return;
    }
    state::with(page, |state| state.zoom = factor);
    embed::set_zoom_factor(engine::id(page), factor);
    report(reporter, page);
}

/// Carries out a zoom request on `page`.
pub fn request(reporter: &Reporter, page: u32, action: ZoomAction) {
    let now = state::with(page, |state| state.zoom);
    set(reporter, page, next_factor(action, now));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In and out move one step, stay at the ends, and reset goes to 100%.
    #[test]
    fn steps_move_one_at_a_time() {
        assert_eq!(next_factor(ZoomAction::In, 1.0), 1.1);
        assert_eq!(next_factor(ZoomAction::Out, 1.0), 0.9);
        assert_eq!(next_factor(ZoomAction::In, 5.0), 5.0);
        assert_eq!(next_factor(ZoomAction::Out, 0.25), 0.25);
        assert_eq!(next_factor(ZoomAction::Reset, 3.0), 1.0);
    }

    /// A factor between steps goes to the nearest step in the direction asked.
    #[test]
    fn off_step_factors_round_in_the_direction() {
        assert_eq!(next_factor(ZoomAction::In, 1.05), 1.1);
        assert_eq!(next_factor(ZoomAction::Out, 1.05), 1.0);
    }
}
