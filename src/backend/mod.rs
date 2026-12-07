pub mod amd;
pub mod detect;
pub mod nvidia;

use crate::model::{ColorValues, Display, Vendor};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY,
    MONITORINFOEXW, MonitorFromPoint,
};
use windows::core::PCWSTR;

pub fn device_from_monitor(monitor: HMONITOR) -> Option<String> {
    unsafe {
        let mut info = MONITORINFOEXW {
            monitorInfo: windows::Win32::Graphics::Gdi::MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
            let len = info
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szDevice.len());
            Some(String::from_utf16_lossy(&info.szDevice[..len]))
        } else {
            None
        }
    }
}

#[derive(Debug)]
pub enum BackendError {
    NotAvailable(String),
    Call(&'static str, i32),
    DisplayNotFound(String),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable(s) => write!(f, "backend indisponível: {s}"),
            Self::Call(name, code) => write!(f, "{name} falhou (código {code})"),
            Self::DisplayNotFound(d) => write!(f, "display {d} não encontrado"),
        }
    }
}

pub type Result<T> = std::result::Result<T, BackendError>;

pub trait ColorBackend: Send {
    fn vendor(&self) -> Vendor;
    fn displays(&mut self) -> Result<Vec<Display>>;
    fn get(&mut self, display: &str) -> Result<ColorValues>;
    fn set(&mut self, display: &str, values: &ColorValues) -> Result<()>;
}

impl<T: ColorBackend + ?Sized> ColorBackend for Box<T> {
    fn vendor(&self) -> Vendor {
        (**self).vendor()
    }
    fn displays(&mut self) -> Result<Vec<Display>> {
        (**self).displays()
    }
    fn get(&mut self, display: &str) -> Result<ColorValues> {
        (**self).get(display)
    }
    fn set(&mut self, display: &str, values: &ColorValues) -> Result<()> {
        (**self).set(display, values)
    }
}

pub fn display_adapter_name() -> Option<String> {
    unsafe {
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if EnumDisplayDevicesW(PCWSTR::null(), 0, &mut device, 0).as_bool() {
            let len = device
                .DeviceString
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(device.DeviceString.len());
            let name = String::from_utf16_lossy(&device.DeviceString[..len]);
            if !name.is_empty() {
                return Some(name);
            }
        }
        None
    }
}

pub fn primary_device() -> Option<String> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        device_from_monitor(monitor)
    }
}
