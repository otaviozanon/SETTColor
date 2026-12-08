use super::{BackendError, ColorBackend, Result};
use crate::model::{Caps, ColorValues, Display, Vendor};
use crate::win::{from_wide, wide};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW,
    EnumDisplayDevicesW,
};
use windows::core::PCWSTR;

/// Lists every active monitor without driver color controls; only the gamma layer applies.
pub struct GenericBackend {
    displays: Vec<Display>,
}

impl GenericBackend {
    pub fn new() -> Result<Self> {
        let displays = active_displays();
        if displays.is_empty() {
            return Err(BackendError::NotAvailable(
                "nenhum monitor ativo encontrado".into(),
            ));
        }
        Ok(Self { displays })
    }
}

fn display_device(parent: Option<&[u16]>, index: u32) -> Option<DISPLAY_DEVICEW> {
    let mut device = DISPLAY_DEVICEW {
        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    let parent = parent.map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr()));
    unsafe { EnumDisplayDevicesW(parent, index, &mut device, 0) }
        .as_bool()
        .then_some(device)
}

fn active_displays() -> Vec<Display> {
    let mut displays = Vec::new();
    for index in 0.. {
        let Some(adapter) = display_device(None, index) else {
            break;
        };
        if !adapter
            .StateFlags
            .contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
        {
            continue;
        }
        let device = from_wide(&adapter.DeviceName);
        let monitor = display_device(Some(&wide(&device)), 0)
            .map(|m| from_wide(&m.DeviceString))
            .filter(|name| !name.is_empty());
        displays.push(Display {
            name: monitor.unwrap_or_else(|| device.clone()),
            primary: adapter.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE),
            device,
            caps: Caps::default(),
        });
    }
    displays
}

impl ColorBackend for GenericBackend {
    fn vendor(&self) -> Vendor {
        Vendor::Generic
    }

    fn displays(&mut self) -> Result<Vec<Display>> {
        Ok(self.displays.clone())
    }

    fn get(&mut self, _display: &str) -> Result<ColorValues> {
        Ok(ColorValues::new())
    }

    fn set(&mut self, _display: &str, _values: &ColorValues) -> Result<()> {
        Ok(())
    }
}
