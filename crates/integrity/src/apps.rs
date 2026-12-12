//! Known applications: system UI that may briefly take focus on its own, and
//! apps that should not be running during an exam.
//!
//! Names are compared after [`normalize_app_name`], so `Discord.exe`,
//! `Discord.app` and `discord` are the same entry.

/// System processes that show notifications, permission prompts and similar
/// UI without the student asking for it. Focus moving to one of these, briefly
/// and with no input, is not suspicious.
pub const SYSTEM_APPS: &[&str] = &[
    // macOS
    "com.apple.notificationcenterui",
    "com.apple.usernotificationcenter",
    "com.apple.securityagent",
    "com.apple.coreservices.uiagent",
    "com.apple.controlcenter",
    "com.apple.loginwindow",
    // Windows
    "shellexperiencehost",
    "shellhost",
    "consent",
    "credentialuibroker",
    "lockapp",
];

/// Apps that can share or record the screen, give someone remote control, or
/// answer questions for the student. Students are asked to quit these before
/// the exam starts, and seeing one in front is always flagged.
pub const DEFAULT_BLOCKED_APPS: &[&str] = &[
    // Remote control and screen sharing
    "teamviewer",
    "anydesk",
    "rustdesk",
    "parsec",
    "remoting_host",
    "screenconnect.clientservice",
    "com.teamviewer.teamviewer",
    "com.philandro.anydesk",
    // Calls and chat with screen sharing
    "discord",
    "com.hnc.discord",
    "zoom",
    "zoom.us",
    "us.zoom.xos",
    "slack",
    "com.tinyspeck.slackmacgap",
    "ms-teams",
    "teams",
    "com.microsoft.teams2",
    "skype",
    "whatsapp",
    "telegram",
    // Screen recording
    "obs",
    "obs64",
    "com.obsproject.obs-studio",
    // AI assistants and answer overlays
    "chatgpt",
    "com.openai.chat",
    "claude",
    "com.anthropic.claudefordesktop",
    "perplexity",
    "cluely",
];

/// Lowercase, without a trailing `.exe` or `.app`, without a directory.
pub fn normalize_app_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let lower = base.to_lowercase();
    lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"))
        .unwrap_or(&lower)
        .to_owned()
}

pub fn is_system_app(name: &str) -> bool {
    let n = normalize_app_name(name);
    SYSTEM_APPS.contains(&n.as_str())
}

/// Whether `name` is on the built-in blocked list or the exam's extra list.
pub fn is_blocked(name: &str, extra: &[String]) -> bool {
    let n = normalize_app_name(name);
    DEFAULT_BLOCKED_APPS.contains(&n.as_str()) || extra.iter().any(|e| normalize_app_name(e) == n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization() {
        assert_eq!(normalize_app_name("Discord.exe"), "discord");
        assert_eq!(normalize_app_name("/Applications/zoom.us.app"), "zoom.us");
        assert_eq!(normalize_app_name(r"C:\Program Files\OBS\obs64.exe"), "obs64");
        assert_eq!(normalize_app_name("com.apple.NotificationCenterUI"), "com.apple.notificationcenterui");
    }

    #[test]
    fn lists_are_already_normalized() {
        for name in SYSTEM_APPS.iter().chain(DEFAULT_BLOCKED_APPS) {
            assert_eq!(normalize_app_name(name), *name, "{name} is not in normalized form");
        }
    }

    #[test]
    fn blocked_and_system_do_not_overlap() {
        for name in SYSTEM_APPS {
            assert!(!is_blocked(name, &[]), "{name} is both system and blocked");
        }
    }
}
