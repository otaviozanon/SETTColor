use super::{BackendError, ColorBackend, Result, primary_device};
use crate::model::{Attr, Caps, ColorValues, Display, Range, Vendor};
use libloading::Library;
use std::ffi::c_void;

type AdlAlloc = unsafe extern "system" fn(i32) -> *mut c_void;
type MainControlCreate = unsafe extern "system" fn(Option<AdlAlloc>, i32) -> i32;
type MainControlDestroy = unsafe extern "system" fn() -> i32;
type NumberOfAdaptersGet = unsafe extern "system" fn(*mut i32) -> i32;
type AdapterInfoGet = unsafe extern "system" fn(*mut AdlAdapterInfo, i32) -> i32;
type AdapterActiveGet = unsafe extern "system" fn(i32, *mut i32) -> i32;
type DisplayInfoGet =
    unsafe extern "system" fn(i32, *mut i32, *mut *mut AdlDisplayInfo, i32) -> i32;
type ColorCapsGet = unsafe extern "system" fn(i32, i32, *mut i32, *mut i32) -> i32;
type ColorGet = unsafe extern "system" fn(
    i32,
    i32,
    i32,
    *mut i32,
    *mut i32,
    *mut i32,
    *mut i32,
    *mut i32,
) -> i32;
type ColorSet = unsafe extern "system" fn(i32, i32, i32, i32) -> i32;

const ADL_OK: i32 = 0;
const ADL_DISPLAY_COLOR_BRIGHTNESS: i32 = 1 << 0;
const ADL_DISPLAY_COLOR_CONTRAST: i32 = 1 << 1;
const ADL_DISPLAY_COLOR_SATURATION: i32 = 1 << 2;
const ADL_DISPLAY_COLOR_HUE: i32 = 1 << 3;
const ADL_MAX_ADAPTERS: usize = 40;

const ATTRS: [(Attr, i32); 4] = [
    (Attr::Brightness, ADL_DISPLAY_COLOR_BRIGHTNESS),
    (Attr::Contrast, ADL_DISPLAY_COLOR_CONTRAST),
    (Attr::Saturation, ADL_DISPLAY_COLOR_SATURATION),
    (Attr::Hue, ADL_DISPLAY_COLOR_HUE),
];

#[repr(C)]
#[derive(Clone, Copy)]
struct AdlAdapterInfo {
    size: i32,
    adapter_index: i32,
    udid: [u8; 256],
    bus_number: i32,
    device_number: i32,
    function_number: i32,
    vendor_id: i32,
    adapter_name: [u8; 256],
    display_name: [u8; 256],
    present: i32,
    exist: i32,
    driver_path: [u8; 256],
    driver_path_ext: [u8; 256],
    pnp_string: [u8; 256],
    os_display_index: i32,
}

