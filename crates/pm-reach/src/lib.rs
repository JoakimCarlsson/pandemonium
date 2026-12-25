//! Reaches a server from another network: the server's [`Door`] and the phone's [`Way`] to it are joined by an encrypted connection, straight between the two when their networks allow it and through a relay when they do not.
//!
//! What travels is the plain TCP stream of the port phones connect to, so both ends speak the same protocol over it as on the local network.

mod door;
mod link;
#[cfg(target_os = "android")]
mod native;
mod way;

pub use door::{Door, Standing};
pub use link::{Error, new_secret, relay};
pub use way::{Route, Way};
