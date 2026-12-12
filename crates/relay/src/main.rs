//! `deskcheck-relay`: run a relay. See `docs/RELAY.md`.
//!
//! ```text
//! deskcheck-relay [--listen ADDR]
//! ```
//!
//! `ADDR` defaults to `0.0.0.0:$PORT`, or `0.0.0.0:8080` without `PORT`.
//! Set `DESKCHECK_RELAY_TOKEN` to accept only hosts that know the token, and
//! `RUST_LOG` (e.g. `info`, `debug`) for more or less logging.

use std::net::SocketAddr;

use deskcheck_relay::server::{Config, router};

#[tokio::main]
async fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "deskcheck_relay=info".into()),
        )
        .init();

    let listen = match listen_address() {
        Ok(addr) => addr,
        Err(message) => {
            eprintln!("deskcheck-relay: {message}");
            eprintln!("usage: deskcheck-relay [--listen ADDR]");
            return std::process::ExitCode::from(2);
        }
    };
    let config = Config {
        host_token: std::env::var("DESKCHECK_RELAY_TOKEN").ok().filter(|t| !t.is_empty()),
        ..Config::default()
    };
    let listener = match tokio::net::TcpListener::bind(listen).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("deskcheck-relay: couldn't listen on {listen}: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    tracing::info!(%listen, token = config.host_token.is_some(), "relay listening");
    // No graceful shutdown: connections are long-lived WebSockets, and both
    // ends reconnect on their own, so stopping at once is the kind choice.
    if let Err(e) = axum::serve(listener, router(config)).await {
        eprintln!("deskcheck-relay: {e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

fn listen_address() -> Result<SocketAddr, String> {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next(), args.next()) {
        (None, _, _) => {
            let port = std::env::var("PORT").ok().and_then(|p| p.parse::<u16>().ok()).unwrap_or(8080);
            Ok(SocketAddr::from(([0, 0, 0, 0], port)))
        }
        (Some("--listen"), Some(addr), None) => addr.parse().map_err(|_| format!("{addr} isn't an address like 0.0.0.0:8080")),
        (Some(other), _, _) => Err(format!("unexpected argument {other}")),
    }
}