impl Default for AdlAdapterInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AdlDisplayId {
    logical_index: i32,
    physical_index: i32,
    logical_adapter: i32,
    physical_adapter: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AdlDisplayInfo {
    display_id: AdlDisplayId,
    controller_index: i32,
    display_name: [u8; 256],
    manufacturer_name: [u8; 256],
    display_type: i32,
    output_type: i32,
    connector: i32,
    info_mask: i32,
    info_value: i32,
}

impl Default for AdlDisplayInfo {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
struct AdlAdapterInfoArray {
    info: [AdlAdapterInfo; ADL_MAX_ADAPTERS],
}

impl Default for AdlAdapterInfoArray {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

unsafe extern "system" fn adl_alloc(size: i32) -> *mut c_void {
    if size <= 0 {
        return std::ptr::null_mut();
    }
    unsafe { malloc(size as usize) }
}

#[link(name = "msvcrt")]
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

fn cstr(buf: &[u8]) -> String {
    let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..len]).to_string()
}

struct AdlDisplay {
    adapter: i32,
    index: i32,
    device: String,
    name: String,
    primary: bool,
    caps: Caps,
}

pub struct AmdBackend {
    _library: Library,
    destroy: MainControlDestroy,
    color_get: ColorGet,
    color_set: ColorSet,
    displays: Vec<AdlDisplay>,
}

impl AmdBackend {
    pub fn new() -> Result<Self> {
        unsafe {
            let library = Library::new("atiadlxx.dll")
                .map_err(|e| BackendError::NotAvailable(format!("atiadlxx.dll: {e}")))?;

            let create: MainControlCreate = *library
                .get(b"ADL_Main_Control_Create\0")
                .map_err(|e| BackendError::NotAvailable(format!("ADL_Main_Control_Create: {e}")))?;
            let destroy: MainControlDestroy =
                *library.get(b"ADL_Main_Control_Destroy\0").map_err(|e| {
                    BackendError::NotAvailable(format!("ADL_Main_Control_Destroy: {e}"))
                })?;
            let number_get: NumberOfAdaptersGet = *library
                .get(b"ADL_Adapter_NumberOfAdapters_Get\0")
                .map_err(|e| {
                    BackendError::NotAvailable(format!("ADL_Adapter_NumberOfAdapters_Get: {e}"))
                })?;
            let adapter_info_get: AdapterInfoGet =
                *library.get(b"ADL_Adapter_AdapterInfo_Get\0").map_err(|e| {
                    BackendError::NotAvailable(format!("ADL_Adapter_AdapterInfo_Get: {e}"))
                })?;
            let active_get: AdapterActiveGet = *library
                .get(b"ADL_Adapter_Active_Get\0")
                .map_err(|e| BackendError::NotAvailable(format!("ADL_Adapter_Active_Get: {e}")))?;
            let display_info_get: DisplayInfoGet =
                *library.get(b"ADL_Display_DisplayInfo_Get\0").map_err(|e| {
                    BackendError::NotAvailable(format!("ADL_Display_DisplayInfo_Get: {e}"))
                })?;
            let caps_get: ColorCapsGet =
                *library.get(b"ADL_Display_ColorCaps_Get\0").map_err(|e| {
                    BackendError::NotAvailable(format!("ADL_Display_ColorCaps_Get: {e}"))
                })?;
            let color_get: ColorGet = *library
                .get(b"ADL_Display_Color_Get\0")
                .map_err(|e| BackendError::NotAvailable(format!("ADL_Display_Color_Get: {e}")))?;
            let color_set: ColorSet = *library
                .get(b"ADL_Display_Color_Set\0")
                .map_err(|e| BackendError::NotAvailable(format!("ADL_Display_Color_Set: {e}")))?;

            let status = create(Some(adl_alloc), 1);
            if status != ADL_OK {
                return Err(BackendError::Call("ADL_Main_Control_Create", status));
            }

            let mut count = 0;
            let status = number_get(&mut count);
            if status != ADL_OK {
                let _ = destroy();
                return Err(BackendError::Call(
                    "ADL_Adapter_NumberOfAdapters_Get",
                    status,
                ));
            }

            let mut adapters = AdlAdapterInfoArray::default();
            for adapter in adapters.info.iter_mut() {
                adapter.size = std::mem::size_of::<AdlAdapterInfo>() as i32;
            }
            let status = adapter_info_get(
                adapters.info.as_mut_ptr(),
                std::mem::size_of::<AdlAdapterInfoArray>() as i32,
            );
            if status != ADL_OK {
                let _ = destroy();
                return Err(BackendError::Call("ADL_Adapter_AdapterInfo_Get", status));
            }

            let primary = primary_device();
            let mut displays = Vec::new();
            let debug = std::env::var_os("SETTCOLOR_DEBUG_ADL").is_some();
            if debug {
                eprintln!("ADL adapters: {count}, primary={primary:?}");
            }

            for adapter in adapters
                .info
                .iter()
                .take(count.clamp(0, ADL_MAX_ADAPTERS as i32) as usize)
            {
                if debug {
                    eprintln!(
                        "  adapter idx={} vendor={:#x} name={:?} display={:?} present={} exist={}",
                        adapter.adapter_index,
                        adapter.vendor_id,
                        cstr(&adapter.adapter_name),
                        cstr(&adapter.display_name),
                        adapter.present,
                        adapter.exist,
                    );
                }
                if adapter.vendor_id != 1002 || adapter.adapter_index < 0 {
                    continue;
                }
                let mut active = 0;
                if active_get(adapter.adapter_index, &mut active) != ADL_OK || active == 0 {
                    continue;
                }

                let mut display_count = 0;
                let mut display_ptr: *mut AdlDisplayInfo = std::ptr::null_mut();
                let status = display_info_get(
                    adapter.adapter_index,
                    &mut display_count,
                    &mut display_ptr,
                    1,
                );
                if status != ADL_OK || display_ptr.is_null() {
                    continue;
                }

                for index in 0..display_count.max(0) {
                    let info = std::ptr::read(display_ptr.add(index as usize));
                    if debug {
                        eprintln!(
                            "    display[{index}] logical={} logical_adapter={} name={:?}",
                            info.display_id.logical_index,
                            info.display_id.logical_adapter,
                            cstr(&info.display_name)
                        );
                    }
                    if info.display_id.logical_adapter != adapter.adapter_index {
                        continue;
                    }
                    let device = cstr(&adapter.display_name);
                    let name = cstr(&info.display_name);
                    let mut caps = Caps::default();

                    let mut caps_bits = 0;
                    let mut caps_valid = 0;
                    let caps_status = caps_get(
                        adapter.adapter_index,
                        info.display_id.logical_index,
                        &mut caps_bits,
                        &mut caps_valid,
                    );
                    if debug {
                        eprintln!(
                            "      caps_status={caps_status} caps={caps_bits} valid={caps_valid}"
                        );
                    }
                    if caps_status == ADL_OK {
                        let supported = caps_bits & caps_valid;
                        for (attr, bit) in ATTRS {
                            if supported & bit == 0 {
                                continue;
                            }
                            let (mut current, mut default, mut min, mut max, mut step) =
                                (0, 0, 0, 0, 0);
                            if color_get(
                                adapter.adapter_index,
                                info.display_id.logical_index,
                                bit,
                                &mut current,
                                &mut default,
                                &mut min,
                                &mut max,
                                &mut step,
                            ) == ADL_OK
                                && min < max
                            {
                                caps.set_range(
                                    attr,
                                    Range {
                                        min,
                                        max,
                                        default,
                                        step: step.max(1),
                                    },
                                );
                            }
                        }
                    }

                    if caps.saturation.is_none()
                        && caps.brightness.is_none()
                        && caps.contrast.is_none()
                        && caps.hue.is_none()
                    {
                        continue;
                    }

                    displays.push(AdlDisplay {
                        adapter: adapter.adapter_index,
                        index: info.display_id.logical_index,
                        device: device.clone(),
                        name: if name.is_empty() {
                            device.clone()
                        } else {
                            name
                        },
                        primary: primary.as_deref() == Some(device.as_str()),
                        caps,
                    });
                }

                free(display_ptr.cast());
            }

            if displays.is_empty() {
                let _ = destroy();
                return Err(BackendError::NotAvailable(
                    "ADL inicializou mas nenhum display AMD ativo foi encontrado".into(),
                ));
            }

            Ok(Self {
                _library: library,
                destroy,
                color_get,
                color_set,
                displays,
            })
        }
    }

