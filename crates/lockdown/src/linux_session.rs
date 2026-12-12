//! Reading the Linux desktop session from the environment: which display
//! server the exam runs under, and whether it is being used remotely.
//!
//! Kept free of X11 calls so the rules can be tested on any platform.

/// The display server the app's session runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    /// Any client can see the whole session: what lockdown can work with.
    X11,
    /// Clients are isolated from each other; another app's windows and input
    /// are invisible to us.
    Wayland,
    /// Neither could be identified (no `DISPLAY` or `WAYLAND_DISPLAY`).
    Unknown,
}

/// Works out the session from environment variables, read through `env` so
/// tests can supply their own.
///
/// `XDG_SESSION_TYPE` is what the login manager says and wins when it names a
/// display server. Sessions started with `startx` report `tty` there, so the
/// display variables decide in that case. A Wayland session also sets
/// `DISPLAY` for Xwayland, which is why `WAYLAND_DISPLAY` is checked first:
/// through Xwayland we would only see other X11 apps, and would wrongly
/// report the rest of the desktop as idle.
pub fn session_kind(env: impl Fn(&str) -> Option<String>) -> SessionKind {
    let set = |name: &str| env(name).is_some_and(|v| !v.trim().is_empty());
    match env("XDG_SESSION_TYPE").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("wayland") => return SessionKind::Wayland,
        Some("x11") if set("DISPLAY") => return SessionKind::X11,
        _ => {}
    }
    if set("WAYLAND_DISPLAY") {
        SessionKind::Wayland
    } else if set("DISPLAY") {
        SessionKind::X11
    } else {
        SessionKind::Unknown
    }
}

/// Whether this session is being used from another computer: over SSH (X11
/// forwarding), xrdp or X2Go. Local VNC sharing of a desktop is not visible
/// from the environment and is not detected.
pub fn is_remote(env: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| env(name).is_some_and(|v| !v.trim().is_empty());
    if ["SSH_CONNECTION", "SSH_CLIENT", "XRDP_SESSION", "X2GO_SESSION"].into_iter().any(set) {
        return true;
    }
    // `host:0` is a display on another machine; `:0` and `unix:0` are local.
    env("DISPLAY").is_some_and(|display| {
        let host = display.rsplit_once(':').map_or("", |(host, _)| host);
        !host.is_empty() && host != "unix"
    })
}

/// The executable name in `/proc/<pid>/exe`'s target, e.g. `firefox` for
/// `/usr/lib/firefox/firefox`. The kernel appends " (deleted)" to the link of
/// a binary that was replaced after it started, as package updates do.
pub fn exe_name(link_target: &str) -> Option<String> {
    let path = link_target.strip_suffix(" (deleted)").unwrap_or(link_target);
    let name = path.rsplit('/').next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn gnome_on_wayland() {
        let vars = [("XDG_SESSION_TYPE", "wayland"), ("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")];
        assert_eq!(session_kind(env(&vars)), SessionKind::Wayland);
    }

    #[test]
    fn plain_x11() {
        let vars = [("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")];
        assert_eq!(session_kind(env(&vars)), SessionKind::X11);
    }

    #[test]
    fn startx_reports_tty_and_falls_back_to_display() {
        let vars = [("XDG_SESSION_TYPE", "tty"), ("DISPLAY", ":0")];
        assert_eq!(session_kind(env(&vars)), SessionKind::X11);
    }

    #[test]
    fn xwayland_display_alone_does_not_make_x11() {
        let vars = [("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":1")];
        assert_eq!(session_kind(env(&vars)), SessionKind::Wayland);
    }

    #[test]
    fn x11_session_type_without_a_display_is_unknown() {
        let vars = [("XDG_SESSION_TYPE", "x11")];
        assert_eq!(session_kind(env(&vars)), SessionKind::Unknown);
    }

    #[test]
    fn nothing_set() {
        assert_eq!(session_kind(env(&[])), SessionKind::Unknown);
        assert_eq!(session_kind(env(&[("DISPLAY", " ")])), SessionKind::Unknown);
    }

    #[test]
    fn session_type_is_case_insensitive() {
        let vars = [("XDG_SESSION_TYPE", "Wayland\n")];
        assert_eq!(session_kind(env(&vars)), SessionKind::Wayland);
    }

    #[test]
    fn local_displays_are_not_remote() {
        assert!(!is_remote(env(&[("DISPLAY", ":0")])));
        assert!(!is_remote(env(&[("DISPLAY", ":1.0")])));
        assert!(!is_remote(env(&[("DISPLAY", "unix:0")])));
        assert!(!is_remote(env(&[])));
    }

    #[test]
    fn ssh_and_remote_desktops_are_remote() {
        assert!(is_remote(env(&[("SSH_CONNECTION", "10.0.0.2 51234 10.0.0.1 22"), ("DISPLAY", ":0")])));
        assert!(is_remote(env(&[("XRDP_SESSION", "1")])));
        assert!(is_remote(env(&[("X2GO_SESSION", "host-50-1700000000_stDMATE_dp24")])));
        assert!(is_remote(env(&[("DISPLAY", "localhost:10.0")])));
        assert!(is_remote(env(&[("DISPLAY", "lab-pc.example.edu:0")])));
    }

    #[test]
    fn empty_ssh_variables_are_ignored() {
        assert!(!is_remote(env(&[("SSH_CLIENT", ""), ("DISPLAY", ":0")])));
    }

    #[test]
    fn executable_names() {
        assert_eq!(exe_name("/usr/lib/firefox/firefox").as_deref(), Some("firefox"));
        assert_eq!(exe_name("/opt/discord/Discord (deleted)").as_deref(), Some("Discord"));
        assert_eq!(exe_name("/").as_deref(), None);
        assert_eq!(exe_name("").as_deref(), None);
    }
}
