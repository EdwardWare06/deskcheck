//! Connecting to a relay: [`join`] for students, [`register`] and [`accept`]
//! for the host. Each returns a [`SecureLink`], which carries protocol
//! messages as text, encrypted end to end.

use std::pin::Pin;
use std::time::Duration;

use futures_util::{Sink, SinkExt, Stream, StreamExt};
use tokio::time::{Instant, timeout};
use tokio_tungstenite::tungstenite::{self, Message};

use crate::secure::{Handshake, Opener, Sealer, SecureError};
use crate::{ACCEPT_PATH, CONTROL_PING_SECS, CONTROL_TIMEOUT_SECS, Control, HOST_PATH, JOIN_PATH, ws_base};

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("the relay address isn't valid")]
    BadAddress,
    #[error("no exam with this code is using the relay")]
    NotFound,
    #[error("another computer is already using this join code on the relay")]
    Taken,
    #[error("the relay only accepts registered instructors, and this computer's relay token is missing or wrong")]
    Unauthorized,
    #[error("the relay is full; try again in a minute")]
    Busy,
    #[error("couldn't reach the relay: {0}")]
    Connect(String),
    #[error("the relay didn't answer in time")]
    Timeout,
    #[error("the connection closed")]
    Closed,
    #[error(transparent)]
    Secure(#[from] SecureError),
}

pub type TextSink = Pin<Box<dyn Sink<String, Error = LinkError> + Send>>;
pub type TextStream = Pin<Box<dyn Stream<Item = Result<String, LinkError>> + Send>>;

/// An encrypted connection between a student and the host. The stream ends
/// when the connection closes.
pub struct SecureLink {
    pub sink: TextSink,
    pub stream: TextStream,
}

/// Student: connect to the exam with this code through the relay.
pub async fn join(relay: &str, code: &str) -> Result<SecureLink, LinkError> {
    let url = format!("{}{JOIN_PATH}?code={}", base(relay)?, query_code(code)?);
    let mut ws = open(&url).await?;
    let mut handshake = Handshake::initiator(code)?;
    let done = async {
        ws.send(Message::Binary(handshake.write()?.into())).await.map_err(io)?;
        handshake.read(&next_binary(&mut ws).await?)?;
        Ok::<_, LinkError>(())
    };
    timeout(HANDSHAKE_TIMEOUT, done).await.map_err(|_| LinkError::Timeout)??;
    Ok(secure(ws, handshake.finish()?))
}

/// Host: the other end of a student's [`join`], after the relay announced it
/// with `ticket`.
pub async fn accept(relay: &str, ticket: &str, code: &str) -> Result<SecureLink, LinkError> {
    if !ticket.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(LinkError::BadAddress);
    }
    let url = format!("{}{ACCEPT_PATH}?ticket={ticket}", base(relay)?);
    let mut ws = open(&url).await?;
    let mut handshake = Handshake::responder(code)?;
    let done = async {
        handshake.read(&next_binary(&mut ws).await?)?;
        ws.send(Message::Binary(handshake.write()?.into())).await.map_err(io)?;
        Ok::<_, LinkError>(())
    };
    timeout(HANDSHAKE_TIMEOUT, done).await.map_err(|_| LinkError::Timeout)??;
    Ok(secure(ws, handshake.finish()?))
}

/// Host: the control channel that announces students.
pub struct Registration {
    ws: Ws,
    ping: tokio::time::Interval,
    last_heard: Instant,
}

/// Host: register `code` with the relay. `key` is this computer's secret; with
/// the same key a host that lost its connection (or restarted) gets its code
/// back, and nobody else can take it in the meantime.
pub async fn register(relay: &str, code: &str, key: &str, token: Option<&str>) -> Result<Registration, LinkError> {
    let mut url = format!("{}{HOST_PATH}?code={}&key={}", base(relay)?, query_code(code)?, query_safe(key)?);
    if let Some(token) = token {
        url.push_str("&token=");
        url.push_str(&query_safe(token)?);
    }
    let mut ws = open(&url).await?;
    let first = timeout(HANDSHAKE_TIMEOUT, next_control(&mut ws)).await.map_err(|_| LinkError::Timeout)??;
    if first != Control::Ready {
        return Err(LinkError::Connect("the relay answered unexpectedly".into()));
    }
    let mut ping = tokio::time::interval(Duration::from_secs(CONTROL_PING_SECS));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping.reset();
    Ok(Registration { ws, ping, last_heard: Instant::now() })
}

