//! The relay end to end, over real sockets on localhost.

use std::time::Duration;

use deskcheck_relay::client::{self, LinkError, SecureLink};
use deskcheck_relay::server::{Config, router};
use futures_util::{SinkExt, StreamExt};

const CODE: &str = "K7M4QX";
const KEY: &str = "0123456789abcdef0123456789abcdef";

async fn relay(config: Config) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(config)).await.unwrap() });
    format!("http://{addr}")
}

/// A host that accepts every student and echoes what they send, upper-cased.
async fn echo_host(relay: String, key: &'static str) -> tokio::task::JoinHandle<()> {
    let mut registration = client::register(&relay, CODE, key, None).await.expect("registers");
    tokio::spawn(async move {
        while let Ok(ticket) = registration.next_ticket().await {
            let relay = relay.clone();
            tokio::spawn(async move {
                let SecureLink { mut sink, mut stream } = client::accept(&relay, &ticket, CODE).await.unwrap();
                while let Some(Ok(text)) = stream.next().await {
                    sink.send(text.to_uppercase()).await.unwrap();
                }
            });
        }
    })
}

async fn round_trip(link: &mut SecureLink, text: &str) -> String {
    link.sink.send(text.to_owned()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), link.stream.next()).await.unwrap().unwrap().unwrap()
}

#[tokio::test]
async fn students_reach_the_host_through_the_relay() {
    let relay = relay(Config::default()).await;
    let _host = echo_host(relay.clone(), KEY).await;

    let mut alice = client::join(&relay, "k7m-4qx").await.expect("alice joins");
    let mut bob = client::join(&relay, CODE).await.expect("bob joins");
    assert_eq!(round_trip(&mut alice, "hello").await, "HELLO");
    assert_eq!(round_trip(&mut bob, "hi").await, "HI");

    // Larger than one relay frame: split into chunks and put back together.
    let code = "fn main() {}\n".repeat(40_000);
    assert_eq!(round_trip(&mut alice, &code).await, code.to_uppercase());
}

#[tokio::test]
async fn unknown_codes_are_not_found() {
    let relay = relay(Config::default()).await;
    assert!(matches!(client::join(&relay, CODE).await, Err(LinkError::NotFound)));
}

#[tokio::test]
async fn a_code_belongs_to_one_host_and_comes_back_to_it() {
    let relay = relay(Config::default()).await;
    let first = client::register(&relay, CODE, KEY, None).await.expect("registers");

    let other_key = "fedcba9876543210fedcba9876543210";
    assert!(matches!(client::register(&relay, CODE, other_key, None).await, Err(LinkError::Taken)));

    // The host's connection drops; the code stays reserved for it.
    drop(first);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(matches!(client::register(&relay, CODE, other_key, None).await, Err(LinkError::Taken)));
    assert!(matches!(client::join(&relay, CODE).await, Err(LinkError::NotFound)));

    let _host = echo_host(relay.clone(), KEY).await;
    let mut student = client::join(&relay, CODE).await.expect("joins after the host is back");
    assert_eq!(round_trip(&mut student, "back").await, "BACK");
}

#[tokio::test]
async fn reservations_expire() {
    let relay = relay(Config { reservation: Duration::from_millis(50), ..Config::default() }).await;
    drop(client::register(&relay, CODE, KEY, None).await.unwrap());
    tokio::time::sleep(Duration::from_millis(300)).await;
    let other_key = "fedcba9876543210fedcba9876543210";
    assert!(client::register(&relay, CODE, other_key, None).await.is_ok());
}

#[tokio::test]
async fn a_relay_with_a_token_only_accepts_hosts_that_know_it() {
    let relay = relay(Config { host_token: Some("dept-secret".into()), ..Config::default() }).await;
    assert!(matches!(client::register(&relay, CODE, KEY, None).await, Err(LinkError::Unauthorized)));
    assert!(matches!(client::register(&relay, CODE, KEY, Some("wrong")).await, Err(LinkError::Unauthorized)));
    assert!(client::register(&relay, CODE, KEY, Some("dept-secret")).await.is_ok());
}

#[tokio::test]
async fn a_student_with_the_wrong_code_cant_talk_to_the_host() {
    let relay = relay(Config::default()).await;
    let mut registration = client::register(&relay, CODE, KEY, None).await.unwrap();
    let relay2 = relay.clone();
    // The host thinks it's running a different exam than the code it registered.
    tokio::spawn(async move {
        let ticket = registration.next_ticket().await.unwrap();
        let _ = client::accept(&relay2, &ticket, "ZZZZZZ").await;
    });
    assert!(client::join(&relay, CODE).await.is_err());
}

#[tokio::test]
async fn a_student_gives_up_when_the_host_doesnt_answer() {
    let relay = relay(Config { accept_timeout: Duration::from_millis(200), ..Config::default() }).await;
    // Registered, but never accepts anyone.
    let _registration = client::register(&relay, CODE, KEY, None).await.unwrap();
    let started = std::time::Instant::now();
    assert!(client::join(&relay, CODE).await.is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
}
