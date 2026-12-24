//! What both ends of a connection share.

use std::fmt;
use std::time::Duration;

use iroh::endpoint::{Builder, RecvStream, SendStream, presets};
use iroh::{Endpoint, RelayMode, RelayUrl};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

/// The relay used when no other is asked for: a public one, for trying this out. It must also tell each end the address its UDP packets come from, or no direct path is ever found.
pub const RELAY: &str = "https://use1-1.relay.n0.iroh.link./";

/// The name of what is spoken over a connection, which both ends must give.
pub(crate) const PROTOCOL: &[u8] = b"pandemonium/phones/1";

/// How long letting go of an endpoint may take before it is cut off.
const PARTING: Duration = Duration::from_secs(1);

/// Why a server could not be opened to, or reached from, another network.
#[derive(Debug)]
pub struct Error(String);

impl Error {
    /// The error saying `reason`.
    pub(crate) fn new(reason: impl fmt::Display) -> Self {
        Self(reason.to_string())
    }
}

impl fmt::Display for Error {
    /// Writes the reason.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Makes up the secret a server is known by, as hexadecimal.
pub fn new_secret() -> String {
    iroh::SecretKey::generate()
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Reads the address of a relay.
///
/// # Errors
///
/// Fails when `relay` is no address.
pub(crate) fn read_relay(relay: &str) -> Result<RelayUrl, Error> {
    relay.parse().map_err(Error::new)
}

/// Settings for an endpoint that uses `relay` and no other service, so that nothing about it is published.
pub(crate) fn endpoint(relay: RelayUrl) -> Builder {
    Endpoint::builder(presets::Minimal).relay_mode(RelayMode::custom([relay]))
}

/// The threads an endpoint runs on.
///
/// # Errors
///
/// Fails when they cannot be started.
pub(crate) fn runtime() -> Result<Runtime, Error> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("reach")
        .enable_all()
        .build()
        .map_err(Error::new)
}

/// Closes `endpoint`, telling those connected to it, and ends the threads of `runtime`, without waiting for either.
pub(crate) fn part(runtime: Runtime, endpoint: Endpoint) {
    std::thread::spawn(move || {
        runtime.block_on(async {
            let _ = tokio::time::timeout(PARTING, endpoint.close()).await;
        });
        runtime.shutdown_background();
    });
}

/// Copies between `near` and the stream made of `send` and `receive` until either direction ends, which ends both.
pub(crate) async fn join(near: TcpStream, mut send: SendStream, mut receive: RecvStream) {
    let _ = near.set_nodelay(true);
    let (mut read, mut write) = near.into_split();
    tokio::select! {
        _ = tokio::io::copy(&mut read, &mut send) => {}
        _ = tokio::io::copy(&mut receive, &mut write) => {}
    }
    let _ = send.finish();
    let _ = write.shutdown().await;
}
