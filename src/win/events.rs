use crate::profile::Foreground;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    RegisterHotKey, UnregisterHotKey, VK_F1, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, MSG, PM_NOREMOVE, PeekMessageW, TranslateMessage,
    WINEVENT_OUTOFCONTEXT, WM_HOTKEY,
};

pub enum SystemEvent {
    Focus(Foreground),
    ToggleBoost,
    CycleProfile,
    Compare(bool),
    HotkeyStatus(bool),
}

pub struct Hotkeys<'a> {
    pub toggle: &'a str,
    pub cycle: &'a str,
    pub compare: &'a str,
}

const ID_TOGGLE: i32 = 1;
const ID_CYCLE: i32 = 2;
const ID_COMPARE: i32 = 3;

static SENDER: OnceLock<Sender<SystemEvent>> = OnceLock::new();
static COMPARING: AtomicBool = AtomicBool::new(false);

pub fn parse_hotkey(text: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in text.split('+') {
        let token = part.trim().to_lowercase();
        match token.as_str() {
            "" => {}
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            other => {
                if key.is_some() {
                    return None;
                }
                key = key_code(other);
            }
        }
    }
    key.map(|code| (mods | MOD_NOREPEAT, code))
}

fn key_code(token: &str) -> Option<u32> {
    if token.len() == 1 {
        let ch = token.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return Some(ch.to_ascii_uppercase() as u32);
        }
        if ch.is_ascii_digit() {
            return Some(ch as u32);
        }
    }
    if let Some(number) = token.strip_prefix('f')
        && let Ok(number) = number.parse::<u32>()
        && (1..=12).contains(&number)
    {
        return Some(VK_F1.0 as u32 + number - 1);
    }
    match token {
        "space" => Some(VK_SPACE.0 as u32),
        _ => None,
    }
}

/// Hotkey id, parsed binding and whether it is intentionally disabled (empty).
type Binding = (i32, Option<(HOT_KEY_MODIFIERS, u32)>, bool);

pub fn spawn(tx: Sender<SystemEvent>, hotkeys: Hotkeys<'_>) -> std::io::Result<()> {
    let _ = SENDER.set(tx.clone());
    let bindings: Vec<Binding> = [
        (ID_TOGGLE, hotkeys.toggle),
        (ID_CYCLE, hotkeys.cycle),
        (ID_COMPARE, hotkeys.compare),
    ]
    .into_iter()
    .map(|(id, text)| (id, parse_hotkey(text), text.trim().is_empty()))
    .collect();
    let compare_key = bindings
        .iter()
        .find(|(id, ..)| *id == ID_COMPARE)
        .and_then(|(_, hotkey, _)| hotkey.map(|(_, key)| key));
    std::thread::Builder::new()
        .name("settcolor-events".into())
        .spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );

            let mut all_ok = true;
            for (id, hotkey, disabled) in &bindings {
                all_ok &= *disabled
                    || hotkey
                        .map(|(mods, key)| RegisterHotKey(None, *id, mods, key).is_ok())
                        .unwrap_or(false);
            }
            let _ = tx.send(SystemEvent::HotkeyStatus(all_ok));

            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.message == WM_HOTKEY {
                    match msg.wParam.0 as i32 {
                        ID_TOGGLE => {
                            let _ = tx.send(SystemEvent::ToggleBoost);
                        }
                        ID_CYCLE => {
                            let _ = tx.send(SystemEvent::CycleProfile);
                        }
                        ID_COMPARE => {
                            if let Some(key) = compare_key {
                                start_compare(tx.clone(), key);
                            }
                        }
                        _ => {}
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            crate::logging::log("eventos: laço de mensagens terminou");

            for (id, ..) in &bindings {
                let _ = UnregisterHotKey(None, *id);
            }
            let _ = UnhookWinEvent(hook);
        })
        .map(|_| ())
}

fn start_compare(tx: Sender<SystemEvent>, key: u32) {
    if COMPARING.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = tx.send(SystemEvent::Compare(true));
    let release_tx = tx.clone();
    let spawned = std::thread::Builder::new()
        .name("settcolor-compare".into())
        .spawn(move || {
            while unsafe { GetAsyncKeyState(key as i32) } < 0 {
                std::thread::sleep(Duration::from_millis(30));
            }
            let _ = release_tx.send(SystemEvent::Compare(false));
            COMPARING.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        let _ = tx.send(SystemEvent::Compare(false));
        COMPARING.store(false, Ordering::Release);
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let Some(tx) = SENDER.get() else {
        return;
    };
    // Not every window reported here actually ends up in the foreground (launchers,
    // overlays, hidden windows); ask Windows instead of trusting the event payload.
    if let Some(fg) = current_foreground() {
        let _ = tx.send(SystemEvent::Focus(fg));
    }
}

/// Foreground window and its process, or None while nothing owns the foreground.
pub fn current_foreground() -> Option<Foreground> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.0.is_null()).then(|| unsafe { foreground_from_window(hwnd) })
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn foreground_from_window(hwnd: HWND) -> Foreground {
    let mut pid = 0u32;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == GetCurrentProcessId() {
        return Foreground::default();
    }

    let device = {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        crate::backend::device_from_monitor(monitor)
    };

    let path = super::process_image_path(pid);
    let exe = path
        .as_deref()
        .and_then(|p| std::path::Path::new(p).file_stem())
        .map(|s| s.to_string_lossy().to_lowercase());
    Foreground { path, exe, device }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_hotkey_is_disabled() {
        assert!(parse_hotkey("").is_none());
    }

    #[test]
    fn function_key_without_modifier_is_allowed() {
        assert!(parse_hotkey("F8").is_some());
        assert!(parse_hotkey("Ctrl+Alt+V").is_some());
    }
}
