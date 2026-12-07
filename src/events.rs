use crate::profile::Foreground;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VK_F1, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetMessageW, GetWindowThreadProcessId, MSG,
    PM_NOREMOVE, PeekMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT, WM_HOTKEY,
};

pub enum SystemEvent {
    Focus(Foreground),
    ToggleBoost,
    CycleProfile,
    HotkeyStatus(bool),
}

static SENDER: OnceLock<Sender<SystemEvent>> = OnceLock::new();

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
    if let Some(number) = token.strip_prefix('f') {
        if let Ok(number) = number.parse::<u32>() {
            if (1..=12).contains(&number) {
                return Some(VK_F1.0 as u32 + number - 1);
            }
        }
    }
    match token {
        "space" => Some(VK_SPACE.0 as u32),
        _ => None,
    }
}

pub fn spawn(tx: Sender<SystemEvent>, toggle: &str, cycle: &str) -> std::io::Result<()> {
    let _ = SENDER.set(tx.clone());
    let toggle_hotkey = parse_hotkey(toggle);
    let cycle_hotkey = parse_hotkey(cycle);
    let toggle_disabled = toggle.trim().is_empty();
    let cycle_disabled = cycle.trim().is_empty();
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

            let toggle_ok = toggle_disabled
                || toggle_hotkey
                    .map(|(mods, key)| RegisterHotKey(None, 1, mods, key).is_ok())
                    .unwrap_or(false);
            let cycle_ok = cycle_disabled
                || cycle_hotkey
                    .map(|(mods, key)| RegisterHotKey(None, 2, mods, key).is_ok())
                    .unwrap_or(false);
            let _ = tx.send(SystemEvent::HotkeyStatus(toggle_ok && cycle_ok));

            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    match msg.wParam.0 {
                        1 => {
                            let _ = tx.send(SystemEvent::ToggleBoost);
                        }
                        2 => {
                            let _ = tx.send(SystemEvent::CycleProfile);
                        }
                        _ => {}
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = UnregisterHotKey(None, 1);
            let _ = UnregisterHotKey(None, 2);
            let _ = UnhookWinEvent(hook);
        })
        .map(|_| ())
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.0.is_null() {
        return;
    }
    let Some(tx) = SENDER.get() else {
        return;
    };
    let _ = tx.send(SystemEvent::Focus(unsafe { foreground_from_window(hwnd) }));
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

    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok();
    let path = process.and_then(|process| {
        let mut buffer = vec![0u16; 1024];
        let mut size = buffer.len() as u32;
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
        .ok()
        .map(|_| String::from_utf16_lossy(&buffer[..size as usize]))
    });
    if let Some(process) = process {
        let _ = windows::Win32::Foundation::CloseHandle(process);
    }

    let exe = path
        .as_deref()
        .and_then(|p| std::path::Path::new(p).file_stem())
        .map(|s| s.to_string_lossy().to_lowercase());
    Foreground {
        pid,
        path,
        exe,
        device,
    }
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
