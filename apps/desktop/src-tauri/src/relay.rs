//! Which relay this copy of Deskcheck uses, for students who can't reach the
//! instructor's computer directly. See `docs/RELAY.md`.
//!
//! Release builds get the address from `DESKCHECK_RELAY_URL` at build time,
//! so students and instructors don't have to type it. The same variable at
//! run time overrides it, for testing or a department's own relay. A student
//! can also type a relay address (`https://…`) on the join screen.

use std::path::Path;

use deskcheck_host::RelayConfig;

fn setting(runtime: &str, built_in: Option<&'static str>) -> Option<String> {
    std::env::var(runtime)
        .ok()
        .or_else(|| built_in.map(str::to_owned))
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// The relay address, if this build or environment has one.
pub fn address() -> Option<String> {
    setting("DESKCHECK_RELAY_URL", option_env!("DESKCHECK_RELAY_URL"))
}

/// Whether a typed address names a relay rather than a computer on the
/// local network: relays are always reached over HTTPS.
pub fn is_relay_address(typed: &str) -> bool {
    let typed = typed.trim().to_ascii_lowercase();
    typed.starts_with("https://") || typed.starts_with("wss://")
}

/// The host's side, with this installation's key from `data_dir`.
pub fn host_config(data_dir: &Path) -> Option<RelayConfig> {
    let address = address()?;
    let key = match installation_key(data_dir) {
        Ok(key) => key,
        Err(e) => {
            tracing::warn!(error = %e, "no relay key; hosting on the local network only");
            return None;
        }
    };
    let token = setting("DESKCHECK_RELAY_TOKEN", option_env!("DESKCHECK_RELAY_TOKEN"));
    Some(RelayConfig { address, key, token })
}

/// A random key made once per installation. The relay keeps a join code for
/// the computer that registered it, so after a restart this computer gets its
/// code back and nobody else can take it meanwhile.
fn installation_key(data_dir: &Path) -> std::io::Result<String> {
    let path = data_dir.join("relay-key");
    if let Ok(key) = std::fs::read_to_string(&path) {
        let key = key.trim();
        if key.len() >= 32 && key.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(key.to_owned());
        }
    }
    std::fs::create_dir_all(data_dir)?;
    let key = deskcheck_relay::random_token(32);
    std::fs::write(&path, &key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_relay_addresses_use_https() {
        assert!(is_relay_address("https://relay.example.edu"));
        assert!(is_relay_address(" WSS://relay.example.edu "));
        assert!(!is_relay_address("10.0.0.5:47820"));
        assert!(!is_relay_address("http://10.0.0.5"));
    }

    #[test]
    fn the_installation_key_is_made_once() {
        let dir = tempfile::tempdir().unwrap();
        let first = installation_key(dir.path()).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(installation_key(dir.path()).unwrap(), first);
    }
}
