use crate::config::{Config, Profile};
use crate::model::{Attr, ColorValues, Display, DisplayMode, Range};
use quick_xml::Reader;
use quick_xml::events::Event;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldScale {
    NVIDIA,
    AMD,
}

impl OldScale {
    fn neutral(self) -> i32 {
        match self {
            Self::NVIDIA => 0,
            Self::AMD => 100,
        }
    }

    fn min(self) -> i32 {
        0
    }

    fn max(self) -> i32 {
        match self {
            Self::NVIDIA => 63,
            Self::AMD => 300,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct OldIni {
    pub inactive_value: Option<i32>,
    pub affect_primary_only: bool,
    pub never_switch_resolution: bool,
}

#[derive(Debug, Default, Clone)]
pub struct OldApp {
    pub name: String,
    pub file_name: String,
    pub ingame_level: i32,
    pub resolution: Option<DisplayMode>,
}

pub struct ImportResult {
    pub config: Config,
    #[cfg_attr(not(test), allow(dead_code))]
    pub scale: OldScale,
    pub notice: String,
}

pub fn parse_ini(text: &str) -> Result<OldIni, String> {
    let mut out = OldIni::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim().to_lowercase().as_str() {
            "inactivevalue" => out.inactive_value = value.trim().parse().ok(),
            "affectprimarymonitoronly" => {
                out.affect_primary_only = value.trim().eq_ignore_ascii_case("true")
            }
            "neverswitchresolution" => {
                out.never_switch_resolution = value.trim().eq_ignore_ascii_case("true")
            }
            _ => {}
        }
    }
    Ok(out)
}

pub fn parse_application_xml(xml: &str) -> Result<Vec<OldApp>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut apps = Vec::new();
    let mut current: Option<OldApp> = None;
    let mut resolution: Option<DisplayMode> = None;
    let mut stack: Vec<String> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| e.to_string())?
        {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                match name.as_str() {
                    "ApplicationSetting" => current = Some(OldApp::default()),
                    "ResolutionSettings" => {
                        resolution = Some(DisplayMode {
                            width: 0,
                            height: 0,
                            refresh: 0,
                        })
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if name == "ResolutionSettings" {
                    resolution = None;
                }
            }
            Event::Text(e) => {
                let decoded = e.decode().map_err(|x| x.to_string())?;
                let text = quick_xml::escape::unescape(&decoded)
                    .map_err(|x| x.to_string())?
                    .to_string();
                let context = stack.last().map(String::as_str).unwrap_or("");
                if let Some(app) = current.as_mut() {
                    match context {
                        "Name" => app.name = text,
                        "FileName" => app.file_name = text,
                        "IngameLevel" => app.ingame_level = text.parse().unwrap_or(0),
                        "DmPelsWidth" | "DmPelsHeight" | "DmDisplayFrequency" => {
                            if let Some(res) = resolution.as_mut() {
                                match context {
                                    "DmPelsWidth" => res.width = text.parse().unwrap_or(0),
                                    "DmPelsHeight" => res.height = text.parse().unwrap_or(0),
                                    "DmDisplayFrequency" => res.refresh = text.parse().unwrap_or(0),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if name == "ResolutionSettings" {
                    if let (Some(app), Some(res)) = (current.as_mut(), resolution.take()) {
                        if res.width > 0 && res.height > 0 {
                            app.resolution = Some(res);
                        }
                    }
                }
                if name == "ApplicationSetting" {
                    if let Some(mut app) = current.take() {
                        app.resolution = app.resolution.or(resolution.take());
                        if !app.file_name.is_empty() {
                            apps.push(app);
                        }
                    }
                }
                if stack.last().map(String::as_str) == Some(name.as_str()) {
                    stack.pop();
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(apps)
}

pub fn convert_level(old: i32, scale: OldScale, target: &Range) -> i32 {
    let neutral = scale.neutral();
    let result = if old >= neutral {
        let span_old = (scale.max() - neutral).max(1);
        target.default
            + ((old - neutral) as f64 * (target.max - target.default) as f64 / span_old as f64)
                .round() as i32
    } else {
        let span_old = (neutral - scale.min()).max(1);
        target.default
            + ((old - neutral) as f64 * (target.default - target.min) as f64 / span_old as f64)
                .round() as i32
    };
    target.clamp(result)
}

pub fn build_import(
    ini: &OldIni,
    apps: &[OldApp],
    displays: &[Display],
) -> Result<ImportResult, String> {
    let saturation_range = displays
        .iter()
        .find_map(|d| d.caps.range(Attr::Saturation))
        .ok_or_else(|| "backend não reporta saturação".to_string())?;

    let max_level = apps
        .iter()
        .map(|a| a.ingame_level)
        .chain(ini.inactive_value)
        .max()
        .unwrap_or(0);
    let scale = if max_level <= 63 {
        OldScale::NVIDIA
    } else {
        OldScale::AMD
    };

    let mut config = Config::default();
    config.affect_primary_only = ini.affect_primary_only;
    config.never_change_resolution = ini.never_switch_resolution;

    let desktop_level = convert_level(
        ini.inactive_value.unwrap_or(scale.neutral()),
        scale,
        &saturation_range,
    );
    for display in displays {
        let mut values = ColorValues::new();
        values.insert(Attr::Saturation, desktop_level);
        config.desktop.colors.insert(display.device.clone(), values);
    }

    for app in apps {
        let level = convert_level(app.ingame_level, scale, &saturation_range);
        let mut colors = BTreeMap::new();
        for display in displays {
            let mut values = ColorValues::new();
            values.insert(Attr::Saturation, level);
            colors.insert(display.device.clone(), values);
        }
        let exe = std::path::Path::new(&app.file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        config.profiles.push(Profile {
            name: if app.name.is_empty() {
                exe.clone()
            } else {
                app.name.clone()
            },
            path: app.file_name.clone(),
            exe,
            colors,
            resolution: app.resolution,
        });
    }

    Ok(ImportResult {
        config,
        scale,
        notice: format!("{} perfis importados (escala {:?}).", apps.len(), scale),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Range;

    #[test]
    fn parses_ini() {
        let ini = std::fs::read_to_string("tests/fixtures/vibranceGUI.ini").unwrap();
        let parsed = parse_ini(&ini).unwrap();
        assert_eq!(parsed.inactive_value, Some(100));
        assert!(!parsed.affect_primary_only);
        assert!(!parsed.never_switch_resolution);
    }

    #[test]
    fn parses_xml_with_nil_resolution() {
        let xml = std::fs::read_to_string("tests/fixtures/applicationData.xml").unwrap();
        let apps = parse_application_xml(&xml).unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].ingame_level, 150);
        assert_eq!(apps[0].resolution.as_ref().unwrap().refresh, 144);
        assert!(apps[1].resolution.is_none());
    }

    #[test]
    fn converts_nvidia_and_amd_levels_preserving_neutral() {
        let nv = Range {
            min: 0,
            max: 63,
            default: 0,
            step: 1,
        };
        let amd = Range {
            min: 0,
            max: 200,
            default: 100,
            step: 1,
        };
        assert_eq!(convert_level(0, OldScale::NVIDIA, &nv), 0);
        assert_eq!(convert_level(63, OldScale::NVIDIA, &nv), 63);
        assert_eq!(convert_level(100, OldScale::AMD, &amd), 100);
        assert_eq!(convert_level(300, OldScale::AMD, &amd), 200);
        assert_eq!(convert_level(150, OldScale::AMD, &amd), 125);
    }

    #[test]
    fn builds_profiles_and_detects_scale() {
        let ini =
            parse_ini(&std::fs::read_to_string("tests/fixtures/vibranceGUI.ini").unwrap()).unwrap();
        let apps = parse_application_xml(
            &std::fs::read_to_string("tests/fixtures/applicationData.xml").unwrap(),
        )
        .unwrap();
        let displays = vec![crate::model::Display {
            device: r"\\.\DISPLAY1".into(),
            name: "SPRO24".into(),
            primary: true,
            caps: crate::model::Caps {
                saturation: Some(Range {
                    min: 0,
                    max: 200,
                    default: 100,
                    step: 1,
                }),
                ..Default::default()
            },
        }];
        let result = build_import(&ini, &apps, &displays).unwrap();
        assert_eq!(result.config.profiles.len(), 2);
        assert_eq!(result.scale, OldScale::AMD);
        assert_eq!(
            result.config.desktop.colors[&r"\\.\DISPLAY1".to_string()][&Attr::Saturation],
            100
        );
        assert_eq!(
            result.config.profiles[0].colors[&r"\\.\DISPLAY1".to_string()][&Attr::Saturation],
            125
        );
        assert_eq!(result.config.profiles[0].resolution.unwrap().refresh, 144);
    }
}
