//! The server's end.

use std::net::Ipv4Addr;

use iroh::endpoint::Incoming;
use iroh::{Endpoint, SecretKey};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

use crate::link::{Error, PROTOCOL, endpoint, join, part, read_relay, runtime};

/// Lets phones on other networks connect to a port of this machine, until it is dropped.
///
/// Anyone who knows the key can knock, so the port must check who it lets in.
#[derive(Debug)]
pub struct Door {
    /// The key phones ask for.
    key: String,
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

impl Door {
    /// Opens the way to `port` of this machine for phones that know the key of `secret`, waiting for them at `relay`. A relay that does not answer is tried again for as long as the door is open.
    ///
    /// # Errors
    ///
    /// Fails when `secret` or `relay` cannot be read or the network cannot be used.
    pub fn open(secret: &str, relay: &str, port: u16) -> Result<Self, Error> {
        let secret: SecretKey = secret.parse().map_err(Error::new)?;
        let relay = read_relay(relay)?;
        let runtime = runtime()?;
        let endpoint = runtime
            .block_on(
                endpoint(relay)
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
        Ok(Self {
            key: endpoint.id().to_string(),
            held: Some((runtime, endpoint)),
        })
    }

    /// The key a phone finds the door by and makes sure of it with.
    pub fn key(&self) -> &str {
        &self.key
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
