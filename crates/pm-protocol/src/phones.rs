//! What a window is told of the phones paired with a server.

use serde::{Deserialize, Serialize};

/// Whether phones may connect to a server, and the ones paired with it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PhoneAccess {
    /// Whether the server listens for phones.
    pub allowed: bool,
    /// The addresses phones reach it at, each as `host:port`; empty while it does not listen or the machine is on no network.
    #[serde(default)]
    pub addresses: Vec<String>,
    /// The phones paired with it, the first paired first.
    #[serde(default)]
    pub phones: Vec<Phone>,
    /// Why the server cannot listen for phones although it should, when it cannot.
    #[serde(default)]
    pub problem: Option<String>,
}

/// A phone paired with a server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Phone {
    /// The number it is forgotten by.
    pub id: u64,
    /// What it calls itself.
    pub name: String,
    /// When it was paired, in milliseconds since the epoch.
    pub paired: u64,
    /// When it last connected, in milliseconds since the epoch.
    pub seen: u64,
    /// Whether it is connected now.
    #[serde(default)]
    pub connected: bool,
}
