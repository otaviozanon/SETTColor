use super::{from_wide, wide};
use crate::model::IconPosition;
use crate::worker::DesktopIconOps;
use std::ffi::c_void;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
};
use windows::Win32::UI::Controls::{
    LVIF_TEXT, LVITEMW, LVM_GETITEMCOUNT, LVM_GETITEMPOSITION, LVM_GETITEMTEXTW,
    LVM_SETITEMPOSITION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetClientRect,
    GetWindowThreadProcessId, SendMessageW,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

const TEXT_CHARS: usize = 512;
/// Explorer relayouts the icons asynchronously after a display change; writing the old
/// positions before it handles WM_DISPLAYCHANGE lets it overwrite them.
const RESTORE_DELAY: Duration = Duration::from_millis(400);

pub struct Win32DesktopIcons;

impl DesktopIconOps for Win32DesktopIcons {
    fn capture(&mut self) -> Result<Vec<IconPosition>, String> {
        let list = RemoteList::open()?;
        let count = list.count();
        let mut positions = Vec::with_capacity(count);
        for index in 0..count {
            let name = list.name(index)?;
            if name.is_empty() {
                continue;
            }
            let point = list.position(index)?;
            positions.push(IconPosition {
                name,
                x: point.x,
                y: point.y,
            });
        }
        Ok(positions)
    }

    fn restore(&mut self, positions: &[IconPosition]) -> Result<(), String> {
        if positions.is_empty() {
            return Ok(());
        }
        std::thread::sleep(RESTORE_DELAY);
        let list = RemoteList::open()?;
        let mut rect = RECT::default();
        unsafe { GetClientRect(list.listview, &mut rect) }
            .map_err(|e| format!("GetClientRect: {e}"))?;
        if !layout_fits(positions, rect.right, rect.bottom) {
            return Err("layout não corresponde à resolução atual".into());
        }
        let count = list.count();
        unsafe {
            for index in 0..count {
                let name = list.name(index)?;
                let Some(position) = positions.iter().find(|p| p.name == name) else {
                    continue;
                };
                let x = (position.x as u32) & 0xffff;
                let y = (position.y as u32) & 0xffff;
                let packed = ((y << 16) | x) as isize;
                SendMessageW(
                    list.listview,
                    LVM_SETITEMPOSITION,
                    Some(WPARAM(index)),
                    Some(LPARAM(packed)),
                );
            }
        }
        Ok(())
    }
}

fn layout_fits(positions: &[IconPosition], width: i32, height: i32) -> bool {
    positions
        .iter()
        .all(|p| p.x >= 0 && p.y >= 0 && p.x < width && p.y < height)
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct RemoteBuffer {
    process: HANDLE,
    ptr: *mut c_void,
}

impl RemoteBuffer {
    fn new(process: HANDLE, size: usize) -> Result<Self, String> {
        let ptr = unsafe {
            VirtualAllocEx(
                process,
                None,
                size,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if ptr.is_null() {
            return Err("VirtualAllocEx falhou".into());
        }
        Ok(Self { process, ptr })
    }

    fn address(&self, offset: usize) -> *mut c_void {
        unsafe { self.ptr.cast::<u8>().add(offset).cast() }
    }

    fn write<T>(&self, value: &T, offset: usize) -> Result<(), String> {
        unsafe {
            WriteProcessMemory(
                self.process,
                self.address(offset),
                value as *const T as *const c_void,
                std::mem::size_of::<T>(),
                None,
            )
        }
        .map_err(|e| format!("WriteProcessMemory: {e}"))
    }

    fn read<T>(&self, offset: usize) -> Result<T, String> {
        let mut value = std::mem::MaybeUninit::<T>::zeroed();
        unsafe {
            ReadProcessMemory(
                self.process,
                self.address(offset),
                value.as_mut_ptr() as *mut c_void,
                std::mem::size_of::<T>(),
                None,
            )
        }
        .map_err(|e| format!("ReadProcessMemory: {e}"))?;
        Ok(unsafe { value.assume_init() })
    }

    fn read_slice(&self, target: &mut [u16], offset: usize) -> Result<(), String> {
        unsafe {
            ReadProcessMemory(
                self.process,
                self.address(offset),
                target.as_mut_ptr() as *mut c_void,
                std::mem::size_of_val(target),
                None,
            )
        }
        .map_err(|e| format!("ReadProcessMemory: {e}"))
    }
}

impl Drop for RemoteBuffer {
    fn drop(&mut self) {
        let _ = unsafe { VirtualFreeEx(self.process, self.ptr, 0, MEM_RELEASE) };
    }
}

struct RemoteList {
    listview: HWND,
    _process: ProcessHandle,
    memory: RemoteBuffer,
    text_offset: usize,
    point_offset: usize,
}

impl RemoteList {
    fn open() -> Result<Self, String> {
        let listview = desktop_listview()
            .ok_or_else(|| "ícones da área de trabalho não encontrados".to_string())?;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(listview, Some(&mut pid)) };
        if pid == 0 {
            return Err("processo do Explorer não encontrado".into());
        }
        let process = unsafe {
            OpenProcess(
                PROCESS_QUERY_INFORMATION
                    | PROCESS_VM_OPERATION
                    | PROCESS_VM_READ
                    | PROCESS_VM_WRITE,
                false,
                pid,
            )
        }
        .map_err(|e| format!("OpenProcess: {e}"))?;
        let process = ProcessHandle(process);
        let item_size = std::mem::size_of::<LVITEMW>();
        let text_offset = item_size;
        let point_offset = text_offset + TEXT_CHARS * 2;
        let memory = RemoteBuffer::new(process.0, point_offset + std::mem::size_of::<POINT>())?;
        Ok(Self {
            listview,
            _process: process,
            memory,
            text_offset,
            point_offset,
        })
    }

    fn count(&self) -> usize {
        let count = unsafe { SendMessageW(self.listview, LVM_GETITEMCOUNT, None, None) }.0;
        count.max(0) as usize
    }

    fn name(&self, index: usize) -> Result<String, String> {
        let text_ptr = self.memory.address(self.text_offset).cast::<u16>();
        let item = LVITEMW {
            mask: LVIF_TEXT,
            iItem: index as i32,
            pszText: PWSTR(text_ptr),
            cchTextMax: TEXT_CHARS as i32,
            ..Default::default()
        };
        self.memory.write(&item, 0)?;
        let len = unsafe {
            SendMessageW(
                self.listview,
                LVM_GETITEMTEXTW,
                Some(WPARAM(index)),
                Some(LPARAM(self.memory.ptr as isize)),
            )
        }
        .0;
        if len <= 0 {
            return Ok(String::new());
        }
        let len = (len as usize).min(TEXT_CHARS);
        let mut text = vec![0u16; len];
        self.memory.read_slice(&mut text, self.text_offset)?;
        Ok(String::from_utf16_lossy(&text)
            .trim_end_matches('\0')
            .to_string())
    }

    fn position(&self, index: usize) -> Result<POINT, String> {
        let ok = unsafe {
            SendMessageW(
                self.listview,
                LVM_GETITEMPOSITION,
                Some(WPARAM(index)),
                Some(LPARAM(self.memory.address(self.point_offset) as isize)),
            )
        }
        .0;
        if ok == 0 {
            return Err(format!("posição do ícone {index} indisponível"));
        }
        self.memory.read(self.point_offset)
    }
}

fn desktop_listview() -> Option<HWND> {
    let defview = find_defview()?;
    let class = wide("SysListView32");
    let window = wide("FolderView");
    unsafe {
        FindWindowExW(
            Some(defview),
            None,
            PCWSTR(class.as_ptr()),
            PCWSTR(window.as_ptr()),
        )
    }
    .ok()
}

fn find_defview() -> Option<HWND> {
    let progman_class = wide("Progman");
    let defview_class = wide("SHELLDLL_DefView");
    unsafe {
        if let Ok(progman) = FindWindowW(PCWSTR(progman_class.as_ptr()), PCWSTR::null())
            && let Ok(view) = FindWindowExW(
                Some(progman),
                None,
                PCWSTR(defview_class.as_ptr()),
                PCWSTR::null(),
            )
        {
            return Some(view);
        }
        let mut found = HWND::default();
        let _ = EnumWindows(
            Some(find_workerw_defview),
            LPARAM(&mut found as *mut HWND as isize),
        );
        (!found.is_invalid()).then_some(found)
    }
}

unsafe extern "system" fn find_workerw_defview(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    if len > 0 && from_wide(&class[..len as usize]) == "WorkerW" {
        let defview_class = wide("SHELLDLL_DefView");
        if let Ok(view) = unsafe {
            FindWindowExW(
                Some(hwnd),
                None,
                PCWSTR(defview_class.as_ptr()),
                PCWSTR::null(),
            )
        } {
            unsafe { *(lparam.0 as *mut HWND) = view };
            return BOOL(0);
        }
    }
    BOOL(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_must_fit_current_desktop() {
        let inside = IconPosition {
            name: "A".into(),
            x: 3700,
            y: 900,
        };
        let outside = IconPosition {
            name: "B".into(),
            x: 3900,
            y: 900,
        };
        assert!(layout_fits(std::slice::from_ref(&inside), 3840, 1132));
        assert!(!layout_fits(&[inside, outside], 3840, 1132));
    }

    #[test]
    #[ignore]
    fn captures_real_desktop_icons() {
        let positions = Win32DesktopIcons.capture().unwrap();
        assert!(!positions.is_empty());
        Win32DesktopIcons.restore(&positions).unwrap();
        let after = Win32DesktopIcons.capture().unwrap();
        assert_eq!(positions, after);
    }
}
