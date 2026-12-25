//! What both ends of a connection share.

use std::fmt;
use std::time::Duration;

use iroh::endpoint::{Builder, RecvStream, SendStream, presets};
use iroh::{Endpoint, RelayConfig, RelayMode, RelayUrl};
use percent_encoding::percent_decode_str;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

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

/// Writes the `address` of a relay and the `password` it asks for, empty when it asks for none, as the one address [`crate::Door`] and [`crate::Way`] take. An address without a scheme is taken as `https://`.
///
/// # Errors
///
/// Fails when `address` is more or less than the name of a relay reached over `https`.
pub fn relay(address: &str, password: &str) -> Result<String, Error> {
    let full = if address.contains("://") {
        address.to_owned()
    } else {
        format!("https://{address}")
    };
    let relay: RelayUrl = full.parse().map_err(Error::new)?;
    let mut url = (*relay).clone();
    let plain = url.scheme() == "https"
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    let wrong = || Error::new("the relay's address must be like https://relay.example.com");
    if !plain {
        return Err(wrong());
    }
    url.set_password((!password.is_empty()).then_some(password))
        .map_err(|()| wrong())?;
    Ok(url.to_string())
}

/// Reads an address of [`relay`] into where the relay is and the password it asks for.
///
/// # Errors
///
/// Fails when `relay` is no address.
fn read_relay(relay: &str) -> Result<RelayConfig, Error> {
    let relay: RelayUrl = relay.parse().map_err(Error::new)?;
    let mut url = (*relay).clone();
    let password = url.password().map(|password| {
        percent_decode_str(password)
            .decode_utf8_lossy()
            .into_owned()
    });
    let _ = url.set_password(None);
    let config = RelayConfig::from(RelayUrl::from(url));
    Ok(match password {
        Some(password) => config.with_auth_token(password),
        None => config,
    })
}

/// Settings for an endpoint that uses `relay`, an address of [`relay`], and no other service, so that nothing about it is published; and where the relay is.
///
/// # Errors
///
/// Fails when `relay` is no address.
pub(crate) fn endpoint(relay: &str) -> Result<(Builder, RelayUrl), Error> {
    let relay = read_relay(relay)?;
    let url = relay.url.clone();
    let builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Custom(relay.into()));
    Ok((builder, url))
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

/// Tests for the address of a relay.
#[cfg(test)]
mod tests {
    use super::*;

    /// A password goes into the address of a relay and comes out of it as it was, whatever it holds.
    #[test]
    fn a_password_survives_the_address() {
        let written = relay("relay.example.com", "a/b @:%é").unwrap();
        assert!(written.starts_with("https://:") && written.ends_with("@relay.example.com/"));
        let read = read_relay(&written).unwrap();
        assert_eq!(read.auth_token.as_deref(), Some("a/b @:%é"));
        assert_eq!(read.url.to_string(), "https://relay.example.com/");
        assert_eq!(
            relay("https://relay.example.com", "").unwrap(),
            "https://relay.example.com/"
        );
    }

    /// What is not the address of a relay is refused.
    #[test]
    fn what_is_no_relay_is_refused() {
        for address in [
            "",
            "http://relay.example.com",
            "relay.example.com/path",
            "me:secret@relay.example.com",
            "two words",
        ] {
            assert!(relay(address, "").is_err(), "{address}");
        }
    }
}
