//! Linux: best-effort detection on X11, and an honest report on Wayland.
//!
//! **X11** lets any client observe the whole session, so the detection layer
//! works much as it does on Windows:
//! - input timing from XInput 2 raw events on the root window, which report
//!   *that* a key was pressed or the pointer moved, anywhere in the session
//!   (the key codes in those events are ignored);
//! - the foreground app from the window manager's `_NET_ACTIVE_WINDOW`
//!   (EWMH, which every mainstream window manager supports);
//! - clearing the clipboard by releasing the CLIPBOARD and PRIMARY selections.
//!
//! Prevention is limited to what the window manager offers: the app asks for
//! fullscreen and always-on-top (`exam_mode.rs`). We do not grab the
//! keyboard. An active grab sends every key to the grabbing X connection,
//! which is this crate's own, not the web view's (GTK has its own
//! connection), so the student could no longer type. Passive grabs of
//! Alt+Tab or the Super key fail on most desktops because the window manager
//! already holds them. Switching away is therefore detected and reported, not
//! blocked.
//!
//! **Wayland** isolates clients by design: there is no global input, no way
//! to learn which app is in front, and no way to grab. Focus changes of our
//! own window still arrive (the caller forwards them), so absences are
//! recorded, without the app name or input. The report says so.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::properties::WmClass;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use crate::absence::InputTimes;
use crate::linux_session::{self, SessionKind};
use crate::{EventSink, LockdownReport, NativeWindow};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_WM_PID,
        CLIPBOARD,
    }
}

fn session() -> SessionKind {
    static KIND: OnceLock<SessionKind> = OnceLock::new();
    *KIND.get_or_init(|| linux_session::session_kind(|name| std::env::var(name).ok()))
}

// ---------------------------------------------------------------------------
// Input timing
// ---------------------------------------------------------------------------

/// Input times as milliseconds since [`epoch`], plus one so that zero can
/// mean "never".
#[derive(Default)]
struct Shared {
    running: AtomicBool,
    stop: AtomicBool,
    keyboard: AtomicU64,
    pointer: AtomicU64,
}

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

fn stamp(slot: &AtomicU64) {
    let ms = u64::try_from(epoch().elapsed().as_millis()).unwrap_or(u64::MAX - 1);
    slot.store(ms + 1, Ordering::Relaxed);
}

fn read_stamp(slot: &AtomicU64) -> Option<Instant> {
    match slot.load(Ordering::Relaxed) {
        0 => None,
        ms => epoch().checked_add(Duration::from_millis(ms - 1)),
    }
}

/// Stops the event thread when the last [`InputMonitor`] clone is dropped.
struct StopOnDrop(Arc<Shared>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        // The thread notices at its next event; it holds no resources that
        // matter in the meantime.
        self.0.stop.store(true, Ordering::Release);
    }
}

#[derive(Clone)]
pub struct InputMonitor {
    shared: Arc<Shared>,
    _owner: Arc<StopOnDrop>,
}

impl InputMonitor {
    pub fn start(_sink: EventSink) -> Self {
        let shared = Arc::new(Shared::default());
        epoch();
        if session() == SessionKind::X11 {
            let thread_shared = Arc::clone(&shared);
            let spawned = thread::Builder::new()
                .name("deskcheck-x11-input".into())
                .spawn(move || {
                    if let Err(e) = watch_input(&thread_shared) {
                        tracing::warn!("X11 input monitoring stopped: {e}");
                    }
                    thread_shared.running.store(false, Ordering::Release);
                });
            if let Err(e) = spawned {
                tracing::warn!("could not start X11 input monitoring: {e}");
            }
        }
        Self { _owner: Arc::new(StopOnDrop(Arc::clone(&shared))), shared }
    }

    pub fn last_input(&self) -> InputTimes {
        if !self.shared.running.load(Ordering::Acquire) {
            return InputTimes::default();
        }
        InputTimes { keyboard: read_stamp(&self.shared.keyboard), pointer: read_stamp(&self.shared.pointer) }
    }

    /// Nothing to switch: shortcuts are not blocked on Linux (see the module
    /// documentation).
    pub fn set_blocking(&self, _on: bool) {}

    pub fn blocks_shortcuts(&self) -> bool {
        false
    }
}

/// Whether input monitoring is running, for the lockdown report. Set by the
/// event thread once XInput 2 accepted our selection.
static INPUT_WATCHED: AtomicBool = AtomicBool::new(false);

fn watch_input(shared: &Shared) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;

    // Raw events need XInput 2.0; 2.1 delivers them even while another
    // client holds a grab, which is what we want.
    let version = conn.xinput_xi_query_version(2, 2)?.reply()?;
    if version.major_version < 2 {
        return Err(format!("XInput {}.{} is too old", version.major_version, version.minor_version).into());
    }
    let mask = xinput::XIEventMask::RAW_KEY_PRESS
        | xinput::XIEventMask::RAW_BUTTON_PRESS
        | xinput::XIEventMask::RAW_MOTION;
    conn.xinput_xi_select_events(
        root,
        &[xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] }],
    )?
    .check()?;

    shared.running.store(true, Ordering::Release);
    INPUT_WATCHED.store(true, Ordering::Release);
    let result = loop {
        let event = match conn.wait_for_event() {
            Ok(event) => event,
            Err(e) => break Err(e.into()),
        };
        if shared.stop.load(Ordering::Acquire) {
            break Ok(());
        }
        match event {
            Event::XinputRawKeyPress(_) => stamp(&shared.keyboard),
            Event::XinputRawButtonPress(_) | Event::XinputRawMotion(_) => stamp(&shared.pointer),
            _ => {}
        }
    };
    INPUT_WATCHED.store(false, Ordering::Release);
    result
}

