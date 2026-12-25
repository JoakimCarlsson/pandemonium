//! Lets phones on other networks reach a server: its [`Door`] and the phone are joined by an encrypted connection, straight between the two when their networks allow it and through a relay when they do not.
//!
//! What travels is the plain TCP stream of the port phones connect to, so the same protocol is spoken over it as on the local network. The phone's end is in the `pandemonium-mobile` repository.

mod door;
mod link;

pub use door::{Door, Standing};
pub use link::{Error, new_secret, relay};
