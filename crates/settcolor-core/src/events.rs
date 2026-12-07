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
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetMessageW, GetWindowThreadProcessId, MSG,
    PM_NOREMOVE, PeekMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT, WM_HOTKEY,
};

pub enum SystemEvent {
    Focus(Foreground),
    ToggleBoost,
    HotkeyStatus(bool),
}

static SENDER: OnceLock<Sender<SystemEvent>> = OnceLock::new();

pub fn spawn(tx: Sender<SystemEvent>) -> std::io::Result<()> {
    let _ = SENDER.set(tx.clone());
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

            let hotkey_ok =
                RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_V.0 as u32)
                    .is_ok();
            let _ = tx.send(SystemEvent::HotkeyStatus(hotkey_ok));

            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY && msg.wParam.0 == 1 {
                    let _ = tx.send(SystemEvent::ToggleBoost);
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = UnregisterHotKey(None, 1);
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
