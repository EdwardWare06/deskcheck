//! Advertising the session on the local network with mDNS, so a student who
//! types the join code finds the host without knowing its address.
//!
//! Many campus networks block multicast between clients; the relay covers that
//! case. mDNS is the fast path for labs and home networks.

use deskcheck_protocol::{MDNS_SERVICE, PROTOCOL_VERSION};
use mdns_sd::{ServiceDaemon, ServiceInfo};

pub struct Advertisement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertisement {
    pub fn start(join_code: &str, port: u16) -> Result<Self, mdns_sd::Error> {
        let daemon = ServiceDaemon::new()?;
        let host = format!("deskcheck-{}.local.", join_code.to_lowercase());
        let version = PROTOCOL_VERSION.to_string();
        let properties = [("code", join_code), ("v", version.as_str())];
        let info = ServiceInfo::new(MDNS_SERVICE, join_code, &host, "", port, &properties[..])?.enable_addr_auto();
        let fullname = info.get_fullname().to_owned();
        daemon.register(info)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// IPv4 addresses of this machine that other computers on the LAN could use,
/// most likely first. Virtual adapters (WSL, Hyper-V, Docker, VMs, VPNs) go
/// last: students can't reach those. Address ranges say little here; some
/// campus Wi-Fi hands out 100.64/10 addresses, for example.
pub fn lan_addresses() -> Vec<String> {
    let mut found: Vec<(bool, std::net::Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|iface| match iface.ip() {
            std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() => {
                Some((is_virtual(&iface.name), ip))
            }
            _ => None,
        })
        .collect();
    found.sort();
    found.dedup();
    found.into_iter().map(|(_, ip)| ip.to_string()).collect()
}

fn is_virtual(interface: &str) -> bool {
    const VIRTUAL: &[&str] = &[
        "vethernet", "wsl", "hyper-v", "docker", "br-", "veth", "virbr", "vbox", "virtualbox", "vmware", "vmnet",
        "utun", "tun", "tap", "tailscale", "zerotier", "wireguard", "wg", "bridge", "awdl", "llw",
    ];
    let name = interface.to_lowercase();
    VIRTUAL.iter().any(|v| name.contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_adapters_are_recognized() {
        for name in ["vEthernet (WSL (Hyper-V firewall))", "docker0", "utun3", "Tailscale", "vboxnet0", "bridge100"] {
            assert!(is_virtual(name), "{name}");
        }
        for name in ["Wi-Fi", "Ethernet", "en0", "eth0", "wlan0", "wlp2s0"] {
            assert!(!is_virtual(name), "{name}");
        }
    }
}
