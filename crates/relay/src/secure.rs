//! End-to-end encryption between a student and the host, through the relay.
//!
//! The handshake is Noise `NNpsk0`: each side makes a fresh key pair for the
//! connection, and a hash of the join code is mixed in as the pre-shared key.
//! The relay sees only the handshake and ciphertext, and recording it doesn't
//! help later: the keys never leave the two ends. What this doesn't stop is a
//! relay that knows the join code (it routes by it) and actively pretends to
//! be the host. That needs a dishonest relay operator, so run the relay
//! yourself, or on a department server (`docs/RELAY.md`).
//!
//! This module only transforms bytes; [`crate::client`] moves them.
//!
//! A Noise message holds at most 64 KiB, and protocol messages can be up to
//! [`MAX_MESSAGE_BYTES`], so each message is sent as one or more chunks. A
//! chunk is one Noise message whose first plaintext byte says whether more
//! chunks follow. Nonces count up in each direction, so a dropped, repeated
//! or reordered chunk fails to decrypt instead of being misread.

use std::sync::Arc;

use deskcheck_protocol::{MAX_MESSAGE_BYTES, normalize_join_code};
use sha2::{Digest, Sha256};
use snow::{HandshakeState, StatelessTransportState};

use crate::MAX_FRAME;

const PARAMS: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
/// Binds the handshake to this protocol, so a key can't be reused elsewhere.
const PROLOGUE: &[u8] = b"deskcheck relay 1";
const TAG: usize = 16;
/// Message bytes per chunk: a Noise message, minus its tag and our flag byte.
const CHUNK: usize = MAX_FRAME - TAG - 1;
const MORE: u8 = 1;
const LAST: u8 = 0;

#[derive(Debug, thiserror::Error)]
pub enum SecureError {
    #[error("the encrypted connection failed: {0}")]
    Noise(#[from] snow::Error),
    #[error("that isn't a valid join code")]
    BadCode,
    #[error("a message was larger than the protocol allows")]
    TooLarge,
    #[error("received a malformed encrypted frame")]
    BadFrame,
    #[error("received a message that isn't text")]
    NotText,
}

/// The pre-shared key for a join code.
fn psk(code: &str) -> Result<[u8; 32], SecureError> {
    let code = normalize_join_code(code).ok_or(SecureError::BadCode)?;
    let mut hash = Sha256::new();
    hash.update(b"deskcheck relay psk 1\0");
    hash.update(code.as_bytes());
    Ok(hash.finalize().into())
}

/// One side of the handshake: two messages, initiator (the student) first.
pub struct Handshake {
    state: HandshakeState,
}

impl Handshake {
    pub fn initiator(code: &str) -> Result<Self, SecureError> {
        Self::build(code, true)
    }

    pub fn responder(code: &str) -> Result<Self, SecureError> {
        Self::build(code, false)
    }

    fn build(code: &str, initiator: bool) -> Result<Self, SecureError> {
        let key = psk(code)?;
        let builder = snow::Builder::new(PARAMS.parse()?).prologue(PROLOGUE)?.psk(0, &key)?;
        let state = if initiator { builder.build_initiator()? } else { builder.build_responder()? };
        Ok(Self { state })
    }

