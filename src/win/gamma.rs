use super::wide;
use crate::gamma::{self, GammaCurve, Ramp};
use crate::worker::GammaOps;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{CreateDCW, DeleteDC, HDC};
use windows::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
use windows::core::PCWSTR;

/// Present while a non-neutral ramp is applied; a leftover means the last run did not restore.
fn marker_path() -> std::path::PathBuf {
    crate::config::app_dir().join("gamma-active")
}

#[derive(Default)]
pub struct Win32Gamma {
    base: HashMap<String, Ramp>,
    limited: HashSet<String>,
}

impl Win32Gamma {
    pub fn new() -> Self {
        Self::default()
    }

    fn with_dc<T>(device: &str, f: impl FnOnce(HDC) -> T) -> Option<T> {
        let name = wide(device);
        let hdc = unsafe { CreateDCW(PCWSTR(name.as_ptr()), PCWSTR::null(), PCWSTR::null(), None) };
        if hdc.is_invalid() {
            return None;
        }
        let result = f(hdc);
        let _ = unsafe { DeleteDC(hdc) };
        Some(result)
    }

    fn set_ramp(device: &str, ramp: &Ramp) -> Result<(), String> {
        let ok = Self::with_dc(device, |hdc| unsafe {
            SetDeviceGammaRamp(hdc, ramp.as_ptr() as *const c_void).as_bool()
        })
        .ok_or_else(|| format!("{device}: CreateDC falhou"))?;
        if ok {
            Ok(())
        } else {
            Err(format!(
                "{device}: o Windows recusou a curva de gamma (valor extremo demais)"
            ))
        }
    }
}

impl GammaOps for Win32Gamma {
    fn capture(&mut self, device: &str) -> bool {
        let mut ramp: Ramp = [[0; 256]; 3];
        let ok = Self::with_dc(device, |hdc| unsafe {
            GetDeviceGammaRamp(hdc, ramp.as_mut_ptr() as *mut c_void).as_bool()
        })
        .unwrap_or(false);
        if !ok {
            return false;
        }
        let leftover = marker_path().exists();
        self.base.insert(
            device.to_string(),
            if leftover { gamma::identity() } else { ramp },
        );
        true
    }

    fn apply(&mut self, device: &str, curve: &GammaCurve) -> Result<(), String> {
        let base = self
            .base
            .get(device)
            .copied()
            .unwrap_or_else(gamma::identity);
        let target = gamma::build(curve, &base);
        if !curve.is_neutral() {
            let _ = std::fs::write(marker_path(), b"1");
        }
        let error = match Self::set_ramp(device, &target) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        // Windows rejects ramps too far from identity; use the strongest one it accepts.
        for step in (1..10).rev() {
            let strength = f64::from(step) / 10.0;
            if Self::set_ramp(device, &gamma::blend(&base, &target, strength)).is_ok() {
                let limited = format!("{device}: curva limitada pelo Windows a {step}0%");
                if self.limited.insert(limited.clone()) {
                    crate::logging::log(&limited);
                }
                return Ok(());
            }
        }
        Err(error)
    }

    fn restore_all(&mut self) {
        for (device, base) in &self.base {
            let _ = Self::set_ramp(device, base);
        }
        let _ = std::fs::remove_file(marker_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::ColorBackend;

    fn read_ramp(device: &str) -> Ramp {
        let mut ramp: Ramp = [[0; 256]; 3];
        Win32Gamma::with_dc(device, |hdc| unsafe {
            GetDeviceGammaRamp(hdc, ramp.as_mut_ptr() as *mut c_void)
        });
        ramp
    }

    /// Changes the real screen colors for a few seconds. Run with `--ignored`.
    #[test]
    #[ignore]
    fn hardware_apply_and_restore() {
        let mut backend = crate::backend::generic::GenericBackend::new().unwrap();
        let displays = backend.displays().unwrap();
        let device = &displays.iter().find(|d| d.primary).unwrap().device;
        let mut gamma = Win32Gamma::new();
        assert!(gamma.capture(device), "capture {device}");
        let original = read_ramp(device);

        for kelvin in [3400, 2700, 1900] {
            let curve = GammaCurve {
                kelvin,
                ..GammaCurve::default()
            };
            let result = gamma.apply(device, &curve);
            let ramp = read_ramp(device);
            println!(
                "{device} {kelvin}K -> {result:?}, blue[255]={} red[255]={}",
                ramp[2][255], ramp[0][255]
            );
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        let lifted = GammaCurve {
            shadows: 0.2,
            midtones: 1.3,
            ..GammaCurve::default()
        };
        println!("shadows/midtones -> {:?}", gamma.apply(device, &lifted));
        std::thread::sleep(std::time::Duration::from_millis(1500));

        gamma.restore_all();
        assert_eq!(read_ramp(device), original);
        assert!(!marker_path().exists());
    }
}
