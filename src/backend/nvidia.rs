use super::{BackendError, ColorBackend, Result};
use crate::model::{Attr, Caps, ColorValues, Display, Range, Vendor};
use libloading::Library;
use std::ffi::{c_char, c_void};

const NVAPI_OK: i32 = 0;
const NVAPI_END_ENUMERATION: i32 = -7;
const NVAPI_DEVICE_NOT_FOUND: i32 = -6;

const F_INITIALIZE: u32 = 0x0150E828;
const F_ENUM_DISPLAY: u32 = 0x9ABDD40D;
const F_ASSOCIATED_DISPLAY_NAME: u32 = 0x22A78B05;
const F_ASSOCIATED_OUTPUT: u32 = 0xD995937E;
const F_GET_DVC_EX: u32 = 0x0E45002D;
const F_SET_DVC_EX: u32 = 0x4A82C2B1;
const F_GET_HUE: u32 = 0x95B64341;
const F_SET_HUE: u32 = 0xF5A0F22C;

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct DvcInfo {
    pub version: u32,
    pub current: i32,
    pub min: i32,
    pub max: i32,
    pub default: i32,
}

impl DvcInfo {
    pub fn new() -> Self {
        Self {
            version: std::mem::size_of::<Self>() as u32 | 0x10000,
            ..Default::default()
        }
    }
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct HueInfo {
    pub version: u32,
    pub current: i32,
    pub default: i32,
}

impl HueInfo {
    pub fn new() -> Self {
        Self {
            version: std::mem::size_of::<Self>() as u32 | 0x10000,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvStatus {
    Ok,
    EndEnumeration,
    DeviceNotFound,
    InvalidHandle,
    Other(i32),
}

impl NvStatus {
    pub fn from_code(code: i32) -> Self {
        match code {
            NVAPI_OK => Self::Ok,
            NVAPI_END_ENUMERATION => Self::EndEnumeration,
            NVAPI_DEVICE_NOT_FOUND => Self::DeviceNotFound,
            -8 => Self::InvalidHandle,
            other => Self::Other(other),
        }
    }

    pub fn is_ok(self) -> bool {
        self == Self::Ok
    }
}

type QueryInterface = unsafe extern "system" fn(u32) -> *mut c_void;
type Initialize = unsafe extern "system" fn() -> i32;
// NvDisplayHandle is an opaque pointer (NV_DECLARE_HANDLE), 8 bytes on x64.
type EnumDisplay = unsafe extern "system" fn(u32, *mut usize) -> i32;
type AssociatedDisplayName = unsafe extern "system" fn(usize, *mut c_char) -> i32;
type AssociatedOutput = unsafe extern "system" fn(usize, *mut u32) -> i32;
type GetDvc = unsafe extern "system" fn(usize, u32, *mut DvcInfo) -> i32;
type SetDvc = unsafe extern "system" fn(usize, u32, *const DvcInfo) -> i32;
type GetHue = unsafe extern "system" fn(usize, u32, *mut HueInfo) -> i32;
type SetHue = unsafe extern "system" fn(usize, u32, i32) -> i32;

pub struct NvidiaBackend {
    _library: Library,
    get_dvc: GetDvc,
    set_dvc: SetDvc,
    get_hue: GetHue,
    set_hue: SetHue,
    displays: Vec<NvDisplay>,
}

struct NvDisplay {
    device: String,
    name: String,
    handle: usize,
    output: u32,
    dvc: Option<DvcInfo>,
    hue: Option<HueInfo>,
}

impl NvidiaBackend {
    pub fn new() -> Result<Self> {
        unsafe {
            let library = Library::new("nvapi64.dll")
                .map_err(|e| BackendError::NotAvailable(format!("nvapi64.dll: {e}")))?;
            let query: QueryInterface = *library
                .get(b"nvapi_QueryInterface\0")
                .map_err(|e| BackendError::NotAvailable(format!("nvapi_QueryInterface: {e}")))?;

            fn resolve<T: Copy>(query: QueryInterface, id: u32, name: &str) -> Result<T> {
                let ptr = unsafe { query(id) };
                if ptr.is_null() {
                    return Err(BackendError::NotAvailable(format!(
                        "{name} ausente no driver"
                    )));
                }
                Ok(unsafe { std::mem::transmute_copy(&ptr) })
            }

            let initialize: Initialize = resolve(query, F_INITIALIZE, "NvAPI_Initialize")?;
            let enum_display: EnumDisplay =
                resolve(query, F_ENUM_DISPLAY, "NvAPI_EnumNvidiaDisplayHandle")?;
            let associated_name: AssociatedDisplayName = resolve(
                query,
                F_ASSOCIATED_DISPLAY_NAME,
                "NvAPI_GetAssociatedNvidiaDisplayName",
            )?;
            let associated_output: AssociatedOutput = resolve(
                query,
                F_ASSOCIATED_OUTPUT,
                "NvAPI_GetAssociatedDisplayOutputId",
            )?;
            let get_dvc: GetDvc = resolve(query, F_GET_DVC_EX, "NvAPI_GetDVCInfoEx")?;
            let set_dvc: SetDvc = resolve(query, F_SET_DVC_EX, "NvAPI_SetDVCLevelEx")?;
            let get_hue: GetHue = resolve(query, F_GET_HUE, "NvAPI_GetHUEInfo")?;
            let set_hue: SetHue = resolve(query, F_SET_HUE, "NvAPI_SetHUEAngle")?;

            let status = initialize();
            if !NvStatus::from_code(status).is_ok() {
                return Err(BackendError::Call("NvAPI_Initialize", status));
            }

            let mut displays = Vec::new();
            let mut skipped = Vec::new();
            let mut index = 0u32;
            loop {
                let mut handle = 0usize;
                let status = enum_display(index, &mut handle);
                match NvStatus::from_code(status) {
                    NvStatus::Ok => {}
                    NvStatus::EndEnumeration | NvStatus::DeviceNotFound => break,
                    other => {
                        return Err(BackendError::Call(
                            "NvAPI_EnumNvidiaDisplayHandle",
                            other_code(other),
                        ));
                    }
                }
                index += 1;

                let mut name_buffer = [0i8; 64];
                let mut output = 0u32;
                let name_status = associated_name(handle, name_buffer.as_mut_ptr());
                if !NvStatus::from_code(name_status).is_ok() {
                    skipped.push(format!(
                        "display #{index}: NvAPI_GetAssociatedNvidiaDisplayName código {name_status}"
                    ));
                    continue;
                }
                let len = name_buffer
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(name_buffer.len());
                let device = String::from_utf8_lossy(
                    &name_buffer[..len]
                        .iter()
                        .map(|c| *c as u8)
                        .collect::<Vec<u8>>(),
                )
                .to_string();
                if device.is_empty() {
                    skipped.push(format!("display #{index}: nome vazio"));
                    continue;
                }
                let _ = associated_output(handle, &mut output);

                let mut dvc_info = DvcInfo::new();
                let dvc_status = get_dvc(handle, output, &mut dvc_info);
                let dvc =
                    (dvc_status == NVAPI_OK && dvc_info.min < dvc_info.max).then_some(dvc_info);

                let mut hue_info = HueInfo::new();
                let hue_status = get_hue(handle, output, &mut hue_info);
                let hue = (hue_status == NVAPI_OK).then_some(hue_info);

                if dvc.is_none() && hue.is_none() {
                    skipped.push(format!(
                        "{device}: GetDVCInfoEx código {dvc_status}, GetHUEInfo código {hue_status}"
                    ));
                    continue;
                }

                displays.push(NvDisplay {
                    device: device.clone(),
                    name: device,
                    handle,
                    output,
                    dvc,
                    hue,
                });
            }

            if displays.is_empty() {
                return Err(BackendError::NotAvailable(no_display_message(
                    index, &skipped,
                )));
            }

            Ok(Self {
                _library: library,
                get_dvc,
                set_dvc,
                get_hue,
                set_hue,
                displays,
            })
        }
    }

    fn find(&self, device: &str) -> Result<&NvDisplay> {
        self.displays
            .iter()
            .find(|d| d.device.eq_ignore_ascii_case(device))
            .ok_or_else(|| BackendError::DisplayNotFound(device.to_string()))
    }
}

fn no_display_message(enumerated: u32, skipped: &[String]) -> String {
    if enumerated == 0 {
        return "NVAPI ok, mas nenhum monitor está ligado na GPU NVIDIA. Comum em notebooks \
                com Optimus: a tela é controlada pela GPU integrada."
            .into();
    }
    format!(
        "NVAPI ok, {enumerated} display(s) NVIDIA sem suporte a DVC/HUE:\n  {}",
        skipped.join("\n  ")
    )
}

fn other_code(status: NvStatus) -> i32 {
    match status {
        NvStatus::Other(code) => code,
        _ => 0,
    }
}

impl ColorBackend for NvidiaBackend {
    fn vendor(&self) -> Vendor {
        Vendor::Nvidia
    }

    fn displays(&mut self) -> Result<Vec<Display>> {
        Ok(self
            .displays
            .iter()
            .map(|d| {
                let mut caps = Caps::default();
                if let Some(info) = d.dvc {
                    caps.set_range(
                        Attr::Saturation,
                        Range {
                            min: info.min,
                            max: info.max,
                            default: info.default,
                            step: 1,
                        },
                    );
                }
                if let Some(info) = d.hue {
                    let min = info.default.min(info.current) - 180;
                    let max = info.default.max(info.current) + 180;
                    caps.set_range(
                        Attr::Hue,
                        Range {
                            min,
                            max,
                            default: info.default,
                            step: 1,
                        },
                    );
                }
                Display {
                    device: d.device.clone(),
                    name: d.name.clone(),
                    primary: super::primary_device().as_deref() == Some(d.device.as_str()),
                    caps,
                }
            })
            .collect())
    }

    fn get(&mut self, device: &str) -> Result<ColorValues> {
        let display = self.find(device)?;
        let mut values = ColorValues::new();
        if display.dvc.is_some() {
            let mut current = DvcInfo::new();
            let status = unsafe { (self.get_dvc)(display.handle, display.output, &mut current) };
            if status != NVAPI_OK {
                return Err(BackendError::Call("NvAPI_GetDVCInfoEx", status));
            }
            values.insert(Attr::Saturation, current.current);
        }
        if display.hue.is_some() {
            let mut current = HueInfo::new();
            let status = unsafe { (self.get_hue)(display.handle, display.output, &mut current) };
            if status != NVAPI_OK {
                return Err(BackendError::Call("NvAPI_GetHUEInfo", status));
            }
            values.insert(Attr::Hue, current.current);
        }
        Ok(values)
    }

    fn set(&mut self, device: &str, values: &ColorValues) -> Result<()> {
        let display = self.find(device)?;
        if let Some(value) = values.get(&Attr::Saturation)
            && let Some(info) = display.dvc
        {
            let mut payload = info;
            payload.current = (*value).clamp(info.min, info.max);
            let status = unsafe { (self.set_dvc)(display.handle, display.output, &payload) };
            if status != NVAPI_OK {
                return Err(BackendError::Call("NvAPI_SetDVCLevelEx", status));
            }
        }
        if let Some(value) = values.get(&Attr::Hue)
            && let Some(info) = display.hue
        {
            let angle = (*value).clamp(info.default - 180, info.default + 180);
            let status = unsafe { (self.set_hue)(display.handle, display.output, angle) };
            if status != NVAPI_OK {
                return Err(BackendError::Call("NvAPI_SetHUEAngle", status));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dvc_struct_layout_matches_driver() {
        assert_eq!(std::mem::size_of::<DvcInfo>(), 20);
        assert_eq!(DvcInfo::new().version, 20 | 0x10000);
    }

    #[test]
    fn hue_struct_layout_matches_driver() {
        assert_eq!(std::mem::size_of::<HueInfo>(), 12);
        assert_eq!(HueInfo::new().version, 12 | 0x10000);
    }

    #[test]
    fn status_ok_and_failure_map() {
        assert!(NvStatus::from_code(0).is_ok());
        assert_eq!(NvStatus::from_code(-6), NvStatus::DeviceNotFound);
        assert_eq!(NvStatus::from_code(-8), NvStatus::InvalidHandle);
    }
}