    fn find(&self, device: &str) -> Result<&AdlDisplay> {
        self.displays
            .iter()
            .find(|d| d.device.eq_ignore_ascii_case(device))
            .ok_or_else(|| BackendError::DisplayNotFound(device.to_string()))
    }
}

impl ColorBackend for AmdBackend {
    fn vendor(&self) -> Vendor {
        Vendor::Amd
    }

    fn displays(&mut self) -> Result<Vec<Display>> {
        Ok(self
            .displays
            .iter()
            .map(|d| Display {
                device: d.device.clone(),
                name: d.name.clone(),
                primary: d.primary,
                caps: d.caps.clone(),
            })
            .collect())
    }

    fn get(&mut self, device: &str) -> Result<ColorValues> {
        let display = self.find(device)?;
        let mut values = ColorValues::new();
        for (attr, bit) in ATTRS {
            if !display.caps.supports(attr) {
                continue;
            }
            let (mut current, mut default, mut min, mut max, mut step) = (0, 0, 0, 0, 0);
            let status = unsafe {
                (self.color_get)(
                    display.adapter,
                    display.index,
                    bit,
                    &mut current,
                    &mut default,
                    &mut min,
                    &mut max,
                    &mut step,
                )
            };
            if status != ADL_OK {
                return Err(BackendError::Call("ADL_Display_Color_Get", status));
            }
            values.insert(attr, current);
        }
        Ok(values)
    }

    fn set(&mut self, device: &str, values: &ColorValues) -> Result<()> {
        let display = self.find(device)?;
        for (attr, bit) in ATTRS {
            let Some(value) = values.get(&attr) else {
                continue;
            };
            let Some(range) = display.caps.range(attr) else {
                continue;
            };
            let status = unsafe {
                (self.color_set)(display.adapter, display.index, bit, range.clamp(*value))
            };
            if status != ADL_OK {
                return Err(BackendError::Call("ADL_Display_Color_Set", status));
            }
        }
        Ok(())
    }
}

impl Drop for AmdBackend {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.destroy)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires AMD GPU"]
    fn amd_live_read_write_restore() {
        let mut backend = AmdBackend::new().expect("ADL");
        let displays = backend.displays().expect("displays");
        assert!(!displays.is_empty());
        for display in &displays {
            if !display.caps.supports(Attr::Saturation) {
                continue;
            }
            let before = backend.get(&display.device).unwrap();
            let original = before[&Attr::Saturation];
            let mut probe = before.clone();
            probe.insert(Attr::Saturation, original);
            backend.set(&display.device, &probe).unwrap();
            let after = backend.get(&display.device).unwrap();
            assert_eq!(after[&Attr::Saturation], original);
        }
    }
}
