//! Finding the instructor's computer from a join code.
//!
//! Candidates come from (in order of arrival) an address the student typed or
//! that worked before, this computer itself (instructor and student on one
//! machine, e.g. a demo), and mDNS on the local network. Each candidate is
//! asked for `/v1/info`, and the first whose join code matches wins. Nothing
//! is sent to a host until it has proven it is running the right exam.

use std::time::Duration;

use deskcheck_protocol::{DEFAULT_PORT, MDNS_SERVICE, normalize_join_code};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Returns `host:port` of the session with this code, if found within `wait`.
pub async fn find(code: &str, hints: Vec<String>, mdns: bool, wait: Duration) -> Option<String> {
    let code = normalize_join_code(code)?;
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    for hint in hints {
        let _ = tx.send(with_default_port(&hint));
    }
    let _ = tx.send(format!("127.0.0.1:{DEFAULT_PORT}"));

    if mdns {
        let code = code.clone();
        let tx = tx.clone();
        tokio::task::spawn_blocking(move || browse_mdns(&code, &tx, wait));
    }
    drop(tx);

    let mut probes = JoinSet::new();
    let mut tried = Vec::new();
    let deadline = tokio::time::sleep(wait);
    tokio::pin!(deadline);
    let mut browsing = true;
    loop {
        tokio::select! {
            candidate = rx.recv(), if browsing => match candidate {
                Some(addr) if !tried.contains(&addr) => {
                    tried.push(addr.clone());
                    let code = code.clone();
                    probes.spawn(async move { probe(&addr, &code).await.then_some(addr) });
                }
                Some(_) => {}
                None => browsing = false,
            },
            Some(result) = probes.join_next() => {
                if let Ok(Some(addr)) = result {
                    return Some(addr);
                }
            }
            () = &mut deadline => return None,
            else => return None,
        }
    }
}

fn with_default_port(addr: &str) -> String {
    let addr = addr.trim().trim_start_matches("http://").trim_start_matches("ws://").trim_end_matches('/');
    if addr.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok()) {
        addr.to_owned()
    } else {
        format!("{addr}:{DEFAULT_PORT}")
    }
}

fn browse_mdns(code: &str, tx: &mpsc::UnboundedSender<String>, wait: Duration) {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else { return };
    let Ok(events) = daemon.browse(MDNS_SERVICE) else {
        let _ = daemon.shutdown();
        return;
    };
    let until = std::time::Instant::now() + wait;
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        match events.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(service)) => {
                let matches = service.get_property_val_str("code").is_some_and(|c| normalize_join_code(c).as_deref() == Some(code));
                if !matches {
                    continue;
                }
                for ip in service.get_addresses_v4() {
                    if tx.send(format!("{ip}:{}", service.get_port())).is_err() {
                        break;
                    }
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
        if tx.is_closed() {
            break;
        }
    }
    let _ = daemon.shutdown();
}

/// Does the host at `addr` run the session with this code?
async fn probe(addr: &str, code: &str) -> bool {
    let attempt = async {
        let mut stream = TcpStream::connect(addr).await.ok()?;
        let request = format!("GET /v1/info HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut buf = Vec::with_capacity(1024);
        stream.take(16 * 1024).read_to_end(&mut buf).await.ok()?;
        let text = String::from_utf8(buf).ok()?;
        let (head, body) = text.split_once("\r\n\r\n")?;
        if !head.starts_with("HTTP/1.1 200") {
            return None;
        }
        let info: serde_json::Value = serde_json::from_str(body).ok()?;
        Some(info.get("join_code")?.as_str()? == code)
    };
    matches!(timeout(PROBE_TIMEOUT, attempt).await, Ok(Some(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses_get_the_default_port() {
        assert_eq!(with_default_port("10.0.0.5"), format!("10.0.0.5:{DEFAULT_PORT}"));
        assert_eq!(with_default_port(" 10.0.0.5:5000 "), "10.0.0.5:5000");
        assert_eq!(with_default_port("http://10.0.0.5:5000/"), "10.0.0.5:5000");
    }
}
