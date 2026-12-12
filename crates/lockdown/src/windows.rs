//! Windows: low-level keyboard and mouse hooks for input timing and shortcut
//! blocking, foreground-process lookup, and capture exclusion.
//!
//! Low-level hooks (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`) are global and need no
//! special privileges. They run on a dedicated thread with its own message
//! loop, and the hook procedures only touch atomics so they return within
//! microseconds (Windows silently removes hooks that are slow).
//!
//! Not blockable by design: Ctrl+Alt+Del (the secure attention sequence).
//! That one is detected as a focus loss instead.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_F4, VK_LWIN, VK_RWIN, VK_SHIFT, VK_SNAPSHOT, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId,
    HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, MSG, PostThreadMessageW, SM_REMOTESESSION, SetWindowDisplayAffinity,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

use deskcheck_protocol::IntegrityEvent;

use crate::absence::InputTimes;
use crate::{EventSink, LockdownReport, NativeWindow};

// State shared with the hook procedures, which cannot capture anything.
static LAST_KEY_TICK: AtomicU64 = AtomicU64::new(0);
static LAST_POINTER_TICK: AtomicU64 = AtomicU64::new(0);
static BLOCKING: AtomicBool = AtomicBool::new(false);
static BLOCKED_TX: OnceLock<Mutex<Option<Sender<&'static str>>>> = OnceLock::new();
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);

#[derive(Clone)]
pub struct InputMonitor {
    hooks_installed: Arc<AtomicBool>,
}

impl InputMonitor {
    pub fn start(sink: EventSink) -> Self {
        let hooks_installed = Arc::new(AtomicBool::new(false));

        // Blocked shortcuts are reported from a separate thread so the hook
        // procedure never waits on the caller's sink.
        let (tx, rx) = mpsc::channel::<&'static str>();
        *BLOCKED_TX.get_or_init(|| Mutex::new(None)).lock().expect("blocked tx") = Some(tx);
        thread::Builder::new()
            .name("deskcheck-shortcuts".into())
            .spawn(move || {
                let mut last: Option<(&'static str, Instant)> = None;
                for combo in rx {
                    // Holding a key repeats; report each combo at most every 2 s.
                    let now = Instant::now();
                    if matches!(last, Some((c, t)) if c == combo && now - t < Duration::from_secs(2)) {
                        continue;
                    }
                    last = Some((combo, now));
                    sink(IntegrityEvent::ShortcutBlocked { combo: combo.to_owned() });
                }
            })
            .expect("spawn shortcut reporter");

        let installed = Arc::clone(&hooks_installed);
        thread::Builder::new()
            .name("deskcheck-input-hooks".into())
            .spawn(move || run_hook_thread(&installed))
            .expect("spawn hook thread");

        Self { hooks_installed }
    }

    pub fn last_input(&self) -> InputTimes {
        if !self.hooks_installed.load(Ordering::Acquire) {
            return InputTimes::default();
        }
        let now_tick = unsafe { GetTickCount64() };
        let now = Instant::now();
        let at = |tick: u64| (tick != 0).then(|| now - Duration::from_millis(now_tick.saturating_sub(tick)));
        InputTimes {
            keyboard: at(LAST_KEY_TICK.load(Ordering::Relaxed)),
            pointer: at(LAST_POINTER_TICK.load(Ordering::Relaxed)),
        }
    }

    pub fn set_blocking(&self, on: bool) {
        BLOCKING.store(on, Ordering::Release);
    }

    pub fn blocks_shortcuts(&self) -> bool {
        self.hooks_installed.load(Ordering::Acquire)
    }
}

impl Drop for InputMonitor {
    fn drop(&mut self) {
        // Only the last clone stops the hook thread.
        if Arc::strong_count(&self.hooks_installed) == 1 {
            BLOCKING.store(false, Ordering::Release);
            let id = HOOK_THREAD_ID.load(Ordering::Acquire);
            if id != 0 {
                unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
            }
        }
    }
}

fn run_hook_thread(installed: &AtomicBool) {
    unsafe {
        HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::Release);
        let module = GetModuleHandleW(std::ptr::null());
        let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
        if kb.is_null() || mouse.is_null() {
            tracing::warn!("could not install input hooks");
            if !kb.is_null() {
                UnhookWindowsHookEx(kb);
            }
            if !mouse.is_null() {
                UnhookWindowsHookEx(mouse);
            }
            return;
        }
        installed.store(true, Ordering::Release);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        installed.store(false, Ordering::Release);
        UnhookWindowsHookEx(kb);
        UnhookWindowsHookEx(mouse);
        HOOK_THREAD_ID.store(0, Ordering::Release);
    }
}

fn key_down(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

/// Which shortcut, if any, this key press completes and should be swallowed.
fn blocked_combo(vk: u16, alt: bool) -> Option<&'static str> {
    match vk {
        VK_LWIN | VK_RWIN => Some("Windows key"),
        VK_TAB if alt => Some("Alt+Tab"),
        VK_ESCAPE if alt => Some("Alt+Esc"),
        VK_ESCAPE if key_down(VK_CONTROL) && key_down(VK_SHIFT) => Some("Ctrl+Shift+Esc"),
        VK_ESCAPE if key_down(VK_CONTROL) => Some("Ctrl+Esc"),
        VK_F4 if alt => Some("Alt+F4"),
        VK_SNAPSHOT => Some("Print Screen"),
        _ => None,
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_KEYBOARD_LL with HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let is_down = wparam == WM_KEYDOWN as WPARAM || wparam == WM_SYSKEYDOWN as WPARAM;
        if is_down {
            LAST_KEY_TICK.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
        }
        if BLOCKING.load(Ordering::Acquire) {
            let vk = info.vkCode as u16;
            let alt = info.flags & LLKHF_ALTDOWN != 0;
            if let Some(combo) = blocked_combo(vk, alt) {
                if is_down
                    && let Some(Some(tx)) = BLOCKED_TX.get().and_then(|m| m.try_lock().ok()).as_deref() {
                        let _ = tx.send(combo);
                    }
                // Swallow both the press and the release.
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        LAST_POINTER_TICK.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// Executable name of the process that owns the foreground window.
pub fn foreground_app() -> Option<String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().map(str::to_owned)
    }
}

pub fn engage(window: NativeWindow) -> LockdownReport {
    let mut report = LockdownReport::default();
    if let NativeWindow::Win32(hwnd) = window {
        let ok = unsafe { SetWindowDisplayAffinity(hwnd as HWND, WDA_EXCLUDEFROMCAPTURE) };
        if ok != 0 {
            report.active.push("Hidden from screen capture");
        } else {
            report.degraded.push("Could not hide the exam from screen capture".into());
        }
    }
    report
}

pub fn release(window: NativeWindow) {
    if let NativeWindow::Win32(hwnd) = window {
        unsafe { SetWindowDisplayAffinity(hwnd as HWND, WDA_NONE) };
    }
}

pub fn clear_clipboard() -> bool {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = EmptyClipboard() != 0;
        CloseClipboard();
        ok
    }
}

pub fn is_remote_session() -> bool {
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}
