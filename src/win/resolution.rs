use super::wide;
use crate::model::DisplayMode;
use windows::Win32::Graphics::Gdi::{
    CDS_TYPE, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_DISPLAYFREQUENCY,
    DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS,
    ENUM_DISPLAY_SETTINGS_MODE, EnumDisplaySettingsExW,
};
use windows::core::PCWSTR;

pub struct Win32Resolution;

impl Win32Resolution {
    pub fn list_modes(device: &str) -> Result<Vec<DisplayMode>, String> {
        let wide = wide(device);
        let mut modes = Vec::new();
        let mut index = 0u32;
        loop {
            let mut devmode = devmode_zeroed();
            let ok = unsafe {
                EnumDisplaySettingsExW(
                    PCWSTR(wide.as_ptr()),
                    ENUM_DISPLAY_SETTINGS_MODE(index),
                    &mut devmode,
                    ENUM_DISPLAY_SETTINGS_FLAGS(0),
                )
            };
            if !ok.as_bool() {
                break;
            }
            let mode = DisplayMode {
                width: devmode.dmPelsWidth,
                height: devmode.dmPelsHeight,
                refresh: devmode.dmDisplayFrequency,
            };
            if mode.width > 0 && mode.height > 0 && !modes.contains(&mode) {
                modes.push(mode);
            }
            index += 1;
        }
        Ok(modes)
    }

    pub fn current_mode(device: &str) -> Result<DisplayMode, String> {
        let wide = wide(device);
        let mut devmode = devmode_zeroed();
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(wide.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut devmode,
                ENUM_DISPLAY_SETTINGS_FLAGS(0),
            )
        };
        if ok.as_bool() {
            Ok(DisplayMode {
                width: devmode.dmPelsWidth,
                height: devmode.dmPelsHeight,
                refresh: devmode.dmDisplayFrequency,
            })
        } else {
            Err(format!("não foi possível ler o modo atual de {device}"))
        }
    }

    pub fn apply_mode(device: &str, mode: &DisplayMode) -> Result<(), String> {
        let modes = Self::list_modes(device)?;
        let chosen = pick_mode(&modes, *mode).ok_or_else(|| {
            format!(
                "modo {}x{}@{} indisponível em {device}",
                mode.width, mode.height, mode.refresh
            )
        })?;
        let wide = wide(device);
        // Enumerated mode carries the target refresh's full DEVMODE; editing the current
        // mode fails with BADMODE when switching back to a larger resolution.
        let mut devmode = mode_devmode(device, chosen).ok_or_else(|| {
            format!(
                "modo {}x{}@{} não enumerado",
                chosen.width, chosen.height, chosen.refresh
            )
        })?;
        devmode.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;

        let result = unsafe {
            ChangeDisplaySettingsExW(
                PCWSTR(wide.as_ptr()),
                Some(&devmode),
                None,
                windows::Win32::Graphics::Gdi::CDS_UPDATEREGISTRY
                    | windows::Win32::Graphics::Gdi::CDS_NORESET,
                None,
            )
        };
        if result != DISP_CHANGE_SUCCESSFUL {
            return Err(format!("ChangeDisplaySettingsExW falhou: {result:?}"));
        }
        let apply =
            unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
        if apply != DISP_CHANGE_SUCCESSFUL {
            return Err(format!("aplicar modo falhou: {apply:?}"));
        }
        Ok(())
    }
}

impl crate::worker::ResolutionOps for Win32Resolution {
    fn current(&mut self, device: &str) -> std::result::Result<DisplayMode, String> {
        Self::current_mode(device)
    }

    fn apply(&mut self, device: &str, mode: &DisplayMode) -> std::result::Result<(), String> {
        Self::apply_mode(device, mode)
    }
}

fn devmode_zeroed() -> DEVMODEW {
    DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    }
}

fn mode_devmode(device: &str, mode: DisplayMode) -> Option<DEVMODEW> {
    let wide = wide(device);
    let mut index = 0u32;
    loop {
        let mut devmode = devmode_zeroed();
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(wide.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(index),
                &mut devmode,
                ENUM_DISPLAY_SETTINGS_FLAGS(0),
            )
        };
        if !ok.as_bool() {
            return None;
        }
        if devmode.dmPelsWidth == mode.width
            && devmode.dmPelsHeight == mode.height
            && devmode.dmDisplayFrequency == mode.refresh
        {
            return Some(devmode);
        }
        index += 1;
    }
}

pub fn pick_mode(modes: &[DisplayMode], wanted: DisplayMode) -> Option<DisplayMode> {
    if let Some(exact) = modes.iter().find(|m| **m == wanted) {
        return Some(*exact);
    }
    modes
        .iter()
        .filter(|m| m.width == wanted.width && m.height == wanted.height)
        .max_by_key(|m| m.refresh)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes() -> Vec<DisplayMode> {
        vec![
            DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 60,
            },
            DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 144,
            },
            DisplayMode {
                width: 2560,
                height: 1440,
                refresh: 144,
            },
        ]
    }

    #[test]
    fn picks_exact_mode() {
        let want = DisplayMode {
            width: 1920,
            height: 1080,
            refresh: 144,
        };
        assert_eq!(pick_mode(&modes(), want), Some(want));
    }

    #[test]
    fn falls_back_to_same_size_highest_refresh() {
        let want = DisplayMode {
            width: 1920,
            height: 1080,
            refresh: 240,
        };
        assert_eq!(pick_mode(&modes(), want).unwrap().refresh, 144);
    }

    #[test]
    fn returns_none_when_size_absent() {
        assert_eq!(
            pick_mode(
                &modes(),
                DisplayMode {
                    width: 1280,
                    height: 720,
                    refresh: 60
                }
            ),
            None
        );
    }
}