    /// The next handshake message to send.
    pub fn write(&mut self) -> Result<Vec<u8>, SecureError> {
        let mut buf = vec![0u8; MAX_FRAME];
        let n = self.state.write_message(&[], &mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }

    /// A handshake message from the other side.
    pub fn read(&mut self, message: &[u8]) -> Result<(), SecureError> {
        let mut buf = vec![0u8; MAX_FRAME];
        self.state.read_message(message, &mut buf)?;
        Ok(())
    }

    /// The two halves of the finished channel.
    pub fn finish(self) -> Result<(Sealer, Opener), SecureError> {
        let transport = Arc::new(self.state.into_stateless_transport_mode()?);
        Ok((
            Sealer { transport: Arc::clone(&transport), nonce: 0 },
            Opener { transport, nonce: 0, partial: Vec::new() },
        ))
    }
}

/// Encrypts outgoing messages.
pub struct Sealer {
    transport: Arc<StatelessTransportState>,
    nonce: u64,
}

impl Sealer {
    /// The frames that carry `text`, to send in order.
    pub fn seal(&mut self, text: &str) -> Result<Vec<Vec<u8>>, SecureError> {
        if text.len() > MAX_MESSAGE_BYTES {
            return Err(SecureError::TooLarge);
        }
        let bytes = text.as_bytes();
        let count = bytes.len().div_ceil(CHUNK).max(1);
        let mut frames = Vec::with_capacity(count);
        let mut plain = Vec::with_capacity(CHUNK + 1);
        for (i, part) in bytes.chunks(CHUNK).chain(bytes.is_empty().then_some(&[][..])).enumerate() {
            plain.clear();
            plain.push(if i + 1 < count { MORE } else { LAST });
            plain.extend_from_slice(part);
            let mut frame = vec![0u8; plain.len() + TAG];
            let n = self.transport.write_message(self.nonce, &plain, &mut frame)?;
            frame.truncate(n);
            self.nonce += 1;
            frames.push(frame);
        }
        Ok(frames)
    }
}

/// Decrypts incoming frames and puts messages back together.
pub struct Opener {
    transport: Arc<StatelessTransportState>,
    nonce: u64,
    partial: Vec<u8>,
}

impl Opener {
    /// Takes the next frame; returns a message once its last chunk arrives.
    pub fn open(&mut self, frame: &[u8]) -> Result<Option<String>, SecureError> {
        if frame.len() <= TAG || frame.len() > MAX_FRAME {
            return Err(SecureError::BadFrame);
        }
        let mut plain = vec![0u8; frame.len() - TAG];
        let n = self.transport.read_message(self.nonce, frame, &mut plain)?;
        self.nonce += 1;
        let (&flag, data) = plain[..n].split_first().ok_or(SecureError::BadFrame)?;
        if self.partial.len() + data.len() > MAX_MESSAGE_BYTES {
            return Err(SecureError::TooLarge);
        }
        self.partial.extend_from_slice(data);
        match flag {
            MORE => Ok(None),
            LAST => {
                let bytes = std::mem::take(&mut self.partial);
                String::from_utf8(bytes).map(Some).map_err(|_| SecureError::NotText)
            }
            _ => Err(SecureError::BadFrame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Channel = (Sealer, Opener);

    fn pair(student_code: &str, host_code: &str) -> Result<(Channel, Channel), SecureError> {
        let mut student = Handshake::initiator(student_code)?;
        let mut host = Handshake::responder(host_code)?;
        host.read(&student.write()?)?;
        student.read(&host.write()?)?;
        Ok((student.finish()?, host.finish()?))
    }

    /// Sends `text` across; returns what arrived and how many frames it took.
    fn deliver(sealer: &mut Sealer, opener: &mut Opener, text: &str) -> (String, usize) {
        let frames = sealer.seal(text).unwrap();
        let (last, rest) = frames.split_last().unwrap();
        for frame in rest {
            assert!(frame.len() <= MAX_FRAME);
            assert_eq!(opener.open(frame).unwrap(), None);
        }
        (opener.open(last).unwrap().unwrap(), frames.len())
    }

    #[test]
    fn messages_of_any_size_round_trip_both_ways() {
        let ((mut s_seal, mut s_open), (mut h_seal, mut h_open)) = pair("K7M4QX", "k7m-4qx").unwrap();
        let hello = r#"{"type":"hello"}"#;
        assert_eq!(deliver(&mut s_seal, &mut h_open, hello), (hello.to_owned(), 1));
        assert_eq!(deliver(&mut h_seal, &mut s_open, ""), (String::new(), 1));
        let big = "x".repeat(3 * CHUNK + 7);
        assert_eq!(deliver(&mut s_seal, &mut h_open, &big), (big, 4));
        let exact = "é".repeat(CHUNK / 2);
        assert_eq!(deliver(&mut h_seal, &mut s_open, &exact), (exact, 1));
    }

    #[test]
    fn a_different_join_code_fails_the_handshake() {
        assert!(matches!(pair("K7M4QX", "K7M4QY"), Err(SecureError::Noise(_))));
    }

    #[test]
    fn ciphertext_doesnt_contain_the_message() {
        let ((mut seal, _), _) = pair("K7M4QX", "K7M4QX").unwrap();
        let frame = &seal.seal("answer: return 42;").unwrap()[0];
        assert!(!frame.windows(6).any(|w| w == b"return"));
    }

    #[test]
    fn replayed_or_reordered_frames_are_rejected() {
        let ((mut seal, _), (_, mut open)) = pair("K7M4QX", "K7M4QX").unwrap();
        let _one = seal.seal("one").unwrap();
        let two = seal.seal("two").unwrap().remove(0);
        assert!(open.open(&two).is_err(), "arrived before the frame sent first");

        let ((mut seal, _), (_, mut open)) = pair("K7M4QX", "K7M4QX").unwrap();
        let one = seal.seal("one").unwrap().remove(0);
        assert_eq!(open.open(&one).unwrap().as_deref(), Some("one"));
        assert!(open.open(&one).is_err(), "replayed");
    }

    #[test]
    fn oversized_messages_are_refused() {
        let ((mut seal, _), _) = pair("K7M4QX", "K7M4QX").unwrap();
        assert!(matches!(seal.seal(&"x".repeat(MAX_MESSAGE_BYTES + 1)), Err(SecureError::TooLarge)));
    }

    #[test]
    fn bad_codes_are_refused() {
        assert!(matches!(Handshake::initiator("nope"), Err(SecureError::BadCode)));
    }
}
