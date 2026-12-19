//! Rating a reply: the thumbs on an agent's reply show when the pointer is over it, and a press
//! on one rates the reply and fills the thumb.

use crate::app::headless::Rig;
use crate::snapshot::Shot;
use pm_components::areas::ChatEvent;
use pm_components::state::Page;
use pm_components::target::Target;

/// Pressing the thumb down of an agent's reply, once the pointer brought the reply's buttons
/// up, rates the reply bad, and pressing the thumb up then rates it good.
#[test]
fn a_reply_is_rated_by_its_thumbs() {
    let mut rig = Rig::shot(Shot::Workspace);
    let (session, index) = rig.state(|state| {
        let Page::Session(session) = state.page else {
            panic!("the workspace opens on a session");
        };
        let messages = &state.sessions[session].messages;
        let index = (0..messages.len())
            .rev()
            .find(|&index| !messages[index].from_user && state.sessions[session].turn_of(index) > 0)
            .expect("a reply");
        (session, index)
    });
    let down = Target::Chat(ChatEvent::Rate(index, false));
    let up = Target::Chat(ChatEvent::Rate(index, true));
    let copy = Target::Chat(ChatEvent::Copy(index));
    for _ in 0..40 {
        if rig.drawn(down) {
            break;
        }
        rig.wheel(-120.0);
        rig.wait(50);
    }
    if rig.drawn(copy) {
        rig.move_to(rig.center(copy));
    }
    assert!(rig.drawn(down), "the thumbs of the reply are drawn");
    rig.click_on(down);
    assert_eq!(
        rig.state(|state| state.sessions[session].messages[index].rated),
        Some(false)
    );
    rig.click_on(up);
    assert_eq!(
        rig.state(|state| state.sessions[session].messages[index].rated),
        Some(true)
    );
}
