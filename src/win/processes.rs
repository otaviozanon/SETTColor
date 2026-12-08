use super::{from_wide, process_image_path};
use std::collections::HashMap;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::BOOL;

#[derive(Clone)]
pub struct ProcessEntry {
    pub name: String,
    pub path: String,
    /// Title of a visible top-level window, if the process has one.
    pub title: Option<String>,
    /// Lowercase name, path and title, precomputed for the filter box.
    pub search: String,
}

pub fn running_processes() -> Vec<ProcessEntry> {
    let titles = window_titles();
    let mut by_path: HashMap<String, ProcessEntry> = HashMap::new();
    for (pid, name, path) in snapshot() {
        let title = titles.get(&pid).cloned();
        by_path
            .entry(path.to_lowercase())
            .and_modify(|entry| {
                if entry.title.is_none() {
                    entry.title = title.clone();
                }
            })
            .or_insert(ProcessEntry {
                name,
                path,
                title,
                search: String::new(),
            });
    }
    let mut entries: Vec<ProcessEntry> = by_path.into_values().collect();
    for entry in &mut entries {
        entry.search = format!(
            "{}\n{}\n{}",
            entry.name,
            entry.path,
            entry.title.as_deref().unwrap_or_default()
        )
        .to_lowercase();
    }
    entries.sort_by_cached_key(|entry| (entry.title.is_none(), entry.name.to_lowercase()));
    entries
}

fn snapshot() -> Vec<(u32, String, String)> {
    let mut entries = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return entries;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                if let Some(path) = process_image_path(entry.th32ProcessID) {
                    let name = from_wide(&entry.szExeFile);
                    if !path.is_empty() && Path::new(&path).extension().is_some_and(|e| e == "exe")
                    {
                        entries.push((entry.th32ProcessID, name, path));
                    }
                }
                entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    entries
}

fn window_titles() -> HashMap<u32, String> {
    let mut titles: HashMap<u32, String> = HashMap::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect_title),
            LPARAM(&mut titles as *mut HashMap<u32, String> as isize),
        );
    }
    titles
}

unsafe extern "system" fn collect_title(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let titles = unsafe { &mut *(lparam.0 as *mut HashMap<u32, String>) };
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
    if visible && !owned {
        let mut buffer = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, &mut buffer) }.max(0) as usize;
        if len > 0 {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            titles
                .entry(pid)
                .or_insert_with(|| String::from_utf16_lossy(&buffer[..len]));
        }
    }
    true.into()
}

pub fn exe_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}
