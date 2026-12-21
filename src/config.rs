use crate::model::{ColorValues, DisplayMode, IconPosition};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GpuChoice {
    #[default]
    Auto,
    Amd,
    Nvidia,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "pt-BR")]
    PtBr,
    #[serde(rename = "en")]
    En,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NightMode {
    pub enabled: bool,
    /// Minutes after midnight.
    pub start: u16,
    pub end: u16,
    pub kelvin: u32,
    pub bedtime_enabled: bool,
    pub bedtime_start: u16,
    pub bedtime_kelvin: u32,
    pub fast_transition: bool,
    pub pause_in_games: bool,
}

impl Default for NightMode {
    fn default() -> Self {
        Self {
            enabled: false,
            start: 19 * 60,
            end: 7 * 60,
            kelvin: 3400,
            bedtime_enabled: false,
            bedtime_start: 23 * 60,
            bedtime_kelvin: 2700,
            fast_transition: false,
            pause_in_games: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopProfile {
    pub colors: BTreeMap<String, ColorValues>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub path: String,
    pub exe: String,
    pub colors: BTreeMap<String, ColorValues>,
    pub resolution: Option<DisplayMode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub gpu: GpuChoice,
    pub language: Language,
    pub hotkey: String,
    #[serde(default = "default_cycle_hotkey")]
    pub cycle_hotkey: String,
    #[serde(default = "default_compare_hotkey")]
    pub compare_hotkey: String,
    pub autostart: bool,
    pub affect_primary_only: bool,
    pub never_change_resolution: bool,
    pub icon_layouts_enabled: bool,
    pub focus_delay_ms: u32,
    pub notifications: bool,
    pub night: NightMode,
    pub desktop: DesktopProfile,
    pub profiles: Vec<Profile>,
    pub icon_layouts: BTreeMap<String, Vec<IconPosition>>,
    pub default_icon_resolution: Option<String>,
}

fn default_cycle_hotkey() -> String {
    "Ctrl+Alt+C".to_string()
}

fn default_compare_hotkey() -> String {
    "Ctrl+Alt+B".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            gpu: GpuChoice::Auto,
            language: Language::Auto,
            hotkey: "Ctrl+Alt+V".into(),
            cycle_hotkey: default_cycle_hotkey(),
            compare_hotkey: default_compare_hotkey(),
            autostart: false,
            affect_primary_only: false,
            never_change_resolution: false,
            icon_layouts_enabled: true,
            focus_delay_ms: 300,
            notifications: true,
            night: NightMode::default(),
            desktop: DesktopProfile::default(),
            profiles: Vec::new(),
            icon_layouts: BTreeMap::new(),
            default_icon_resolution: None,
        }
    }
}

pub struct LoadResult {
    pub config: Config,
    pub notices: Vec<String>,
}

pub fn load(path: &Path) -> LoadResult {
    let mut notices = Vec::new();
    if !path.exists() {
        let config = Config::default();
        if let Err(e) = save(&config, path) {
            notices.push(format!("Falha ao criar config: {e}"));
        }
        return LoadResult { config, notices };
    }

    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            notices.push(format!("Falha ao ler config: {e}"));
            return LoadResult {
                config: Config::default(),
                notices,
            };
        }
    };

    match serde_json::from_str::<Config>(text.strip_prefix('\u{feff}').unwrap_or(&text)) {
        Ok(config) if config.version <= CONFIG_VERSION => LoadResult { config, notices },
        Ok(config) => {
            backup(path);
            notices.push(format!(
                "Config de versão {} é mais nova que a suportada ({}); usando padrões.",
                config.version, CONFIG_VERSION
            ));
            let fresh = Config::default();
            let _ = save(&fresh, path);
            LoadResult {
                config: fresh,
                notices,
            }
        }
        Err(e) => {
            backup(path);
            notices.push(format!(
                "Config corrompida ({e}); backup criado e padrões restaurados."
            ));
            let fresh = Config::default();
            let _ = save(&fresh, path);
            LoadResult {
                config: fresh,
                notices,
            }
        }
    }
}

fn backup(path: &Path) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut target = path.to_path_buf();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    target.set_file_name(format!("{name}.bak-{stamp}"));
    let _ = fs::rename(path, target);
}

pub fn save(config: &Config, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut file, config)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    replace_file(&tmp, path)
}

fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use crate::win::wide;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let from_w = wide(from);
    let to_w = wide(to);
    let ok = unsafe {
        MoveFileExW(
            PCWSTR(from_w.as_ptr()),
            PCWSTR(to_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok.is_ok() {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn appdata() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn app_dir() -> PathBuf {
    appdata().join("SETTColor")
}

pub fn config_path() -> PathBuf {
    app_dir().join("config.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attr;

    fn sample() -> Config {
        let mut c = Config::default();
        c.desktop
            .colors
            .insert(r"\\.\DISPLAY1".into(), [(Attr::Saturation, 120)].into());
        c.icon_layouts.insert(
            "1920x1080".into(),
            vec![IconPosition {
                name: "This PC".into(),
                x: 12,
                y: 34,
            }],
        );
        c.profiles.push(Profile {
            name: "CS2".into(),
            path: r"C:\games\cs2.exe".into(),
            exe: "cs2".into(),
            colors: [(r"\\.\DISPLAY1".into(), [(Attr::Saturation, 180)].into())].into(),
            resolution: Some(DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 144,
            }),
        });
        c
    }

    #[test]
    fn roundtrip_preserves_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        save(&sample(), &path).unwrap();
        let loaded = load(&path);
        assert!(loaded.notices.is_empty());
        assert_eq!(loaded.config.profiles.len(), 1);
        assert_eq!(
            loaded.config.profiles[0].colors[&r"\\.\DISPLAY1".to_string()][&Attr::Saturation],
            180
        );
        assert_eq!(loaded.config.icon_layouts["1920x1080"][0].name, "This PC");
        assert_eq!(loaded.config.icon_layouts["1920x1080"][0].x, 12);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_returned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{not json").unwrap();
        let loaded = load(&path);
        assert!(loaded.notices.iter().any(|n| n.contains("corrompida")));
        assert!(path.exists(), "novo config default deve existir após load");
        assert_eq!(loaded.config.profiles.len(), 0);
        assert!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains(".bak-"))
        );
    }

    #[test]
    fn newer_version_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, r#"{"version":99,"profiles":[]}"#).unwrap();
        let loaded = load(&path);
        assert!(loaded.notices.iter().any(|n| n.contains("versão")));
        assert_eq!(loaded.config.version, CONFIG_VERSION);
    }

    #[test]
    fn bom_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(br#"{"version":1,"profiles":[],"language":"pt-BR"}"#);
        std::fs::write(&path, bytes).unwrap();
        let loaded = load(&path);
        assert!(loaded.notices.is_empty());
        assert_eq!(loaded.config.language, Language::PtBr);
    }
}
