//! What phones on other networks connect to.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use iroh::endpoint::{Incoming, RelayStatus};
use iroh::{Endpoint, SecretKey, Watcher};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

use crate::link::{Error, PROTOCOL, endpoint, join, part, runtime};

/// How long the relay has to answer before it is said not to.
const PATIENCE: Duration = Duration::from_secs(10);

/// How a door stands with its relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It has not connected to it yet.
    Connecting,
    /// Phones find it there.
    Connected,
    /// It cannot connect to it, for this reason, and tries again.
    Failed(String),
}

/// Lets phones on other networks connect to a port of this machine, until it is dropped.
///
/// Anyone who knows the key can knock, so the port must check who it lets in.
#[derive(Debug)]
pub struct Door {
    /// The key phones ask for.
    key: String,
    /// How it stands with its relay.
    standing: Arc<Mutex<Standing>>,
    /// What is connected to, taken when it is closed.
    held: Option<(Runtime, Endpoint)>,
}

/// Joins each stream of the connection `incoming` to `port` of this machine.
async fn admit(incoming: Incoming, port: u16) {
    let Ok(connection) = incoming.await else {
        return;
    };
    while let Ok((send, receive)) = connection.accept_bi().await {
        tokio::spawn(async move {
            if let Ok(near) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await {
                join(near, send, receive).await;
            }
        });
    }
}

/// How a door stands with the relay `relays` holds, if any.
fn standing_with(relays: &[RelayStatus]) -> Standing {
    let Some(relay) = relays.first() else {
        return Standing::Connecting;
    };
    if relay.is_connected() {
        Standing::Connected
    } else if relay.auth_denied_reason().is_some() {
        Standing::Failed("it refused the password or this address".to_owned())
    } else {
        relay.last_error().map_or(Standing::Connecting, |error| {
            Standing::Failed(error.to_string())
        })
    }
}

/// Keeps how `endpoint` stands with its relay in `standing`, calling `changed` after each change. A failure stands while the relay is tried again.
async fn watch(endpoint: Endpoint, standing: Arc<Mutex<Standing>>, changed: impl Fn()) {
    let mut relays = endpoint.home_relay_status();
    loop {
        let heard = tokio::time::timeout(PATIENCE, relays.updated()).await;
        let next = match heard {
            Ok(Ok(relays)) => Some(standing_with(&relays)),
            Ok(Err(_)) => return,
            Err(_) => None,
        };
        let mut held = standing.lock().unwrap_or_else(PoisonError::into_inner);
        let next = match (next, &*held) {
            (None, Standing::Connecting) => Standing::Failed("it does not answer".to_owned()),
            (None, _) | (Some(Standing::Connecting), Standing::Failed(_)) => continue,
            (Some(next), _) => next,
        };
        if *held != next {
            *held = next;
            drop(held);
            changed();
        }
    }
}

impl Door {
    /// Opens the way to `port` of this machine for phones that know the key of `secret`, waiting for them at `relay`, an address of [`crate::relay`]. A relay that does not answer is tried again for as long as the door is open. `changed` is called whenever [`Door::standing`] gives something else.
    ///
    /// # Errors
    ///
    /// Fails when `secret` or `relay` cannot be read or the network cannot be used.
    pub fn open(
        secret: &str,
        relay: &str,
        port: u16,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let secret: SecretKey = secret.parse().map_err(Error::new)?;
        let builder = endpoint(relay)?;
        let runtime = runtime()?;
        let endpoint = runtime
            .block_on(
                builder
                    .secret_key(secret)
                    .alpns(vec![PROTOCOL.to_vec()])
                    .bind(),
            )
            .map_err(Error::new)?;
        let waiting = endpoint.clone();
        runtime.spawn(async move {
            while let Some(incoming) = waiting.accept().await {
                tokio::spawn(admit(incoming, port));
            }
        });
        let standing = Arc::new(Mutex::new(Standing::Connecting));
        runtime.spawn(watch(endpoint.clone(), standing.clone(), changed));
        Ok(Self {
            key: endpoint.id().to_string(),
            standing,
            held: Some((runtime, endpoint)),
        })
    }

    /// The key a phone finds the door by and makes sure of it with.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// How the door stands with its relay now.
    pub fn standing(&self) -> Standing {
        self.standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Door {
    /// Closes the door and the connections through it.
    fn drop(&mut self) {
        if let Some((runtime, endpoint)) = self.held.take() {
            part(runtime, endpoint);
        }
    }
}
