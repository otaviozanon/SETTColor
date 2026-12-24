use super::wide;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, MF_POPUP, MF_STRING,
    MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, TPM_NONOTIFY,
    TrackPopupMenu, TranslateMessage, WM_APP, WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW,
};
use windows::core::{PCWSTR, w};

#[derive(Clone)]
pub enum TrayAction {
    Show,
    Quit,
    RestoreIcons(String),
}

const WM_TRAY: u32 = WM_APP + 1;
const ID_SHOW: usize = 1;
const ID_QUIT: usize = 2;
const ID_RESTORE_BASE: usize = 100;

type Handler = Box<dyn Fn(TrayAction) + Send + Sync>;

static HANDLER: OnceLock<Handler> = OnceLock::new();
static LABELS: OnceLock<(Vec<u16>, Vec<u16>, Vec<u16>)> = OnceLock::new();
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static LAYOUTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static MENU_LAYOUTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

pub fn set_icon_layouts(layouts: Vec<String>) {
    let storage = LAYOUTS.get_or_init(|| Mutex::new(Vec::new()));
    *storage.lock().unwrap_or_else(|e| e.into_inner()) = layouts;
}

/// `handler` runs on the tray thread for every action the user picks.
pub fn spawn(
    handler: impl Fn(TrayAction) + Send + Sync + 'static,
    show: &str,
    quit: &str,
    restore_icons: &str,
) -> std::io::Result<()> {
    let _ = HANDLER.set(Box::new(handler));
    let _ = LABELS.set((wide(show), wide(quit), wide(restore_icons)));
    std::thread::Builder::new()
        .name("settcolor-tray".into())
        .spawn(move || unsafe { run_loop() })
        .map(|_| ())
}

/// Shows a passive balloon next to the tray icon. Windows defers it while a fullscreen game runs.
pub fn notify(title: &str, text: &str) {
    let hwnd = TRAY_HWND.load(Ordering::Acquire);
    if hwnd == 0 {
        return;
    }
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(hwnd as *mut _),
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
        ..Default::default()
    };
    copy_truncated(&mut data.szInfoTitle, title);
    copy_truncated(&mut data.szInfo, text);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn copy_truncated(target: &mut [u16], text: &str) {
    let source = wide(text);
    let len = source.len().min(target.len() - 1);
    target[..len].copy_from_slice(&source[..len]);
    target[len] = 0;
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn run_loop() {
    let Ok(hinstance) = GetModuleHandleW(None) else {
        return;
    };
    let class = w!("SETTColorTrayWindow");
    let wndclass = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinstance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    RegisterClassW(&wndclass);

    let Ok(hwnd) = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class,
        w!("SETTColor"),
        Default::default(),
        0,
        0,
        0,
        0,
        None,
        None,
        Some(hinstance.into()),
        None,
    ) else {
        return;
    };

    let icon = load_icon();
    let has_icon = icon.is_some();
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon.unwrap_or_default(),
        ..Default::default()
    };
    copy_truncated(&mut data.szTip, "SETTColor");
    let added = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
    crate::logging::log(&format!("tray add={added} icon={has_icon}"));
    TRAY_HWND.store(hwnd.0 as isize, Ordering::Release);

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    TRAY_HWND.store(0, Ordering::Release);
    let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    if let Some(icon) = icon {
        let _ = DestroyIcon(icon);
    }
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TRAY => {
            match (lparam.0 as u32) & 0xFFFF {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => send(TrayAction::Show),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                ID_SHOW => {
                    crate::logging::log("tray menu show");
                    send(TrayAction::Show);
                }
                ID_QUIT => {
                    crate::logging::log("tray menu quit");
                    send(TrayAction::Quit);
                }
                id if id >= ID_RESTORE_BASE => {
                    let index = id - ID_RESTORE_BASE;
                    let key = MENU_LAYOUTS
                        .get()
                        .and_then(|menu| menu.lock().ok())
                        .and_then(|keys| keys.get(index).cloned());
                    if let Some(key) = key {
                        crate::logging::log(&format!("tray restore icons: {key}"));
                        send(TrayAction::RestoreIcons(key));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let labels = LABELS.get();
    let show = labels.map(|l| l.0.as_ptr()).unwrap_or_default();
    let quit = labels.map(|l| l.1.as_ptr()).unwrap_or_default();
    let restore_icons = labels.map(|l| l.2.as_ptr()).unwrap_or_default();
    let _ = AppendMenuW(menu, MF_STRING, ID_SHOW, PCWSTR(show));
    let layouts = LAYOUTS
        .get()
        .and_then(|storage| storage.lock().ok())
        .map(|storage| storage.clone())
        .unwrap_or_default();
    if !layouts.is_empty()
        && let Ok(submenu) = CreatePopupMenu()
    {
        for (index, key) in layouts.iter().enumerate() {
            let label = wide(key);
            let _ = AppendMenuW(
                submenu,
                MF_STRING,
                ID_RESTORE_BASE + index,
                PCWSTR(label.as_ptr()),
            );
        }
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            submenu.0 as usize,
            PCWSTR(restore_icons),
        );
        if let Ok(mut storage) = MENU_LAYOUTS.get_or_init(|| Mutex::new(Vec::new())).lock() {
            *storage = layouts;
        }
    }
    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, PCWSTR(quit));

    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_NONOTIFY, point.x, point.y, None, hwnd, None);
    let _ = DestroyMenu(menu);
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
}

fn send(action: TrayAction) {
    if let Some(handler) = HANDLER.get() {
        handler(action);
    }
}

fn load_icon() -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    let bytes = include_bytes!("../../assets/icon.ico");
    if bytes.len() < 22 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut chosen: Option<(usize, usize)> = None;
    for index in 0..count {
        let entry = 6 + index * 16;
        if entry + 16 > bytes.len() {
            break;
        }
        let width = bytes[entry] as u32;
        let height = bytes[entry + 1] as u32;
        let size = u32::from_le_bytes([
            bytes[entry + 8],
            bytes[entry + 9],
            bytes[entry + 10],
            bytes[entry + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            bytes[entry + 12],
            bytes[entry + 13],
            bytes[entry + 14],
            bytes[entry + 15],
        ]) as usize;
        if offset + size > bytes.len() {
            continue;
        }
        if width == 32 && height == 32 {
            chosen = Some((offset, size));
            break;
        }
        if chosen.is_none() {
            chosen = Some((offset, size));
        }
    }
    let (offset, size) = chosen?;
    let icon = unsafe {
        CreateIconFromResourceEx(
            &bytes[offset..offset + size],
            true,
            0x0003_0000,
            0,
            0,
            windows::Win32::UI::WindowsAndMessaging::LR_DEFAULTCOLOR,
        )
    }
    .ok()?;
    if icon.is_invalid() { None } else { Some(icon) }
}