// ---------------------------------------------------------------------------
// Queries: foreground app and clipboard
// ---------------------------------------------------------------------------

struct Query {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl Query {
    fn connect() -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(Self { conn, root, atoms })
    }

    fn active_window(&self) -> Option<Window> {
        let reply = self
            .conn
            .get_property(false, self.root, self.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        reply.value32()?.next().filter(|w| *w != x11rb::NONE)
    }

    fn window_pid(&self, window: Window) -> Option<u32> {
        let reply =
            self.conn.get_property(false, window, self.atoms._NET_WM_PID, AtomEnum::CARDINAL, 0, 1).ok()?.reply().ok()?;
        reply.value32()?.next().filter(|pid| *pid != 0)
    }

    fn window_class(&self, window: Window) -> Option<String> {
        let class = WmClass::get(&self.conn, window).ok()?.reply().ok()??;
        let name = String::from_utf8_lossy(class.instance()).trim().to_owned();
        (!name.is_empty()).then_some(name)
    }
}

/// One connection for queries, opened on first use. `None` when this is not
/// an X11 session or the display can't be reached.
fn query() -> Option<&'static Mutex<Query>> {
    static QUERY: OnceLock<Option<Mutex<Query>>> = OnceLock::new();
    QUERY
        .get_or_init(|| {
            if session() != SessionKind::X11 {
                return None;
            }
            Query::connect().map(Mutex::new).inspect_err(|e| tracing::warn!("could not connect to X11: {e}")).ok()
        })
        .as_ref()
}

/// Executable name of the app whose window is in front, if it is not us.
///
/// The process comes from the window's `_NET_WM_PID`, so the name matches
/// what the blocked-apps check sees. Windows without one (some toolkits,
/// clients on other machines) fall back to their `WM_CLASS` instance name.
pub fn foreground_app() -> Option<String> {
    let q = query()?.lock().ok()?;
    let window = q.active_window()?;
    match q.window_pid(window) {
        Some(pid) if pid == std::process::id() => None,
        Some(pid) => std::fs::read_link(format!("/proc/{pid}/exe"))
            .ok()
            .and_then(|target| linux_session::exe_name(&target.to_string_lossy()))
            .or_else(|| q.window_class(window)),
        None => q.window_class(window),
    }
}

pub fn clear_clipboard() -> bool {
    let Some(q) = query().and_then(|q| q.lock().ok()) else {
        return false;
    };
    // Setting the owner to None empties a selection whoever holds it; the
    // previous owner is told with a SelectionClear event. A clipboard manager
    // may still keep its own history.
    [q.atoms.CLIPBOARD, AtomEnum::PRIMARY.into()].into_iter().all(|selection| {
        q.conn
            .set_selection_owner(x11rb::NONE, selection, x11rb::CURRENT_TIME)
            .is_ok_and(|cookie| cookie.check().is_ok())
    })
}

// ---------------------------------------------------------------------------
// Lockdown report
// ---------------------------------------------------------------------------

const NOT_BLOCKED: &str = "Other apps can't be blocked on Linux; switching away from the exam is recorded instead";
const NO_CAPTURE_EXCLUSION: &str = "The exam can't be hidden from screen capture on Linux";

pub fn engage(_window: NativeWindow) -> LockdownReport {
    report_for(session(), INPUT_WATCHED.load(Ordering::Acquire), query().is_some())
}

fn report_for(session: SessionKind, input_watched: bool, can_query: bool) -> LockdownReport {
    let mut report = LockdownReport::default();
    match session {
        SessionKind::X11 => {
            if can_query {
                report.active.push("Other apps identified");
            }
            if input_watched {
                report.active.push("Input in other apps detected");
            } else {
                report.degraded.push("Input in other apps can't be detected (XInput 2 is not available)".into());
            }
            report.degraded.push(NOT_BLOCKED.into());
        }
        SessionKind::Wayland => report.degraded.push(
            "Wayland session: switching away from the exam is recorded, but not which app was used or whether it \
             was typed in (an X11 session, such as \"GNOME on Xorg\", allows more)"
                .into(),
        ),
        SessionKind::Unknown => report.degraded.push(
            "Couldn't identify the desktop session; switching away from the exam is recorded, but other apps \
             can't be watched or blocked"
                .into(),
        ),
    }
    report.degraded.push(NO_CAPTURE_EXCLUSION.into());
    report
}

pub fn release(_window: NativeWindow) {}

pub fn is_remote_session() -> bool {
    linux_session::is_remote(|name| std::env::var(name).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_with_monitoring() {
        let r = report_for(SessionKind::X11, true, true);
        assert_eq!(r.active, ["Other apps identified", "Input in other apps detected"]);
        assert_eq!(r.degraded, [NOT_BLOCKED, NO_CAPTURE_EXCLUSION]);
    }

    #[test]
    fn x11_without_xinput_says_so() {
        let r = report_for(SessionKind::X11, false, true);
        assert!(r.degraded.iter().any(|d| d.contains("XInput 2")));
    }

    #[test]
    fn wayland_is_never_reported_as_complete() {
        let r = report_for(SessionKind::Wayland, false, false);
        assert!(r.active.is_empty());
        assert!(!r.is_complete());
        assert!(r.degraded[0].contains("Wayland"));
    }

    #[test]
    fn stamps_round_trip() {
        let slot = AtomicU64::new(0);
        assert_eq!(read_stamp(&slot), None);
        let before = Instant::now();
        stamp(&slot);
        let at = read_stamp(&slot).expect("stamped");
        // Millisecond resolution: within a millisecond of when it was taken.
        assert!(at + Duration::from_millis(1) >= before && at <= Instant::now());
    }
}