impl Registration {
    /// Waits for the next student; an error means the control channel is
    /// gone and the host should register again.
    pub async fn next_ticket(&mut self) -> Result<String, LinkError> {
        // The relay answers every ping, so silence means it's gone even when
        // sending still appears to work.
        let silence = Duration::from_secs(CONTROL_TIMEOUT_SECS);
        loop {
            tokio::select! {
                _ = self.ping.tick() => {
                    let ping = serde_json::to_string(&Control::Ping).expect("control serializes");
                    self.ws.send(Message::Text(ping.into())).await.map_err(io)?;
                }
                () = tokio::time::sleep_until(self.last_heard + silence) => return Err(LinkError::Timeout),
                msg = next_control(&mut self.ws) => {
                    self.last_heard = Instant::now();
                    if let Control::Incoming { ticket } = msg? {
                        return Ok(ticket);
                    }
                }
            }
        }
    }
}

fn base(relay: &str) -> Result<String, LinkError> {
    ws_base(relay).ok_or(LinkError::BadAddress)
}

fn query_code(code: &str) -> Result<String, LinkError> {
    deskcheck_protocol::normalize_join_code(code).ok_or(LinkError::Secure(SecureError::BadCode))
}

/// Keys and tokens go into the URL as they are, so they must be URL-safe.
fn query_safe(value: &str) -> Result<String, LinkError> {
    let ok = !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok { Ok(value.to_owned()) } else { Err(LinkError::BadAddress) }
}

async fn open(url: &str) -> Result<Ws, LinkError> {
    match timeout(CONNECT_TIMEOUT, tokio_tungstenite::connect_async(url)).await {
        Err(_) => Err(LinkError::Timeout),
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(tungstenite::Error::Http(response))) => Err(match response.status().as_u16() {
            404 => LinkError::NotFound,
            409 => LinkError::Taken,
            401 | 403 => LinkError::Unauthorized,
            503 => LinkError::Busy,
            status => LinkError::Connect(format!("the relay answered HTTP {status}")),
        }),
        Ok(Err(e)) => Err(io(e)),
    }
}

fn io(e: tungstenite::Error) -> LinkError {
    match e {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => LinkError::Closed,
        other => LinkError::Connect(other.to_string()),
    }
}

async fn next_binary(ws: &mut Ws) -> Result<Vec<u8>, LinkError> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Binary(bytes))) => return Ok(bytes.into()),
            Some(Ok(Message::Close(_))) | None => return Err(LinkError::Closed),
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(io(e)),
        }
    }
}

async fn next_control(ws: &mut Ws) -> Result<Control, LinkError> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => match serde_json::from_str(text.as_str()) {
                Ok(control) => return Ok(control),
                Err(e) => tracing::warn!(error = %e, "ignored an unknown message from the relay"),
            },
            Some(Ok(Message::Close(_))) | None => return Err(LinkError::Closed),
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(io(e)),
        }
    }
}

fn secure(ws: Ws, (sealer, opener): (Sealer, Opener)) -> SecureLink {
    let (sink, stream) = ws.split();
    let sink = futures_util::sink::unfold((sink, sealer), |(mut sink, mut sealer), text: String| async move {
        for frame in sealer.seal(&text)? {
            sink.feed(Message::Binary(frame.into())).await.map_err(io)?;
        }
        sink.flush().await.map_err(io)?;
        Ok::<_, LinkError>((sink, sealer))
    });
    let stream = futures_util::stream::unfold(Some((stream, opener)), |state| async move {
        let (mut stream, mut opener) = state?;
        loop {
            let frame = match stream.next().await {
                Some(Ok(Message::Binary(bytes))) => bytes,
                Some(Ok(Message::Close(_))) | None => return None,
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Some((Err(io(e)), None)),
            };
            match opener.open(&frame) {
                Ok(Some(text)) => return Some((Ok(text), Some((stream, opener)))),
                Ok(None) => {}
                Err(e) => return Some((Err(e.into()), None)),
            }
        }
    });
    SecureLink { sink: Box::pin(sink), stream: Box::pin(stream) }
}
