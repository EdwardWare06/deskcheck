//! The Deskcheck relay, for networks where students can't reach the
//! instructor's computer directly (campus Wi-Fi with client isolation, or
//! students on another network).
//!
//! Everything is an ordinary WebSocket over HTTPS, so it passes networks that
//! block VPNs and peer-to-peer traffic.
//!
//! 1. The host registers its join code: `GET /v1/host?code=…&key=…`. That
//!    WebSocket stays open as a control channel.
//! 2. A student asks for the code: `GET /v1/join?code=…`. The relay holds the
//!    student's socket and tells the host about it with a one-time ticket.
//! 3. The host opens `GET /v1/accept?ticket=…`, and the relay pipes the two
//!    sockets together until either side closes.
//!
//! Student and host then run a Noise handshake through the pipe
//! ([`secure`]), so the relay forwards only ciphertext. It stores nothing.
//!
//! Features: `client` for connecting to a relay (host and student), `server`
//! for running one.

pub mod secure;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

use serde::{Deserialize, Serialize};

pub const HOST_PATH: &str = "/v1/host";
pub const JOIN_PATH: &str = "/v1/join";
pub const ACCEPT_PATH: &str = "/v1/accept";

/// Largest frame on a relayed connection: one Noise message.
pub const MAX_FRAME: usize = 65_535;

/// How often the host pings the relay on its control channel; the relay
/// drops a control channel that has been silent for [`CONTROL_TIMEOUT_SECS`].
pub const CONTROL_PING_SECS: u64 = 20;
pub const CONTROL_TIMEOUT_SECS: u64 = 60;

/// Messages on the host's control channel (JSON text frames).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    /// Relay to host: the code is registered.
    Ready,
    /// Relay to host: a student is waiting; open [`ACCEPT_PATH`] with this ticket.
    Incoming { ticket: String },
    /// Host to relay, answered with `Pong`.
    Ping,
    Pong,
}

/// The WebSocket base URL for a relay address as an instructor or IT would
/// write it: `relay.example.edu`, `https://relay.example.edu/`, or
/// `http://localhost:8080` for testing. Returns `None` for anything else.
pub fn ws_base(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches('/');
    let (scheme, rest) = match address.split_once("://") {
        Some(("https" | "wss", rest)) => ("wss", rest),
        Some(("http" | "ws", rest)) => ("ws", rest),
        Some(_) => return None,
        None => ("wss", address),
    };
    let valid = !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '/' | '[' | ']'));
    valid.then(|| format!("{scheme}://{rest}"))
}

/// A random hex string with `bytes` bytes of entropy.
pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("OS random source");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_addresses_become_websocket_urls() {
        assert_eq!(ws_base("relay.example.edu").as_deref(), Some("wss://relay.example.edu"));
        assert_eq!(ws_base(" https://relay.example.edu/ ").as_deref(), Some("wss://relay.example.edu"));
        assert_eq!(ws_base("http://localhost:8080").as_deref(), Some("ws://localhost:8080"));
        assert_eq!(ws_base("wss://r.example.edu/deskcheck").as_deref(), Some("wss://r.example.edu/deskcheck"));
        assert_eq!(ws_base("ftp://relay.example.edu"), None);
        assert_eq!(ws_base("relay example"), None);
        assert_eq!(ws_base(""), None);
    }

    #[test]
    fn control_messages_are_tagged_json() {
        let text = serde_json::to_string(&Control::Incoming { ticket: "ab".into() }).unwrap();
        assert_eq!(text, r#"{"type":"incoming","ticket":"ab"}"#);
        assert_eq!(serde_json::from_str::<Control>(r#"{"type":"ping"}"#).unwrap(), Control::Ping);
    }
}
