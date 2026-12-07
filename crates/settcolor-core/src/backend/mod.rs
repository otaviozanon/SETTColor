pub mod amd;
pub mod detect;
pub mod nvidia;

use crate::model::{ColorValues, Display, Vendor};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW, MonitorFromPoint,
};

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

pub fn primary_device() -> Option<String> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        device_from_monitor(monitor)
    }
}
