//! The phone's end.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};

use iroh::endpoint::Connection;
use iroh::{Endpoint, EndpointAddr, PublicKey};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;

use crate::link::{Error, PROTOCOL, endpoint, join, part, runtime};

/// How what is sent travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Straight between the two machines.
    Direct,
    /// Through the relay, which cannot read it.
    Relayed,
}

/// The way to a server's door: a port of this machine whose connections come out at the server, until it is dropped.
#[derive(Debug)]
pub struct Way {
    /// The port of this machine.
    port: u16,
    /// The latest connection that was made.
    latest: Arc<Mutex<Option<Connection>>>,
    /// What connects, taken when it is closed.
    held: Option<(Runtime, Endpoint)>,
}

/// Carries `near` to `there` over a connection of its own, so that one that died with a network never holds up the next.
async fn carry(
    endpoint: Endpoint,
    there: EndpointAddr,
    near: TcpStream,
    latest: Arc<Mutex<Option<Connection>>>,
) {
    let Ok(connection) = endpoint.connect(there, PROTOCOL).await else {
        return;
    };
    *latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(connection.clone());
    if let Ok((send, receive)) = connection.open_bi().await {
        join(near, send, receive).await;
    }
    connection.close(0u8.into(), b"done");
}

impl Way {
    /// Opens a way to the door with `key`, which waits at `relay`, an address of [`crate::relay`]. The server is reached only once something connects to [`Way::port`].
    ///
    /// # Errors
    ///
    /// Fails when `key` or `relay` cannot be read or the network cannot be used.
    pub fn open(key: &str, relay: &str) -> Result<Self, Error> {
        let key: PublicKey = key.parse().map_err(Error::new)?;
        let (builder, relay) = endpoint(relay)?;
        let there = EndpointAddr::new(key).with_relay_url(relay);
        let runtime = runtime()?;
        let (endpoint, listener) = runtime.block_on(async {
            let endpoint = builder.bind().await.map_err(Error::new)?;
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                .await
                .map_err(Error::new)?;
            Ok::<_, Error>((endpoint, listener))
        })?;
        let port = listener.local_addr().map_err(Error::new)?.port();
        let latest = Arc::new(Mutex::new(None));
        let (from, kept) = (endpoint.clone(), latest.clone());
        runtime.spawn(async move {
            while let Ok((near, _)) = listener.accept().await {
                tokio::spawn(carry(from.clone(), there.clone(), near, kept.clone()));
            }
        });
        Ok(Self {
            port,
            latest,
            held: Some((runtime, endpoint)),
        })
    }

    /// The port of this machine that leads to the server.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// How the latest connection travels now, or nothing when there is none.
    pub fn route(&self) -> Option<Route> {
        let latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        let connection = latest
            .as_ref()
            .filter(|held| held.close_reason().is_none())?;
        connection
            .paths()
            .iter()
            .find(|path| path.is_selected())
            .map(|path| {
                if path.is_relay() {
                    Route::Relayed
                } else {
                    Route::Direct
                }
            })
    }
}

impl Drop for Way {
    /// Closes the port and the connections through it.
    fn drop(&mut self) {
        if let Some((runtime, endpoint)) = self.held.take() {
            part(runtime, endpoint);
        }
    }
}
