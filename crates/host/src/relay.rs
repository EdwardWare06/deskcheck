//! Keeping the session reachable through a relay, for students who can't
//! reach this computer directly. Runs beside the local server: students on
//! the same network still connect directly, and both kinds of connection
//! reach the same session.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use deskcheck_relay::client::{self, LinkError, SecureLink};
use futures_util::StreamExt;
use serde::Serialize;
use ts_rs::TS;

use crate::server::{self, ServerState};

#[derive(Debug, Clone)]
pub struct RelayConfig {
    /// As an instructor or IT would write it, e.g. `relay.example.edu`.
    pub address: String,
    /// This computer's secret for the relay; the same key gets a code back
    /// after a restart. Keep it stable per installation.
    pub key: String,
    /// Required by relays that only serve their own instructors.
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export)]
pub enum RelayStatus {
    /// No relay is configured.
    Off,
    Connecting,
    /// Students anywhere can join through the relay.
    Connected,
    /// Not connected; trying again.
    Retrying { problem: String },
    /// The relay turned this computer away; trying again won't help.
    Refused { problem: String },
}

pub(crate) type SharedStatus = Arc<Mutex<RelayStatus>>;

fn set(status: &SharedStatus, value: RelayStatus) {
    let mut current = status.lock().expect("relay status");
    if *current != value {
        tracing::info!(status = ?value, "relay");
        *current = value;
    }
}

fn backoff(failures: u32) -> Duration {
    Duration::from_secs(1u64 << failures.min(5)).min(Duration::from_secs(30))
}

fn problem(e: &LinkError) -> String {
    match e {
        LinkError::Taken => "Another computer is using this join code on the relay.".into(),
        LinkError::Busy => "The relay is full right now.".into(),
        LinkError::Unauthorized => "The relay only accepts registered instructors, and this computer's relay token is missing or wrong.".into(),
        LinkError::BadAddress => "The relay address isn't valid.".into(),
        _ => "Can't reach the relay.".into(),
    }
}

pub(crate) fn spawn(config: RelayConfig, code: String, state: ServerState, status: SharedStatus) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        set(&status, RelayStatus::Connecting);
        let mut failures = 0u32;
        loop {
            match client::register(&config.address, &code, &config.key, config.token.as_deref()).await {
                Ok(mut registration) => {
                    failures = 0;
                    set(&status, RelayStatus::Connected);
                    let e = loop {
                        match registration.next_ticket().await {
                            Ok(ticket) => accept(&config.address, ticket, &code, &state),
                            Err(e) => break e,
                        }
                    };
                    tracing::warn!(error = %e, "lost the relay");
                    set(&status, RelayStatus::Retrying { problem: "Lost the connection to the relay.".into() });
                }
                Err(e @ (LinkError::Unauthorized | LinkError::BadAddress)) => {
                    tracing::warn!(error = %e, "the relay refused this host");
                    set(&status, RelayStatus::Refused { problem: problem(&e) });
                    return;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "couldn't register with the relay");
                    failures += 1;
                    set(&status, RelayStatus::Retrying { problem: problem(&e) });
                }
            }
            tokio::time::sleep(backoff(failures)).await;
        }
    })
}

/// Picks up one student announced by the relay.
fn accept(address: &str, ticket: String, code: &str, state: &ServerState) {
    let (address, code, state) = (address.to_owned(), code.to_owned(), state.clone());
    tokio::spawn(async move {
        match client::accept(&address, &ticket, &code).await {
            Ok(SecureLink { sink, stream }) => {
                // A decryption failure ends the connection like a disconnect;
                // the student reconnects with a fresh handshake.
                let incoming = stream.take_while(|r| std::future::ready(r.is_ok())).filter_map(|r| std::future::ready(r.ok()));
                server::serve(state, sink, incoming).await;
            }
            Err(e) => tracing::warn!(error = %e, "couldn't accept a student through the relay"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_back_off_to_half_a_minute() {
        assert_eq!(backoff(0), Duration::from_secs(1));
        assert_eq!(backoff(3), Duration::from_secs(8));
        assert_eq!(backoff(40), Duration::from_secs(30));
    }
}
