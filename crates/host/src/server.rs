//! The student-facing WebSocket server. Each connection is two small tasks
//! (read, write) that shuttle messages to and from the session actor.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{IntoResponse, Json};
use axum::routing::get;
use deskcheck_protocol::{ClientMessage, MAX_MESSAGE_BYTES, STUDENT_WS_PATH, decode, encode};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde::Serialize;
use tokio::sync::mpsc;

use crate::session::{Input, Outgoing};

#[derive(Clone)]
pub(crate) struct ServerState {
    pub inbox: std::sync::mpsc::Sender<Input>,
    pub next_conn: Arc<AtomicU64>,
    pub info: Arc<ServerInfo>,
}

/// Public, non-sensitive facts about the session, for clients confirming they
/// found the right host.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ServerInfo {
    pub join_code: String,
    pub exam_title: String,
    pub protocol: u32,
}

pub(crate) fn router(state: ServerState) -> Router {
    Router::new()
        .route(STUDENT_WS_PATH, get(upgrade))
        .route("/v1/info", get(info))
        .with_state(state)
}

async fn info(State(state): State<ServerState>) -> impl IntoResponse {
    Json((*state.info).clone())
}

async fn upgrade(ws: WebSocketUpgrade, State(state): State<ServerState>) -> impl IntoResponse {
    ws.max_message_size(MAX_MESSAGE_BYTES).on_upgrade(move |socket| connection(socket, state))
}

async fn connection(socket: WebSocket, state: ServerState) {
    let (sink, stream) = socket.split();
    let sink = sink.with(|text: String| async move { Ok::<_, axum::Error>(Message::Text(text.into())) });
    // Binary frames are not part of the protocol; pings are answered by axum.
    let stream = stream
        .take_while(|frame| std::future::ready(matches!(frame, Ok(m) if !matches!(m, Message::Close(_)))))
        .filter_map(|frame| async move {
            match frame {
                Ok(Message::Text(text)) => Some(text.as_str().to_owned()),
                _ => None,
            }
        });
    serve(state, sink, stream).await;
}

/// One student connection, however it arrived (directly, or through the
/// relay): protocol messages as text, until `incoming` ends.
pub(crate) async fn serve<S, R>(state: ServerState, sink: S, incoming: R)
where
    S: Sink<String> + Send + 'static,
    R: Stream<Item = String>,
{
    let conn = state.next_conn.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::unbounded_channel::<Outgoing>();
    if state.inbox.send(Input::Connected { conn, tx }).is_err() {
        return;
    }

    let writer = tokio::spawn(async move {
        let mut sink = std::pin::pin!(sink);
        while let Some(out) = rx.recv().await {
            match out {
                Outgoing::Message(msg) => {
                    if sink.send(encode(&msg)).await.is_err() {
                        break;
                    }
                }
                Outgoing::Close => {
                    let _ = sink.close().await;
                    break;
                }
            }
        }
    });

    let mut incoming = std::pin::pin!(incoming);
    while let Some(text) = incoming.next().await {
        match decode::<ClientMessage>(&text) {
            Ok(msg) => {
                if state.inbox.send(Input::Message { conn, msg }).is_err() {
                    break;
                }
            }
            Err(e) => tracing::warn!(conn, error = %e, "dropped a malformed message"),
        }
    }

    let _ = state.inbox.send(Input::Disconnected { conn });
    writer.abort();
}

pub(crate) async fn bind(preferred_port: u16) -> std::io::Result<tokio::net::TcpListener> {
    let any = |port| SocketAddr::from(([0, 0, 0, 0], port));
    match tokio::net::TcpListener::bind(any(preferred_port)).await {
        Ok(l) => Ok(l),
        Err(e) if preferred_port != 0 => {
            tracing::warn!(port = preferred_port, error = %e, "preferred port unavailable; using any free port");
            tokio::net::TcpListener::bind(any(0)).await
        }
        Err(e) => Err(e),
    }
}
