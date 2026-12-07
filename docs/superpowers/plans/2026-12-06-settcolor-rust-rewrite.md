# SETTColor Rust Rewrite — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace vibranceGUI with a 64-bit Rust Windows app that drives NVIDIA Digital Vibrance via NVAPI and AMD saturation via ADL, with per-app, per-monitor profiles, tray, hotkey and config import.

**Architecture:** Two-crate workspace. `settcolor-core` holds models, config, profile matching, import, Win32 resolution, GPU backends, event watcher and the worker state machine (all testable without UI). `settcolor-app` is an eframe/egui binary with tray icon, single-instance guard and i18n.

**Tech Stack:** Rust 2024, `eframe`/`egui`, `windows`, `libloading`, `serde`/`serde_json`, `quick-xml`, `tray-icon`, `rfd`, `winreg`.

**Spec:** `docs/superpowers/specs/2026-12-06-settcolor-design.md`

**Conventions:** snake_case JSON keys, `Attr` serialized lowercase, all driver values native `i32`. Windows-only code compiled unconditionally (project targets Windows).

---

### Task 0: Workspace bootstrap

**Files:**
- Create: `Cargo.toml`
- Create: `crates/settcolor-core/Cargo.toml`
- Create: `crates/settcolor-core/src/lib.rs`
- Create: `crates/settcolor-app/Cargo.toml`
- Create: `crates/settcolor-app/src/main.rs`
- Modify: `.gitignore`

- [ ] **Step 1: Create workspace manifest**

```toml
[workspace]
members = ["crates/settcolor-core", "crates/settcolor-app"]
resolver = "2"

[workspace.package]
version = "0.1.0"
edition = "2024"
```

- [ ] **Step 2: Create core manifest**

```toml
[package]
name = "settcolor-core"
version.workspace = true
edition.workspace = true

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
quick-xml = "0.38"
windows = { version = "0.62", features = [
  "Win32_Foundation",
  "Win32_Graphics_Gdi",
  "Win32_System_LibraryLoader",
  "Win32_System_Threading",
  "Win32_Storage_FileSystem",
  "Win32_UI_Accessibility",
  "Win32_UI_Input_KeyboardAndMouse",
  "Win32_UI_Shell",
  "Win32_UI_WindowsAndMessaging",
] }
libloading = "0.9"

[dev-dependencies]
tempfile = "3"
```

- [ ] **Step 3: Create app manifest**

```toml
[package]
name = "settcolor-app"
version.workspace = true
edition.workspace = true

[[bin]]
name = "settcolor"
path = "src/main.rs"

[dependencies]
settcolor-core = { path = "../settcolor-core" }
eframe = { version = "0.33", default-features = false, features = ["glow", "default_fonts", "accesskit"] }
egui = "0.33"
tray-icon = "0.21"
rfd = "0.15"
winreg = "0.55"
windows = { version = "0.62", features = [
  "Win32_Foundation",
  "Win32_Globalization",
  "Win32_System_Registry",
  "Win32_System_Threading",
  "Win32_UI_Shell",
  "Win32_UI_WindowsAndMessaging",
  "Win32_Graphics_Gdi",
] }

[dev-dependencies]
tempfile = "3"
```

- [ ] **Step 4: Stub lib and main**

`crates/settcolor-core/src/lib.rs`:

```rust
pub mod model;
```

`crates/settcolor-core/src/model.rs`:

```rust
pub const CRATE_READY: bool = true;
```

`crates/settcolor-app/src/main.rs`:

```rust
fn main() {
    println!("SETTColor boot");
}
```

- [ ] **Step 5: Build**

Run: `cargo build`
Expected: both crates compile, `target/debug/settcolor.exe` exists.

- [ ] **Step 6: Add build artifacts to gitignore**

Append to `.gitignore`:

```
/target
Cargo.lock.bak
```

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml crates .gitignore
git commit -m "chore: bootstrap Rust workspace"
```

---

### Task 1: Core model and slider math

**Files:**
- Modify: `crates/settcolor-core/src/model.rs`
- Test: inline `#[cfg(test)]` in `model.rs`

- [ ] **Step 1: Write failing tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn range() -> Range { Range { min: 0, max: 200, default: 100, step: 1 } }

    #[test]
    fn fraction_maps_endpoints() {
        assert_eq!(to_fraction(0, &range()), 0.0);
        assert_eq!(to_fraction(200, &range()), 1.0);
        assert_eq!(to_fraction(100, &range()), 0.5);
    }

    #[test]
    fn from_fraction_snaps_and_clamps() {
        let r = Range { min: 0, max: 63, default: 0, step: 3 };
        assert_eq!(from_fraction(2.0, &r), 63);
        assert_eq!(from_fraction(-1.0, &r), 0);
        assert_eq!(from_fraction(0.5, &r), 33); // 31.5 snapped to step 3
    }

    #[test]
    fn percent_is_relative_to_range() {
        assert_eq!(percent(100, &range()), 50);
        assert_eq!(percent(0, &range()), 0);
    }
}
```

- [ ] **Step 2: Run tests, expect compile failure**

Run: `cargo test -p settcolor-core model`
Expected: FAIL — types/functions missing.

- [ ] **Step 3: Implement model**

```rust
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor { Amd, Nvidia }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attr { Brightness, Contrast, Saturation, Hue }

pub const ALL_ATTRS: [Attr; 4] = [Attr::Saturation, Attr::Brightness, Attr::Contrast, Attr::Hue];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range { pub min: i32, pub max: i32, pub default: i32, pub step: i32 }

impl Range {
    pub fn clamp(&self, value: i32) -> i32 { value.clamp(self.min, self.max) }
    pub fn is_valid(&self) -> bool { self.min < self.max && self.step > 0 }
    pub fn span(&self) -> i32 { (self.max - self.min).max(1) }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Caps {
    pub brightness: Option<Range>,
    pub contrast: Option<Range>,
    pub saturation: Option<Range>,
    pub hue: Option<Range>,
}

impl Caps {
    pub fn range(&self, attr: Attr) -> Option<Range> {
        match attr {
            Attr::Brightness => self.brightness,
            Attr::Contrast => self.contrast,
            Attr::Saturation => self.saturation,
            Attr::Hue => self.hue,
        }
    }
    pub fn supports(&self, attr: Attr) -> bool { self.range(attr).is_some() }
    pub fn set_range(&mut self, attr: Attr, range: Range) {
        match attr {
            Attr::Brightness => self.brightness = Some(range),
            Attr::Contrast => self.contrast = Some(range),
            Attr::Saturation => self.saturation = Some(range),
            Attr::Hue => self.hue = Some(range),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Display {
    pub device: String,
    pub name: String,
    pub primary: bool,
    #[serde(default)]
    pub caps: Caps,
}

pub type ColorValues = BTreeMap<Attr, i32>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode { pub width: u32, pub height: u32, pub refresh: u32 }

pub fn to_fraction(value: i32, range: &Range) -> f32 {
    (range.clamp(value) - range.min) as f32 / range.span() as f32
}

pub fn from_fraction(fraction: f32, range: &Range) -> i32 {
    let raw = range.min as f32 + fraction.clamp(0.0, 1.0) * range.span() as f32;
    let snapped = (raw / range.step as f32).round() as i32 * range.step;
    range.clamp(snapped)
}

pub fn percent(value: i32, range: &Range) -> i32 {
    (to_fraction(value, range) * 100.0).round() as i32
}
```

`Caps` needs `PartialEq, Eq` because `Display` derives them. Add those derives.

- [ ] **Step 4: Run tests**

Run: `cargo test -p settcolor-core model`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core/src/model.rs
git commit -m "feat(core): add gpu model and slider math"
```

---

### Task 2: Config load/save

**Files:**
- Create: `crates/settcolor-core/src/config.rs`
- Modify: `crates/settcolor-core/src/lib.rs`
- Test: inline tests + `tempfile`

- [ ] **Step 1: Write failing tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attr;

    fn sample() -> Config {
        let mut c = Config::default();
        c.desktop.colors.insert(r"\\.\DISPLAY1".into(), [(Attr::Saturation, 120)].into());
        c.profiles.push(Profile {
            name: "CS2".into(),
            path: r"C:\games\cs2.exe".into(),
            exe: "cs2".into(),
            colors: [(r"\\.\DISPLAY1".into(), [(Attr::Saturation, 180)].into())].into(),
            resolution: Some(DisplayMode { width: 1920, height: 1080, refresh: 144 }),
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
        assert_eq!(loaded.config.profiles[0].colors[&r"\\.\DISPLAY1".to_string()][&Attr::Saturation], 180);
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
        assert!(std::fs::read_dir(dir.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".bak-")));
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
}
```

- [ ] **Step 2: Run tests, expect failure**

Run: `cargo test -p settcolor-core config`
Expected: FAIL — module missing.

- [ ] **Step 3: Implement config**

```rust
use crate::model::{ColorValues, DisplayMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GpuChoice { #[default] Auto, Amd, Nvidia }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language { #[default] Auto, #[serde(rename = "pt-BR")] PtBr, #[serde(rename = "en")] En }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopProfile { pub colors: BTreeMap<String, ColorValues> }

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
    pub autostart: bool,
    pub affect_primary_only: bool,
    pub never_change_resolution: bool,
    pub desktop: DesktopProfile,
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            gpu: GpuChoice::Auto,
            language: Language::Auto,
            hotkey: "Ctrl+Alt+V".into(),
            autostart: false,
            affect_primary_only: false,
            never_change_resolution: false,
            desktop: DesktopProfile::default(),
            profiles: Vec::new(),
        }
    }
}

pub struct LoadResult { pub config: Config, pub notices: Vec<String> }

pub fn load(path: &Path) -> LoadResult {
    let mut notices = Vec::new();
    if !path.exists() {
        let config = Config::default();
        if let Err(e) = save(&config, path) { notices.push(format!("Falha ao criar config: {e}")); }
        return LoadResult { config, notices };
    }
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            notices.push(format!("Falha ao ler config: {e}"));
            return LoadResult { config: Config::default(), notices };
        }
    };
    match serde_json::from_str::<Config>(&text) {
        Ok(config) if config.version <= CONFIG_VERSION => LoadResult { config, notices },
        Ok(config) => {
            backup(path);
            notices.push(format!("Config de versão {} é mais nova que a suportada ({}); usando padrões.", config.version, CONFIG_VERSION));
            let fresh = Config::default();
            let _ = save(&fresh, path);
            LoadResult { config: fresh, notices }
        }
        Err(e) => {
            backup(path);
            notices.push(format!("Config corrompida ({e}); backup criado e padrões restaurados."));
            let fresh = Config::default();
            let _ = save(&fresh, path);
            LoadResult { config: fresh, notices }
        }
    }
}

fn backup(path: &Path) {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut target = path.to_path_buf();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    target.set_file_name(format!("{name}.bak-{stamp}"));
    let _ = fs::rename(path, target);
}

pub fn save(config: &Config, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let tmp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        serde_json::to_writer_pretty(&mut file, config)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    replace_file(&tmp, path)
}

#[cfg(windows)]
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (from_w, to_w) = (wide(from), wide(to));
    let ok = unsafe { MoveFileExW(PCWSTR(from_w.as_ptr()), PCWSTR(to_w.as_ptr()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) };
    if ok.as_bool() { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("SETTColor").join("config.json")
}

pub fn old_config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("vibranceGUI")
}

#[cfg(test)]
mod tests { /* the tests from Step 1 */ }
```

Add `"Win32_Storage_FileSystem"` to the `windows` features in `settcolor-core`.

- [ ] **Step 4: Run tests**

Run: `cargo test -p settcolor-core config`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): versioned config with atomic save and corruption recovery"
```

---

### Task 3: Profile matching

**Files:**
- Create: `crates/settcolor-core/src/profile.rs`
- Modify: `crates/settcolor-core/src/lib.rs`

- [ ] **Step 1: Tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile;

    fn profile(name: &str, path: &str, exe: &str) -> Profile {
        Profile { name: name.into(), path: path.into(), exe: exe.into(), ..Default::default() }
    }

    #[test]
    fn exact_path_wins_over_name() {
        let profiles = vec![
            profile("Wrong", r"C:\other\cs2.exe", "cs2"),
            profile("Right", r"C:\games\cs2.exe", "cs2"),
        ];
        let fg = Foreground { pid: 1, path: Some(r"C:\Games\CS2.EXE".into()), exe: Some("CS2".into()), device: None };
        assert_eq!(match_profile(&profiles, &fg).unwrap().name, "Right");
    }

    #[test]
    fn falls_back_to_exe_name() {
        let profiles = vec![profile("CS2", r"C:\games\cs2.exe", "cs2")];
        let fg = Foreground { pid: 1, path: Some(r"D:\steam\cs2.exe".into()), exe: Some("cs2".into()), device: None };
        assert_eq!(match_profile(&profiles, &fg).unwrap().name, "CS2");
    }

    #[test]
    fn ignores_self_and_non_matches() {
        let profiles = vec![profile("Self", r"C:\apps\settcolor.exe", "settcolor")];
        let fg = Foreground { pid: 1, path: Some(r"C:\apps\settcolor.exe".into()), exe: Some("settcolor".into()), device: None };
        assert!(match_profile(&profiles, &fg).is_none());
    }

    #[test]
    fn first_match_wins() {
        let profiles = vec![profile("First", r"C:\a\game.exe", "game"), profile("Second", r"C:\b\game.exe", "game")];
        let fg = Foreground { pid: 1, path: Some(r"C:\x\game.exe".into()), exe: Some("game".into()), device: None };
        assert_eq!(match_profile(&profiles, &fg).unwrap().name, "First");
    }
}
```

- [ ] **Step 2: Run, expect failure**

Run: `cargo test -p settcolor-core profile`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
use crate::config::Profile;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct Foreground {
    pub pid: u32,
    pub path: Option<String>,
    pub exe: Option<String>,
    pub device: Option<String>, // "\\.\DISPLAY1" do monitor da janela
}

fn normalized(path: &str) -> String { path.replace('/', "\\").to_lowercase() }

pub fn match_profile<'a>(profiles: &'a [Profile], fg: &Foreground) -> Option<&'a Profile> {
    let fg_path = fg.path.as_deref().map(normalized);
    let fg_exe = fg.exe.as_deref().map(|e| e.trim_end_matches(".exe").to_lowercase())
        .or_else(|| fg_path.as_deref().and_then(exe_stem));

    if fg_path.as_deref().and_then(|p| Path::new(p).file_name()).map(|f| f.to_string_lossy().to_lowercase())
        == Some("settcolor.exe".into())
    {
        return None;
    }

    profiles.iter().find(|p| {
        fg_path.as_deref().is_some_and(|f| normalized(&p.path) == f)
    }).or_else(|| profiles.iter().find(|p| {
        let expected = if p.exe.is_empty() {
            Path::new(&p.path).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
        } else {
            p.exe.trim_end_matches(".exe").to_lowercase()
        };
        fg_exe.as_deref() == Some(expected.as_str())
    }))
}

fn exe_stem(path: &str) -> Option<String> {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().to_lowercase())
}
```

- [ ] **Step 4: Run**

Run: `cargo test -p settcolor-core profile`
Expected: 4 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): match foreground app to profile by path then exe name"
```

---

### Task 4: Import old vibranceGUI config

**Files:**
- Create: `crates/settcolor-core/src/import.rs`
- Create: `crates/settcolor-core/tests/fixtures/vibranceGUI.ini`
- Create: `crates/settcolor-core/tests/fixtures/applicationData.xml`
- Modify: `crates/settcolor-core/src/lib.rs`

Fixtures:

`vibranceGUI.ini`:

```ini
[Settings]
inactiveValue=100
refreshRate=
affectPrimaryMonitorOnly=false
neverSwitchResolution=false
```

`applicationData.xml`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<ArrayOfApplicationSetting xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <ApplicationSetting>
    <Name>cs2</Name>
    <FileName>C:\Games\cs2.exe</FileName>
    <IngameLevel>150</IngameLevel>
    <IsResolutionChangeNeeded>true</IsResolutionChangeNeeded>
    <ResolutionSettings>
      <DmPelsWidth>1920</DmPelsWidth>
      <DmPelsHeight>1080</DmPelsHeight>
      <DmBitsPerPel>32</DmBitsPerPel>
      <DmDisplayFrequency>144</DmDisplayFrequency>
      <DmDisplayFixedOutput>0</DmDisplayFixedOutput>
    </ResolutionSettings>
  </ApplicationSetting>
  <ApplicationSetting>
    <Name>Elden Ring</Name>
    <FileName>C:\Games\eldenring.exe</FileName>
    <IngameLevel>120</IngameLevel>
    <IsResolutionChangeNeeded>false</IsResolutionChangeNeeded>
    <ResolutionSettings xsi:nil="true" />
  </ApplicationSetting>
</ArrayOfApplicationSetting>
```

- [ ] **Step 1: Tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attr, Range};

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
        let nv = Range { min: 0, max: 63, default: 0, step: 1 };
        let amd = Range { min: 0, max: 200, default: 100, step: 1 };
        assert_eq!(convert_level(0, OldScale::NVIDIA, &nv), 0);
        assert_eq!(convert_level(63, OldScale::NVIDIA, &nv), 63);
        assert_eq!(convert_level(100, OldScale::AMD, &amd), 100);
        assert_eq!(convert_level(300, OldScale::AMD, &amd), 200);
        assert_eq!(convert_level(150, OldScale::AMD, &amd), 125);
    }

    #[test]
    fn builds_profiles_and_detects_scale() {
        let ini = parse_ini(&std::fs::read_to_string("tests/fixtures/vibranceGUI.ini").unwrap()).unwrap();
        let apps = parse_application_xml(&std::fs::read_to_string("tests/fixtures/applicationData.xml").unwrap()).unwrap();
        let displays = vec![crate::model::Display {
            device: r"\\.\DISPLAY1".into(), name: "SPRO24".into(), primary: true,
            caps: crate::model::Caps { saturation: Some(Range { min: 0, max: 200, default: 100, step: 1 }), ..Default::default() },
        }];
        let result = build_import(&ini, &apps, &displays).unwrap();
        assert_eq!(result.config.profiles.len(), 2);
        assert_eq!(result.scale, OldScale::AMD);
        assert_eq!(result.config.desktop.colors[&r"\\.\DISPLAY1".to_string()][&Attr::Saturation], 100);
        assert_eq!(result.config.profiles[0].colors[&r"\\.\DISPLAY1".to_string()][&Attr::Saturation], 150);
        assert_eq!(result.config.profiles[0].resolution.unwrap().refresh, 144);
    }
}
```

- [ ] **Step 2: Run, expect failure**

Run: `cargo test -p settcolor-core import`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
use crate::config::{Config, Profile};
use crate::model::{Attr, ColorValues, Display, DisplayMode, Range};
use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldScale { NVIDIA, AMD }

impl OldScale {
    fn neutral(self) -> i32 { match self { Self::NVIDIA => 0, Self::AMD => 100 } }
    fn min(self) -> i32 { 0 }
    fn max(self) -> i32 { match self { Self::NVIDIA => 63, Self::AMD => 300 } }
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
    pub scale: OldScale,
    pub notice: String,
}

pub fn parse_ini(text: &str) -> Result<OldIni, String> {
    let mut out = OldIni::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        match key.trim().to_lowercase().as_str() {
            "inactivevalue" => out.inactive_value = value.trim().parse().ok(),
            "affectprimarymonitoronly" => out.affect_primary_only = value.trim().eq_ignore_ascii_case("true"),
            "neverswitchresolution" => out.never_switch_resolution = value.trim().eq_ignore_ascii_case("true"),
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
        match reader.read_event_into(&mut buf).map_err(|e| e.to_string())? {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                match name.as_str() {
                    "ApplicationSetting" => current = Some(OldApp::default()),
                    "ResolutionSettings" => resolution = Some(DisplayMode { width: 0, height: 0, refresh: 0 }),
                    _ => {}
                }
                stack.push(name);
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                if name == "ResolutionSettings" { resolution = None; }
            }
            Event::Text(e) => {
                let text = e.unescape().map_err(|x| x.to_string())?.to_string();
                let context = stack.last().map(String::as_str).unwrap_or("");
                if let Some(app) = current.as_mut() {
                    match context {
                        "Name" => app.name = text,
                        "FileName" => app.file_name = text,
                        "IngameLevel" => app.ingame_level = text.parse().unwrap_or(0),
                        "ResolutionSettings" | "DmPelsWidth" | "DmPelsHeight" | "DmDisplayFrequency" => {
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
                        if res.width > 0 && res.height > 0 { app.resolution = Some(res); }
                    }
                }
                if name == "ApplicationSetting" {
                    if let Some(mut app) = current.take() {
                        app.resolution = app.resolution.or(resolution.take());
                        if !app.file_name.is_empty() { apps.push(app); }
                    }
                }
                if stack.last().map(String::as_str) == Some(name.as_str()) { stack.pop(); }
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
        target.default + ((old - neutral) as f64 * (target.max - target.default) as f64 / span_old as f64).round() as i32
    } else {
        let span_old = (neutral - scale.min()).max(1);
        target.default + ((old - neutral) as f64 * (target.default - target.min) as f64 / span_old as f64).round() as i32
    };
    target.clamp(result)
}

pub fn build_import(ini: &OldIni, apps: &[OldApp], displays: &[Display]) -> Result<ImportResult, String> {
    let saturation_range = displays.iter()
        .find_map(|d| d.caps.range(Attr::Saturation))
        .ok_or_else(|| "backend não reporta saturação".to_string())?;

    let max_level = apps.iter().map(|a| a.ingame_level).chain(ini.inactive_value).max().unwrap_or(0);
    let scale = if max_level <= 63 { OldScale::NVIDIA } else { OldScale::AMD };

    let mut config = Config::default();
    config.affect_primary_only = ini.affect_primary_only;
    config.never_change_resolution = ini.never_switch_resolution;
    config.version = crate::config::CONFIG_VERSION;

    let desktop_level = convert_level(ini.inactive_value.unwrap_or(scale.neutral()), scale, &saturation_range);
    for display in displays {
        let mut values = ColorValues::new();
        values.insert(Attr::Saturation, desktop_level);
        config.desktop.colors.insert(display.device.clone(), values);
    }

    for app in apps {
        let level = convert_level(app.ingame_level, scale, &saturation_range);
        let mut colors = std::collections::BTreeMap::new();
        for display in displays {
            let mut values = ColorValues::new();
            values.insert(Attr::Saturation, level);
            colors.insert(display.device.clone(), values);
        }
        let exe = std::path::Path::new(&app.file_name)
            .file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        config.profiles.push(Profile {
            name: if app.name.is_empty() { exe.clone() } else { app.name.clone() },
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
```

- [ ] **Step 4: Run**

Run: `cargo test -p settcolor-core import`
Expected: 4 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): import legacy vibranceGUI ini and xml"
```

---

### Task 5: Resolution module

**Files:**
- Create: `crates/settcolor-core/src/resolution.rs`
- Modify: `crates/settcolor-core/src/lib.rs`

- [ ] **Step 1: Pure selection test**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn modes() -> Vec<DisplayMode> {
        vec![
            DisplayMode { width: 1920, height: 1080, refresh: 60 },
            DisplayMode { width: 1920, height: 1080, refresh: 144 },
            DisplayMode { width: 2560, height: 1440, refresh: 144 },
        ]
    }

    #[test]
    fn picks_exact_mode() {
        let want = DisplayMode { width: 1920, height: 1080, refresh: 144 };
        assert_eq!(pick_mode(&modes(), want), Some(want));
    }

    #[test]
    fn falls_back_to_same_size_highest_refresh() {
        let want = DisplayMode { width: 1920, height: 1080, refresh: 240 };
        assert_eq!(pick_mode(&modes(), want).unwrap().refresh, 144);
    }

    #[test]
    fn returns_none_when_size_absent() {
        assert_eq!(pick_mode(&modes(), DisplayMode { width: 1280, height: 720, refresh: 60 }), None);
    }
}
```

- [ ] **Step 2: Run, expect failure**

Run: `cargo test -p settcolor-core resolution`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
use crate::model::DisplayMode;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsExW, CDS_TYPE, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    ENUM_DISPLAY_SETTINGS_FLAGS, ENUM_CURRENT_SETTINGS, CDS_UPDATEREGISTRY, CDS_NORESET, ENUM_DISPLAY_SETTINGS_MODE,
};

pub struct Win32Resolution;

impl Win32Resolution {
    pub fn list_modes(device: &str) -> Result<Vec<DisplayMode>, String> {
        let wide: Vec<u16> = OsStr::new(device).encode_wide().chain(std::iter::once(0)).collect();
        let mut modes = Vec::new();
        let mut index = 0u32;
        loop {
            let mut devmode = devmode_zeroed();
            if unsafe { EnumDisplaySettingsExW(PCWSTR(wide.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(index), &mut devmode, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool() {
                let mode = DisplayMode {
                    width: devmode.dmPelsWidth,
                    height: devmode.dmPelsHeight,
                    refresh: devmode.dmDisplayFrequency,
                };
                if mode.width > 0 && mode.height > 0 && !modes.contains(&mode) { modes.push(mode); }
                index += 1;
            } else {
                break;
            }
        }
        Ok(modes)
    }

    pub fn current_mode(device: &str) -> Result<DisplayMode, String> {
        let wide: Vec<u16> = OsStr::new(device).encode_wide().chain(std::iter::once(0)).collect();
        let mut devmode = devmode_zeroed();
        if unsafe { EnumDisplaySettingsExW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut devmode, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool() {
            Ok(DisplayMode { width: devmode.dmPelsWidth, height: devmode.dmPelsHeight, refresh: devmode.dmDisplayFrequency })
        } else {
            Err(format!("não foi possível ler o modo atual de {device}"))
        }
    }

    pub fn apply_mode(device: &str, mode: &DisplayMode) -> Result<(), String> {
        let modes = Self::list_modes(device)?;
        let chosen = pick_mode(&modes, *mode).ok_or_else(|| format!("modo {}x{}@{} indisponível em {device}", mode.width, mode.height, mode.refresh))?;
        let wide: Vec<u16> = OsStr::new(device).encode_wide().chain(std::iter::once(0)).collect();
        let mut devmode = devmode_zeroed();
        if !unsafe { EnumDisplaySettingsExW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut devmode, ENUM_DISPLAY_SETTINGS_FLAGS(0)) }.as_bool() {
            return Err("modo atual desconhecido".into());
        }
        devmode.dmPelsWidth = chosen.width;
        devmode.dmPelsHeight = chosen.height;
        devmode.dmDisplayFrequency = chosen.refresh;
        let result = unsafe { ChangeDisplaySettingsExW(PCWSTR(wide.as_ptr()), Some(&devmode), None, CDS_UPDATEREGISTRY | CDS_NORESET, None) };
        if result != DISP_CHANGE_SUCCESSFUL { return Err(format!("ChangeDisplaySettingsExW falhou: {result:?}")); }
        let apply = unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
        if apply != DISP_CHANGE_SUCCESSFUL { return Err(format!("aplicar modo falhou: {apply:?}")); }
        Ok(())
    }
}

fn devmode_zeroed() -> DEVMODEW {
    let mut mode = DEVMODEW::default();
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    mode
}

pub fn pick_mode(modes: &[DisplayMode], wanted: DisplayMode) -> Option<DisplayMode> {
    if let Some(exact) = modes.iter().find(|m| **m == wanted) { return Some(*exact); }
    modes.iter().filter(|m| m.width == wanted.width && m.height == wanted.height).max_by_key(|m| m.refresh).copied()
}
```

Verify exact constant names against the installed `windows` crate at implementation time; adjust imports (e.g. `ENUM_DISPLAY_SETTINGS_MODE`), keeping behavior identical.

- [ ] **Step 4: Run**

Run: `cargo test -p settcolor-core resolution`
Expected: 3 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): win32 resolution list/apply with mode fallback"
```

---

### Task 6: AMD/ADL backend

**Files:**
- Create: `crates/settcolor-core/src/backend/mod.rs`
- Create: `crates/settcolor-core/src/backend/amd.rs`
- Modify: `crates/settcolor-core/src/lib.rs`

- [ ] **Step 1: Define backend trait and error**

```rust
pub mod amd;
pub mod nvidia;

use crate::model::{ColorValues, Display, Vendor};

#[derive(Debug)]
pub enum BackendError {
    NotAvailable(String),
    Call(String, i32),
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
```

- [ ] **Step 2: Implement ADL bindings and backend**

Key structure (full code in implementation; behavior must match this exactly):

```rust
const ADL_OK: i32 = 0;
const ADL_DISPLAY_COLOR_BRIGHTNESS: i32 = 1 << 0;
const ADL_DISPLAY_COLOR_CONTRAST: i32 = 1 << 1;
const ADL_DISPLAY_COLOR_SATURATION: i32 = 1 << 2;
const ADL_DISPLAY_COLOR_HUE: i32 = 1 << 3;

#[repr(C)]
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

#[repr(C)]
struct AdlDisplayId { logical_index: i32, physical_index: i32, logical_adapter: i32, physical_adapter: i32 }

#[repr(C)]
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

fn cstr(buf: &[u8]) -> String {
    let len = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..len]).to_string()
}

type MainControlCreate = unsafe extern "C" fn(Option<unsafe extern "C" fn(i32) -> *mut c_void>, i32) -> i32;
type ColorSet = unsafe extern "C" fn(i32, i32, i32, i32) -> i32;
type ColorGet = unsafe extern "C" fn(i32, i32, i32, *mut i32, *mut i32, *mut i32, *mut i32, *mut i32) -> i32;
```

Rules:
- Load `atiadlxx.dll` with `libloading::Library::new("atiadlxx.dll")`.
- `MainControlCreate` with allocator using `LocalAlloc(LMEM_FIXED, size)`; free buffers with `LocalFree`.
- Enumerate adapters, filter `iVendorID == 0x1002` and active.
- For each active adapter, `ADL_Display_DisplayInfo_Get(adapter, &mut count, &mut ptr, 1)`, iterate, keep displays where `display_id.logical_adapter == adapter_index`.
- `Display.name` = `ADLAdapterInfo.strDisplayName` (`\\.\DISPLAY1`); friendly name = `ADLDisplayInfo.strDisplayName`.
- `Display.primary` = name ends with `DISPLAY1` (best available signal; Windows primary check is applied by the app via `EnumDisplayMonitors` later if needed).
- Caps: call `ADL_Display_ColorCaps_Get`; for each bit present in `caps & valid`, call `ADL_Display_Color_Get` and store `Range { min, max, default, step }`. Skip ranges where `step <= 0` (driver reports step 0 for some attrs; normalize to 1).
- `get` reads current values for every supported attr.
- `set` clamps each value to its `Range` and calls `ADL_Display_Color_Set(adapter, display_index, attr_bit, value)`.
- Map `AdapterInfo.AdapterIndex` into each stored display; keep an internal `Vec<AdlDisplay>`.

- [ ] **Step 3: Live self-check (ignored by default)**

```rust
#[test]
#[ignore = "requires AMD GPU"]
fn amd_live_read_write_restore() {
    let mut backend = amd::AmdBackend::new().expect("ADL");
    let displays = backend.displays().expect("displays");
    for display in &displays {
        if !display.caps.supports(crate::model::Attr::Saturation) { continue; }
        let before = backend.get(&display.device).unwrap();
        let original = before[&crate::model::Attr::Saturation];
        let mut probe = before.clone();
        probe.insert(crate::model::Attr::Saturation, original);
        backend.set(&display.device, &probe).unwrap();
        let after = backend.get(&display.device).unwrap();
        assert_eq!(after[&crate::model::Attr::Saturation], original);
    }
}
```

- [ ] **Step 4: Run unit tests + live check**

Run: `cargo test -p settcolor-core`
Expected: PASS.
Run: `cargo test -p settcolor-core amd_live_read_write_restore -- --ignored --nocapture`
Expected on the RX 5700 XT: both displays found, test passes.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): AMD ADL color backend"
```

---

### Task 7: NVIDIA/NVAPI backend

**Files:**
- Create: `crates/settcolor-core/src/backend/nvidia.rs`

- [ ] **Step 1: Struct and status tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dvc_struct_layout_matches_driver() {
        assert_eq!(std::mem::size_of::<DvcInfo>(), 20);
        let info = DvcInfo::new();
        assert_eq!(info.version, 20 | 0x10000);
    }

    #[test]
    fn hue_struct_layout_matches_driver() {
        assert_eq!(std::mem::size_of::<HueInfo>(), 12);
        let info = HueInfo::new();
        assert_eq!(info.version, 12 | 0x10000);
    }

    #[test]
    fn status_ok_and_failure_map() {
        assert!(NvStatus::from_code(0).is_ok());
        assert_eq!(NvStatus::from_code(-6), NvStatus::DeviceNotFound);
        assert_eq!(NvStatus::from_code(-8), NvStatus::InvalidHandle);
    }
}
```

- [ ] **Step 2: Implement bindings**

```rust
use super::{BackendError, ColorBackend, Result};
use crate::model::{Attr, Caps, ColorValues, Display, Range, Vendor};
use libloading::Library;
use std::ffi::{c_char, c_void, CString};

const NVAPI_OK: i32 = 0;
const NVAPI_END_ENUMERATION: i32 = -7;
const NVAPI_DEVICE_NOT_FOUND: i32 = -6;

const F_INITIALIZE: u32 = 0x0150E828;
const F_ENUM_DISPLAY: u32 = 0x9ABDD40D;
const F_ASSOCIATED_DISPLAY: u32 = 0x35C29134;
const F_ASSOCIATED_OUTPUT: u32 = 0xD995937E;
const F_GET_DVC_EX: u32 = 0x0E45002D;
const F_SET_DVC_EX: u32 = 0x4A82C2B1;
const F_GET_HUE: u32 = 0x95B64341;
const F_SET_HUE: u32 = 0xF5A0F22C;

#[repr(C)] #[derive(Debug, Default, Clone, Copy)]
pub struct DvcInfo { pub version: u32, pub current: i32, pub min: i32, pub max: i32, pub default: i32 }
impl DvcInfo { pub fn new() -> Self { Self { version: std::mem::size_of::<Self>() as u32 | 0x10000, ..Default::default() } } }

#[repr(C)] #[derive(Debug, Default, Clone, Copy)]
pub struct HueInfo { pub version: u32, pub current: i32, pub default: i32 }
impl HueInfo { pub fn new() -> Self { Self { version: std::mem::size_of::<Self>() as u32 | 0x10000, ..Default::default() } } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvStatus { Ok, EndEnumeration, DeviceNotFound, InvalidHandle, Other(i32) }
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
    pub fn is_ok(self) -> bool { self == Self::Ok }
}

type QueryInterface = unsafe extern "C" fn(u32) -> *mut c_void;
type Initialize = unsafe extern "C" fn() -> i32;
type EnumDisplay = unsafe extern "C" fn(u32, *mut i32) -> i32;
type AssociatedDisplay = unsafe extern "C" fn(*const c_char, *mut i32) -> i32;
type AssociatedOutput = unsafe extern "C" fn(i32, *mut u32) -> i32;
type GetDvc = unsafe extern "C" fn(i32, u32, *mut DvcInfo) -> i32;
type SetDvc = unsafe extern "C" fn(i32, u32, *const DvcInfo) -> i32;
type GetHue = unsafe extern "C" fn(i32, u32, *mut HueInfo) -> i32;
type SetHue = unsafe extern "C" fn(i32, u32, i32) -> i32;

pub struct NvidiaBackend {
    _lib: Library,
    initialize: Initialize,
    enum_display: EnumDisplay,
    associated_display: AssociatedDisplay,
    associated_output: AssociatedOutput,
    get_dvc: GetDvc,
    set_dvc: SetDvc,
    get_hue: GetHue,
    set_hue: SetHue,
    displays: Vec<NvDisplay>,
    display_handles: Vec<i32>,
}

struct NvDisplay { device: String, name: String, handle: i32, output: u32, dvc: Option<DvcInfo>, hue: Option<HueInfo> }
```

Load:
- `Library::new("nvapi64.dll")`
- get `nvapi_QueryInterface`, call with each ID; null pointer = `NotAvailable`.
- `initialize()` must return 0.
- Enumerate display handles 0.. until `EndEnumeration`/`DeviceNotFound`.
- For each handle, `NvAPI_GetAssociatedNvidiaDisplayName` needs ID `0x22A78B05` (add constant) to get `\\.\DISPLAY1`; also `NvAPI_GetAssociatedDisplayOutputId`.
- Read DVC/HUE info to build caps.

Rules:
- `output` default 0 if `AssociatedOutput` fails.
- `Display.name` = device (fallback) or handle-based label.
- `get`: DVC → `Saturation`, HUE → `Hue`.
- `set`: fill `DvcInfo` with current min/max/default and new current; HUE with new angle.
- `set` clamps to `[min, max]`.
- Any non-OK status → `BackendError::Call("NvAPI_...", code)`.
- Laptop: no special rejection.

- [ ] **Step 3: Run tests**

Run: `cargo test -p settcolor-core nvidia`
Expected: 3 passed (no hardware needed).

- [ ] **Step 4: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): NVIDIA NVAPI direct backend"
```

---

### Task 8: Backend detection and diagnostics

**Files:**
- Create: `crates/settcolor-core/src/backend/detect.rs`
- Modify: `crates/settcolor-core/src/backend/mod.rs`

- [ ] **Step 1: Test GPU choice parsing**

```rust
#[test]
fn gpu_choice_roundtrips_json() {
    use crate::config::GpuChoice;
    assert_eq!(serde_json::to_string(&GpuChoice::Auto).unwrap(), "\"auto\"");
    assert_eq!(serde_json::from_str::<GpuChoice>("\"nvidia\"").unwrap(), GpuChoice::Nvidia);
}
```

- [ ] **Step 2: Implement**

```rust
use crate::config::GpuChoice;

pub struct Detection {
    pub backend: Box<dyn ColorBackend>,
    pub diagnostics: String,
}

pub fn detect(choice: GpuChoice) -> std::result::Result<Detection, String> {
    let mut log = String::new();
    let mut candidates: Vec<Box<dyn ColorBackend>> = Vec::new();

    if choice != GpuChoice::Amd {
        match amd::AmdBackend::new() { Ok(b) => { log.push_str("ADL: ok\n"); candidates.push(Box::new(b)); }, Err(e) => log.push_str(&format!("ADL: {e}\n")) }
    }
    if choice != GpuChoice::Nvidia {
        match nvidia::NvidiaBackend::new() { Ok(b) => { log.push_str("NVAPI: ok\n"); candidates.push(Box::new(b)); }, Err(e) => log.push_str(&format!("NVAPI: {e}\n")) }
    }

    if choice == GpuChoice::Auto && candidates.len() == 2 {
        // AMD first by convention; a machine with AMD CPU + NVIDIA dGPU still works because
        // both backends address displays, and the user can force `gpu` in config.
        log.push_str("Ambos backends ativos; usando AMD (force `gpu` para trocar).\n");
        candidates.remove(1);
    }

    let mut backend = candidates.into_iter().next().ok_or_else(|| format!("Nenhum backend disponível.\n{log}"))?;
    let displays = backend.displays().map_err(|e| format!("{e}\n{log}"))?;
    log.push_str(&format!("{} display(s) via {:?}\n", displays.len(), backend.vendor()));
    Ok(Detection { backend, diagnostics: log })
}
```

- [ ] **Step 3: Run**

Run: `cargo test -p settcolor-core` and `cargo build -p settcolor-core`
Expected: PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): GPU backend detection with diagnostics"
```

---

### Task 9: Worker state machine

**Files:**
- Create: `crates/settcolor-core/src/worker.rs`
- Modify: `crates/settcolor-core/src/lib.rs`

- [ ] **Step 1: Tests with mocks**

Define mocks in the test module implementing `ColorBackend` and `ResolutionOps`, recording calls.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MockBackend {
        displays: Vec<Display>,
        values: BTreeMap<String, ColorValues>,
        sets: Vec<(String, ColorValues)>,
    }

    impl ColorBackend for MockBackend {
        fn vendor(&self) -> crate::model::Vendor { crate::model::Vendor::Amd }
        fn displays(&mut self) -> crate::backend::Result<Vec<Display>> { Ok(self.displays.clone()) }
        fn get(&mut self, display: &str) -> crate::backend::Result<ColorValues> {
            Ok(self.values.get(display).cloned().unwrap_or_default())
        }
        fn set(&mut self, display: &str, values: &ColorValues) -> crate::backend::Result<()> {
            self.sets.push((display.to_string(), values.clone()));
            self.values.entry(display.to_string()).or_default().extend(values.clone());
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockRes { modes: BTreeMap<String, DisplayMode>, applied: Vec<(String, DisplayMode)> }

    impl ResolutionOps for MockRes {
        fn current(&mut self, device: &str) -> std::result::Result<DisplayMode, String> {
            self.modes.get(device).copied().ok_or_else(|| "sem modo".into())
        }
        fn apply(&mut self, device: &str, mode: &DisplayMode) -> std::result::Result<(), String> {
            self.applied.push((device.to_string(), *mode));
            self.modes.insert(device.to_string(), *mode);
            Ok(())
        }
    }

    const D1: &str = r"\\.\DISPLAY1";
    const D2: &str = r"\\.\DISPLAY2";

    fn display(device: &str, primary: bool) -> Display {
        Display {
            device: device.into(), name: device.into(), primary,
            caps: crate::model::Caps {
                saturation: Some(crate::model::Range { min: 0, max: 200, default: 100, step: 1 }),
                ..Default::default()
            },
        }
    }

    fn test_worker() -> Worker<MockBackend, MockRes> {
        let mut backend = MockBackend { displays: vec![display(D1, true), display(D2, false)], ..Default::default() };
        backend.values.insert(D1.into(), ColorValues::from([(Attr::Saturation, 100)]));
        backend.values.insert(D2.into(), ColorValues::from([(Attr::Saturation, 100)]));
        let mut config = crate::config::Config::default();
        config.desktop.colors.insert(D1.into(), ColorValues::from([(Attr::Saturation, 100)]));
        config.desktop.colors.insert(D2.into(), ColorValues::from([(Attr::Saturation, 100)]));
        config.profiles.push(Profile {
            name: "CS2".into(), path: r"C:\games\cs2.exe".into(), exe: "cs2".into(),
            colors: [(D1.into(), ColorValues::from([(Attr::Saturation, 160)]))].into(),
            resolution: None,
        });
        Worker::new(backend, MockRes::default(), config).unwrap()
    }

    fn test_worker_with_resolution() -> Worker<MockBackend, MockRes> {
        let mut worker = test_worker();
        worker.config.profiles[0].resolution = Some(DisplayMode { width: 1280, height: 720, refresh: 60 });
        worker.res.modes.insert(D1.into(), DisplayMode { width: 1920, height: 1080, refresh: 144 });
        worker
    }

    fn fg(path: &str, exe: &str) -> Foreground {
        Foreground { pid: 1, path: Some(path.into()), exe: Some(exe.into()), device: Some(D1.into()) }
    }
```

Testes (continuam dentro do `mod tests` acima):

```rust
#[test]
fn activates_profile_and_restores_desktop() {
    let mut w = test_worker(); // 1 display, desktop saturation 100, profile saturation 160
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));
    assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
    w.handle(Command::Foreground(fg("C:\\Windows\\explorer.exe", "explorer")));
    assert_eq!(w.state().active_profile, None);
    assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
}

#[test]
fn unknown_display_inherits_desktop() {
    let mut w = test_worker(); // profile only sets DISPLAY1
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    assert_eq!(w.state().displays[1].current[&Attr::Saturation], 100);
}

#[test]
fn primary_only_skips_secondary() {
    let mut w = test_worker();
    w.config.affect_primary_only = true;
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    assert_eq!(w.state().displays[1].current[&Attr::Saturation], 100);
}

#[test]
fn resolution_snapshot_and_restore() {
    let mut w = test_worker_with_resolution();
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    assert_eq!(w.res.modes.get(D1).copied(), Some(DisplayMode { width: 1280, height: 720, refresh: 60 }));
    w.handle(Command::Foreground(fg("C:\\Windows\\explorer.exe", "explorer")));
    assert_eq!(w.res.modes.get(D1).copied(), Some(DisplayMode { width: 1920, height: 1080, refresh: 144 }));
}

#[test]
fn never_change_resolution_flag_skips_switch() {
    let mut w = test_worker_with_resolution();
    w.config.never_change_resolution = true;
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    assert_eq!(w.res.modes.get(D1).copied(), Some(DisplayMode { width: 1920, height: 1080, refresh: 144 }));
}

#[test]
fn boost_off_forces_desktop_and_profile_reactivates() {
    let mut w = test_worker();
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    w.handle(Command::ToggleBoost);
    assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
    assert!(!w.state().boost);
    w.handle(Command::Foreground(fg("C:\\games\\cs2.exe", "cs2")));
    assert!(w.state().boost);
    assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
}
}
```

- [ ] **Step 2: Run, expect failure**

Run: `cargo test -p settcolor-core worker`
Expected: FAIL.

- [ ] **Step 3: Implement worker**

```rust
use crate::backend::ColorBackend;
use crate::config::{Config, Profile};
use crate::model::{Attr, ColorValues, Display, DisplayMode};
use crate::profile::{match_profile, Foreground};
use std::collections::BTreeMap;

pub trait ResolutionOps: Send {
    fn current(&mut self, device: &str) -> std::result::Result<DisplayMode, String>;
    fn apply(&mut self, device: &str, mode: &DisplayMode) -> std::result::Result<(), String>;
}

pub enum ProfileRef { Desktop, Index(usize) }

pub enum Command {
    Foreground(Foreground),
    ToggleBoost,
    SetBoost(bool),
    SetColor { profile: ProfileRef, device: String, attr: Attr, value: i32 },
    UpsertProfile(Profile),
    RemoveProfile(usize),
    SetGlobalFlags { affect_primary_only: bool, never_change_resolution: bool },
    ReplaceConfig(Box<Config>),
    RescanDisplays,
    Shutdown,
}

#[derive(Clone)]
pub struct DisplayState { pub display: Display, pub current: ColorValues }

pub struct AppState {
    pub displays: Vec<DisplayState>,
    pub active_profile: Option<String>,
    pub active_index: Option<usize>,
    pub boost: bool,
    pub config: Config,
    pub warnings: Vec<String>,
}

pub struct Worker<B: ColorBackend, R: ResolutionOps> {
    backend: B,
    pub res: R,
    pub config: Config,
    pub displays: Vec<Display>,
    current: BTreeMap<String, ColorValues>,
    pub active: Option<usize>,
    active_device: Option<String>,
    pub boost: bool,
    saved_modes: BTreeMap<String, DisplayMode>,
    pub warnings: Vec<String>,
    dirty: bool,
}

impl<B: ColorBackend, R: ResolutionOps> Worker<B, R> {
    pub fn new(mut backend: B, res: R, mut config: Config) -> Result<Self, String> {
        let displays = backend.displays().map_err(|e| e.to_string())?;
        let mut current = BTreeMap::new();
        for display in &displays {
            let values = backend.get(&display.device).unwrap_or_default();
            if !config.desktop.colors.contains_key(&display.device) && !values.is_empty() {
                config.desktop.colors.insert(display.device.clone(), values.clone());
            }
            current.insert(display.device.clone(), values);
        }
        Ok(Self {
            backend, res, config, displays, current, active: None, active_device: None,
            boost: true, saved_modes: BTreeMap::new(), warnings: Vec::new(), dirty: false,
        })
    }

    pub fn take_dirty(&mut self) -> bool { std::mem::take(&mut self.dirty) }

    pub fn handle(&mut self, command: Command) {
        match command {
            Command::Foreground(fg) => self.on_foreground(&fg),
            Command::ToggleBoost => { self.boost = !self.boost; self.reapply(); }
            Command::SetBoost(on) => { self.boost = on; self.reapply(); }
            Command::SetColor { profile, device, attr, value } => self.set_color(profile, &device, attr, value),
            Command::UpsertProfile(profile) => self.upsert_profile(profile),
            Command::RemoveProfile(index) => self.remove_profile(index),
            Command::SetGlobalFlags { affect_primary_only, never_change_resolution } => {
                self.config.affect_primary_only = affect_primary_only;
                self.config.never_change_resolution = never_change_resolution;
                self.reapply();
                self.dirty = true;
            }
            Command::ReplaceConfig(config) => {
                self.config = *config;
                self.seed_missing_desktop();
                self.reapply();
                self.dirty = true;
            }
            Command::RescanDisplays => {
                if let Ok(displays) = self.backend.displays() {
                    self.displays = displays;
                    let missing: Vec<String> = self.displays.iter()
                        .filter(|d| !self.current.contains_key(&d.device))
                        .map(|d| d.device.clone())
                        .collect();
                    for device in missing {
                        let values = self.backend.get(&device).unwrap_or_default();
                        self.current.insert(device, values);
                    }
                    self.seed_missing_desktop();
                    self.reapply();
                    self.dirty = true;
                }
            }
            Command::Shutdown => {}
        }
    }

    fn seed_missing_desktop(&mut self) {
        for display in &self.displays {
            if let std::collections::btree_map::Entry::Vacant(entry) = self.config.desktop.colors.entry(display.device.clone()) {
                if let Some(values) = self.current.get(&display.device) {
                    if !values.is_empty() { entry.insert(values.clone()); }
                }
            }
        }
    }

    fn on_foreground(&mut self, fg: &Foreground) {
        let matched = match_profile(&self.config.profiles, fg).map(|p| p as *const Profile);
        let index = matched.and_then(|ptr| self.config.profiles.iter().position(|p| std::ptr::eq(p, ptr)));
        match index {
            Some(index) => {
                let was_boost = self.boost;
                self.boost = true;
                if self.active != Some(index) || !was_boost {
                    self.restore_resolutions();
                    self.active = Some(index);
                    self.active_device = fg.device.clone();
                    self.apply_profile(index);
                }
            }
            None => {
                if self.active.take().is_some() || !self.boost {
                    self.active_device = None;
                    self.restore_resolutions();
                    self.apply_desktop();
                }
            }
        }
    }

    fn apply_profile(&mut self, index: usize) {
        let profile = self.config.profiles[index].clone();
        if !self.config.never_change_resolution {
            if let Some(mode) = profile.resolution {
                if let Some(device) = self.active_device.clone().or_else(|| self.primary_device()) {
                    self.change_resolution(&device, mode);
                }
            }
        }
        for display in &self.displays {
            if self.config.affect_primary_only && !display.primary { continue; }
            let desktop = self.config.desktop.colors.get(&display.device).cloned().unwrap_or_default();
            let desired = profile.colors.get(&display.device).cloned().unwrap_or_default();
            self.apply_values(&display.device.clone(), merge_values(desktop, desired));
        }
    }

    fn apply_desktop(&mut self) {
        for display in &self.displays {
            if self.config.affect_primary_only && !display.primary { continue; }
            if let Some(values) = self.config.desktop.colors.get(&display.device).cloned() {
                self.apply_values(&display.device.clone(), values);
            }
        }
    }

    fn reapply(&mut self) {
        match self.active {
            Some(index) if self.boost => self.apply_profile(index),
            _ => self.apply_desktop(),
        }
    }

    fn apply_values(&mut self, device: &str, desired: ColorValues) {
        let current = self.current.get(device).cloned().unwrap_or_default();
        let mut delta = ColorValues::new();
        for (attr, value) in &desired {
            if current.get(attr) != Some(value) { delta.insert(*attr, *value); }
        }
        if delta.is_empty() { return; }
        if let Err(e) = self.backend.set(device, &delta) {
            self.warn(format!("{device}: {e}"));
            return;
        }
        self.current.entry(device.to_string()).or_default().extend(delta);
    }

    fn set_color(&mut self, profile: ProfileRef, device: &str, attr: Attr, value: i32) {
        let Some(range) = self.displays.iter().find(|d| d.device == device).and_then(|d| d.caps.range(attr)) else { return };
        let value = range.clamp(value);
        match profile {
            ProfileRef::Desktop => {
                self.config.desktop.colors.entry(device.to_string()).or_default().insert(attr, value);
                if self.active.is_none() || !self.boost {
                    self.apply_values(device, ColorValues::from([(attr, value)]));
                }
            }
            ProfileRef::Index(index) => {
                if let Some(profile) = self.config.profiles.get_mut(index) {
                    profile.colors.entry(device.to_string()).or_default().insert(attr, value);
                }
                if self.active == Some(index) && self.boost {
                    self.apply_values(device, ColorValues::from([(attr, value)]));
                }
            }
        }
        self.dirty = true;
    }

    fn upsert_profile(&mut self, profile: Profile) {
        let index = self.config.profiles.iter().position(|p| p.path.eq_ignore_ascii_case(&profile.path));
        match index {
            Some(index) => self.config.profiles[index] = profile,
            None => self.config.profiles.push(profile),
        }
        self.reapply();
        self.dirty = true;
    }

    fn remove_profile(&mut self, index: usize) {
        if index >= self.config.profiles.len() { return; }
        self.config.profiles.remove(index);
        match self.active {
            Some(active) if active == index => {
                self.active = None;
                self.active_device = None;
                self.restore_resolutions();
                self.apply_desktop();
            }
            Some(active) if active > index => self.active = Some(active - 1),
            _ => {}
        }
        self.dirty = true;
    }

    fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) { self.warnings.push(message); }
    }

    fn primary_device(&self) -> Option<String> {
        self.displays.iter().find(|d| d.primary).or_else(|| self.displays.first()).map(|d| d.device.clone())
    }

    fn change_resolution(&mut self, device: &str, mode: DisplayMode) {
        if self.saved_modes.contains_key(device) { return; }
        match self.res.current(device) {
            Ok(current) => {
                self.saved_modes.insert(device.to_string(), current);
                if let Err(e) = self.res.apply(device, &mode) { self.warn(format!("resolução: {e}")); }
            }
            Err(e) => self.warn(format!("resolução: {e}")),
        }
    }

    fn restore_resolutions(&mut self) {
        for (device, mode) in std::mem::take(&mut self.saved_modes) {
            if let Err(e) = self.res.apply(&device, &mode) { self.warn(format!("restaurar resolução {device}: {e}")); }
        }
    }

    pub fn restore_on_exit(&mut self) {
        self.active = None;
        self.active_device = None;
        self.boost = true;
        self.restore_resolutions();
        self.apply_desktop();
    }

    pub fn state(&self) -> AppState {
        AppState {
            displays: self.displays.iter().map(|display| DisplayState {
                display: display.clone(),
                current: self.current.get(&display.device).cloned().unwrap_or_default(),
            }).collect(),
            active_profile: self.active.and_then(|i| self.config.profiles.get(i)).map(|p| p.name.clone()),
            active_index: self.active,
            boost: self.boost,
            config: self.config.clone(),
            warnings: self.warnings.clone(),
        }
    }
}

fn merge_values(mut base: ColorValues, overlay: ColorValues) -> ColorValues {
    base.extend(overlay);
    base
}
```

- [ ] **Step 4: Run tests**

Run: `cargo test -p settcolor-core worker`
Expected: 6 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): worker state machine with profiles, boost and resolution restore"
```

---

### Task 10: Foreground watcher and hotkey thread

**Files:**
- Create: `crates/settcolor-core/src/events.rs`
- Modify: `crates/settcolor-core/src/lib.rs`

- [ ] **Step 1: Implement event thread**

```rust
use crate::profile::Foreground;
use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_V};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, PeekMessageW, TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WM_HOTKEY};
use windows::Win32::System::Threading::GetCurrentProcessId;

pub enum SystemEvent { Focus(Foreground), ToggleBoost, HotkeyStatus(bool) }

static SENDER: OnceLock<Sender<SystemEvent>> = OnceLock::new();

pub fn spawn(tx: Sender<SystemEvent>) -> std::io::Result<()> {
    let _ = SENDER.set(tx.clone());
    std::thread::Builder::new().name("settcolor-events".into()).spawn(move || unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event_proc), 0, 0, WINEVENT_OUTOFCONTEXT);
        let hotkey_ok = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_V.0 as u32).is_ok();
        let _ = tx.send(SystemEvent::HotkeyStatus(hotkey_ok));
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY && msg.wParam.0 == 1 { let _ = tx.send(SystemEvent::ToggleBoost); }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnregisterHotKey(None, 1);
        let _ = UnhookWinEvent(hook);
    }).map(|_| ())
}

unsafe extern "system" fn win_event_proc(_hook: HWINEVENTHOOK, _event: u32, hwnd: HWND, _object: i32, _child: i32, _thread: u32, _time: u32) {
    if hwnd.0.is_null() { return; }
    let Some(tx) = SENDER.get() else { return };
    let _ = tx.send(SystemEvent::Focus(foreground_from_window(hwnd)));
}

unsafe fn foreground_from_window(hwnd: HWND) -> Foreground {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == GetCurrentProcessId() { return Foreground::default(); }
    let device = {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let len = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
            Some(String::from_utf16_lossy(&info.szDevice[..len]))
        } else { None }
    };
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok();
    let path = process.and_then(|p| {
        let mut buffer = vec![0u16; 1024];
        let mut size = buffer.len() as u32;
        QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buffer.as_mut_ptr()), &mut size)
            .ok()
            .map(|_| String::from_utf16_lossy(&buffer[..size as usize]))
    });
    if let Some(process) = process { let _ = windows::Win32::Foundation::CloseHandle(process); }
    let exe = path.as_deref().and_then(|p| std::path::Path::new(p).file_stem()).map(|s| s.to_string_lossy().to_lowercase());
    Foreground { pid, path, exe, device }
}
```

- [ ] **Step 2: Build**

Run: `cargo build -p settcolor-core`
Expected: compiles.

- [ ] **Step 3: Manual smoke (temporary bin or test)**

Run: `cargo test -p settcolor-core` (no live test here). Real check happens in Task 14 checklist: focus windows, worker receives events.

- [ ] **Step 4: Commit**

```bash
git add crates/settcolor-core
git commit -m "feat(core): foreground hook and global hotkey thread"
```

---

### Task 11: App shell, single instance, logging, i18n

**Files:**
- Create: `crates/settcolor-app/src/i18n.rs`
- Create: `crates/settcolor-app/src/logging.rs`
- Create: `crates/settcolor-app/src/single_instance.rs`
- Modify: `crates/settcolor-app/src/main.rs`

- [ ] **Step 1: i18n**

```rust
use settcolor_core::config::Language;

pub struct Strings {
    pub add_app: &'static str,
    pub processes: &'static str,
    pub desktop: &'static str,
    pub profiles: &'static str,
    pub boost_on: &'static str,
    pub boost_off: &'static str,
    pub resolution_switch: &'static str,
    pub remove: &'static str,
    pub save: &'static str,
    pub cancel: &'static str,
    pub import: &'static str,
    pub autostart: &'static str,
    pub language: &'static str,
    pub warnings: &'static str,
    pub default_value: &'static str,
    pub hotkey_failed: &'static str,
}

static PT: Strings = Strings { add_app: "Adicionar app", processes: "Processos", desktop: "Desktop", profiles: "Perfis", boost_on: "Boost: ON", boost_off: "Boost: OFF", resolution_switch: "Mudar resolução ao focar", remove: "Remover", save: "Salvar", cancel: "Cancelar", import: "Importar vibranceGUI", autostart: "Iniciar com o Windows", language: "Idioma", warnings: "Avisos", default_value: "Padrão", hotkey_failed: "Hotkey Ctrl+Alt+V indisponível" };
static EN: Strings = Strings { add_app: "Add app", processes: "Processes", desktop: "Desktop", profiles: "Profiles", boost_on: "Boost: ON", boost_off: "Boost: OFF", resolution_switch: "Switch resolution on focus", remove: "Remove", save: "Save", cancel: "Cancel", import: "Import vibranceGUI", autostart: "Start with Windows", language: "Language", warnings: "Warnings", default_value: "Default", hotkey_failed: "Hotkey Ctrl+Alt+V unavailable" };

pub fn resolve(language: Language) -> &'static Strings {
    match resolve_language(language) { Language::PtBr => &PT, _ => &EN }
}

pub fn resolve_language(language: Language) -> Language {
    match language {
        Language::Auto => {
            let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
            if lang & 0x3ff == 0x16 { Language::PtBr } else { Language::En }
        }
        other => other,
    }
}
```

Add `"Win32_Globalization"` to app `windows` features.

- [ ] **Step 2: Logging**

```rust
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

pub fn log_path() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("SETTColor").join("settcolor.log")
}

pub fn log(message: &str) {
    let path = log_path();
    if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
    if std::fs::metadata(&path).map(|m| m.len() > 1_048_576).unwrap_or(false) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{}] {message}", chrono_like_timestamp());
    }
}

fn chrono_like_timestamp() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("{}.{:03}s", now.as_secs(), now.subsec_millis())
}
```

- [ ] **Step 3: Single instance**

```rust
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

pub struct InstanceGuard(HANDLE);

impl InstanceGuard {
    pub fn acquire() -> Option<Self> {
        unsafe {
            let handle = CreateMutexW(None, false, w!("SETTColor~Mutex")).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
                None
            } else {
                Some(Self(handle))
            }
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) { let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) }; }
}
```

- [ ] **Step 4: Main shell**

`main.rs` responsibilities:
1. `InstanceGuard::acquire()`; if `None`, show `MessageBoxW` "SETTColor já está em execução." and exit.
2. Parse `-minimized`.
3. Load config, detect backend, create worker.
4. Spawn worker thread + event thread; channels:
   - `ui_tx: Sender<Command>`
   - `ui_rx: Receiver<AppState>`
   - `Cmd` enum also carries `Shutdown`.
5. Create eframe window (hidden if `-minimized`), tray icon.
6. On exit: send `Shutdown`, worker calls `restore_on_exit()` and saves config.

Exact channel wiring is in Task 14; here only the shell with a placeholder `App` that draws "SETTColor carregando" is not acceptable. Instead implement the full wiring in Task 14 and keep this task to the three modules + `main` printing diagnostics when run with `--diagnose`:

```
settcolor.exe --diagnose
ADL: ok
NVAPI: nvapi64.dll não encontrada
2 display(s) via Amd
```

`--diagnose` path: load config, `detect`, print diagnostics, exit. This gives an early manual check without UI.

- [ ] **Step 5: Build and diagnose**

Run: `cargo run -p settcolor-app -- --diagnose`
Expected: prints backend + displays on this machine.

- [ ] **Step 6: Commit**

```bash
git add crates/settcolor-app
git commit -m "feat(app): i18n, logging, single instance and diagnose mode"
```

---

### Task 12: Main UI (sidebar + detail panel)

**Files:**
- Create: `crates/settcolor-app/src/ui/mod.rs`
- Create: `crates/settcolor-app/src/ui/sidebar.rs`
- Create: `crates/settcolor-app/src/ui/detail.rs`
- Create: `crates/settcolor-app/src/ui/icons.rs`

- [ ] **Step 1: App state/view model**

```rust
pub enum Selection { Desktop, Profile(usize) }

pub struct Model {
    pub state: AppState,
    pub selection: Selection,
    pub lang: Language,
    pub warnings: Vec<String>,
    pub backend_ok: bool,
    pub gpu_label: String,
}

impl Model {
    pub fn selected_profile(&self) -> Option<&Profile> {
        match self.selection { Selection::Profile(i) => self.state.config.profiles.get(i), _ => None }
    }
}
```

- [ ] **Step 2: Sidebar**

Requirements:
- Header: GPU name + boost toggle button (`ui.selectable_label` or custom button) that sends `Command::ToggleBoost`.
- Section "GERAL": `Desktop` entry.
- Section "PERFIS": list with icon, name, warning icon if `!Path::new(&p.path).exists()`.
- Buttons: `+` (add via rfd file dialog + `Command::UpsertProfile`), "Processos" (opens process modal from Task 13).
- Width fixed 260 px, scrollable.
- Selecting updates `Model.selection`.

- [ ] **Step 3: Detail panel**

For Desktop: same editors as profile but reads/writes `config.desktop.colors`.
For Profile: name/path fields (commit on focus lost), per-display collapsible sections, sliders, resolution section, remove button.

Slider per attribute:
```rust
let range = display.caps.range(attr).unwrap();
let mut value = values.get(&attr).copied().unwrap_or(range.default);
let response = ui.add(egui::Slider::new(&mut value, range.min..=range.max).step_by(range.step as f64));
if response.changed() {
    commands.send(Command::SetColor { profile: target, device: display.device.clone(), attr, value });
}
ui.label(format!("{}%", percent(value, &range)));
if ui.small_button(strings.default_value).clicked() {
    commands.send(Command::SetColor { profile: target, device: display.device.clone(), attr, value: range.default });
}
```
- Only iterate `ALL_ATTRS` where `display.caps.supports(attr)`.
- Displays rendered in a collapsible for each, primary labeled.
- Resolution: checkbox bound to `profile.resolution.is_some()`; when enabled, mode dropdown from `Win32Resolution::list_modes(primary_device)`; sends `Command::UpsertProfile` with the updated profile.
- Remaining flags (affect primary only, never change resolution, autostart, language, import) in a settings section at the bottom of the detail panel for Desktop, or a small gear at sidebar bottom. Implement as: gear toggles `show_settings`, settings rendered as a `Window`.

- [ ] **Step 4: Icons**

```rust
pub fn icon_for(path: &str) -> Option<egui::IconData> {
    // SHGetFileInfoW(SHGFI_ICON | SHGFI_LARGEICON) -> HICON
    // GetIconInfo -> hbmColor; GetObjectW -> BITMAP; GetDIBits -> BGRA bottom-up
    // flip rows, return IconData { rgba, width, height }
}
```

Rules: cache `HashMap<String, Option<egui::IconData>>`; convert HICON to RGBA; always `DestroyIcon`; on failure return `None` and draw a colored square with the first letter.

- [ ] **Step 5: App loop**

```rust
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.drain_worker_messages(ctx);
        self.poll_tray(ctx);
        sidebar::show(ctx, &mut self.model, &self.commands, &mut self.selection);
        detail::show(ctx, &mut self.model, &self.commands, &mut self.show_settings);
        if self.quit_requested { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
    }
}
```

- [ ] **Step 6: Build and visual smoke**

Run: `cargo run -p settcolor-app`
Expected: window opens, AMD displays listed, sliders move saturation live.

- [ ] **Step 7: Commit**

```bash
git add crates/settcolor-app
git commit -m "feat(app): sidebar and per-monitor profile editor"
```

---

### Task 13: Process picker, import dialog, settings

**Files:**
- Create: `crates/settcolor-app/src/ui/process_picker.rs`
- Create: `crates/settcolor-app/src/ui/import_dialog.rs`
- Modify: `crates/settcolor-app/src/ui/detail.rs`

- [ ] **Step 1: Process picker**

Use `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` + `Process32FirstW`/`Process32NextW`. For each PID, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`; skip empty, skip self, dedupe by path. Modal with filter text, list (icon + name + path), double-click or "Adicionar" sends `UpsertProfile` with `name = file stem`, `path`, `exe`, and default colors = desktop colors. Refresh button.

- [ ] **Step 2: Add file dialog**

`rfd::FileDialog::new().add_filter("Executáveis", &["exe"]).pick_file()`; on selection, if no profile with same path, send `UpsertProfile`.

- [ ] **Step 3: Import dialog**

- On startup, if `old_config_dir()` has both files and `config.profiles.is_empty()`, set `pending_import = Some(preview)`.
- Preview built by reading files and calling `import::build_import` with current displays. Show notice, profile count, scale, converted desktop level. Buttons Cancelar / Importar.
- On import: `Command::ReplaceConfig(Box::new(result.config))`, mark `import_done` in a local marker file `%APPDATA%\SETTColor\imported` to not ask again. Also menu item re-opens preview.

- [ ] **Step 4: Settings**

- Autostart checkbox ↔ `winreg`: key `Software\Microsoft\Windows\CurrentVersion\Run`, value `SETTColor`; write `"<exe path>" -minimized`; delete on false. Reflect actual registry state on open.
- Language combo (`Auto`, `PT-BR`, `EN`): updates config + `lang` immediately.
- Global flags checkboxes → `Command::SetGlobalFlags`.
- GPU selector (`auto/amd/nvidia`) writes config; shows "reinicie para aplicar".

- [ ] **Step 5: Build**

Run: `cargo build -p settcolor-app`
Expected: compiles.

- [ ] **Step 6: Commit**

```bash
git add crates/settcolor-app
git commit -m "feat(app): process picker, import preview and settings"
```

---

### Task 14: Full wiring, tray, exit behavior

**Files:**
- Create: `crates/settcolor-app/src/tray.rs`
- Modify: `crates/settcolor-app/src/main.rs`
- Modify: `crates/settcolor-app/src/ui/mod.rs`

- [ ] **Step 1: Worker thread**

`main.rs`:

```rust
let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Command>();
let (state_tx, state_rx) = std::sync::mpsc::channel::<AppState>();
let (event_tx, event_rx) = std::sync::mpsc::channel::<SystemEvent>();
let ctx = cc.egui_ctx.clone();
let config_path = settcolor_core::config::config_path();
std::thread::spawn(move || {
    let mut worker = Worker::new(backend, Win32Resolution, config.clone()).expect("worker");
    let _ = state_tx.send(worker.state());
    while let Ok(first) = cmd_rx.recv() {
        let mut commands = vec![first];
        while let Ok(next) = cmd_rx.try_recv() { commands.push(next); }
        let mut shutdown = false;
        for command in commands {
            match command {
                Command::Shutdown => { shutdown = true; }
                other => worker.handle(other),
            }
        }
        if shutdown {
            worker.restore_on_exit();
            if let Err(e) = settcolor_core::config::save(&worker.config, &config_path) {
                crate::logging::log(&format!("falha ao salvar config: {e}"));
            }
            let _ = state_tx.send(worker.state());
            break;
        }
        if worker.take_dirty() {
            if let Err(e) = settcolor_core::config::save(&worker.config, &config_path) {
                crate::logging::log(&format!("falha ao salvar config: {e}"));
            }
        }
        let _ = state_tx.send(worker.state());
        ctx.request_repaint();
    }
});
```

Bridge `SystemEvent` → `Command`: a small thread forwards `Focus(fg)` to `Command::Foreground(fg)`, `ToggleBoost` to `Command::ToggleBoost`; `HotkeyStatus(ok)` to app banner via `AppState.warnings`.

- [ ] **Step 2: Tray**

```rust
pub struct Tray { pub icon: tray_icon::TrayIcon, pub show_item: tray_icon::menu::MenuItem, pub boost_item: tray_icon::menu::MenuItem, pub autostart_item: tray_icon::menu::MenuItem, pub quit_item: tray_icon::menu::MenuItem }

pub fn create() -> Option<Tray> {
    let menu = tray_icon::menu::Menu::new();
    let show = tray_icon::menu::MenuItem::new("Mostrar", true, None);
    let boost = tray_icon::menu::MenuItem::new("Boost", true, None);
    let autostart = tray_icon::menu::MenuItem::new("Autostart", true, None);
    let quit = tray_icon::menu::MenuItem::new("Sair", true, None);
    menu.append(&show).ok()?; menu.append(&boost).ok()?; menu.append(&autostart).ok()?; menu.append(&quit).ok()?;
    let icon = tray_icon::Icon::from_rgba(icon_rgba(), 32, 32).ok()?;
    let tray = tray_icon::TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("SETTColor").with_icon(icon).build().ok()?;
    Some(Tray { icon: tray, show_item: show, boost_item: boost, autostart_item: autostart, quit_item: quit })
}
```

Poll in `update`:
- `MenuEvent::receiver().try_iter()`:
  - show → `ViewportCommand::Visible(true)` + `Focus`.
  - boost → send `ToggleBoost`.
  - autostart → toggle registry.
  - quit → set `quit_requested`.
- Window close request: `ctx.input(|i| i.viewport().close_requested())` → cancel close and hide unless `quit_requested`.
- Hide: `ViewportCommand::Visible(false)`; `-minimized` starts hidden.
- `icon_rgba()`: 32x32 rounded square, color `#3B82F6`, white "S" drawn with simple pixel mask (no font dependency). Deterministic.

- [ ] **Step 3: Exit path**

On `quit_requested`: send `Command::Shutdown`, wait up to 2 s for final state, save config, `std::process::exit(0)` if eframe does not exit cleanly. Closing the last window must not skip restoration.

- [ ] **Step 4: Build and run**

Run: `cargo build -p settcolor-app`
Run: `cargo run -p settcolor-app`
Expected: tray present, close hides, tray "Mostrar" restores, quit restores desktop saturation.

- [ ] **Step 5: Commit**

```bash
git add crates/settcolor-app
git commit -m "feat(app): wire worker, tray and clean exit restore"
```

---

### Task 15: Manual validation, README, release build

**Files:**
- Create: `README.md`
- Create: `docs/nvidia-test-checklist.md`
- Modify: `docs/superpowers/specs/2026-12-06-settcolor-design.md` (only if behavior changed)

- [ ] **Step 1: README**

Include: what it is, requirements (Windows 10/11 x64, AMD or NVIDIA driver), build command, config path, hotkey, known limits (NVIDIA brightness/contrast unsupported, one backend per run), and the exact warning that the NVIDIA path was validated only on the tester's machine.

- [ ] **Step 2: NVIDIA checklist**

```
[ ] nvapi64.dll found
[ ] backend initializes (log)
[ ] displays enumerate with correct \\.\DISPLAYn
[ ] saturation read shows panel value
[ ] saturation set changes screen
[ ] hue read/set (if supported)
[ ] per-monitor values independent
[ ] desktop restored on exit
[ ] laptop dGPU: either works or shows NVAPI error code, no crash
```

- [ ] **Step 3: Manual AMD validation**

On the RX 5700 XT:
1. Move saturation slider → screen changes; value persists after restart.
2. Add `cs2.exe` profile (file picker) with higher saturation; launch/focus game → profile applies; alt-tab to Explorer → desktop restores.
3. Enable resolution switch to 1280x720@60 for the profile; focus → mode changes; unfocus → original mode restored.
4. Toggle boost with `Ctrl+Alt+V` inside the game → desktop value; focus game again → profile value.
5. Kill the app from Task Manager → next start restores desktop (startup seed) or at least does not leave stuck; document that hard kill cannot restore without a service.
6. Import fixture config → profiles appear, values clamped to 0–200.
7. Switch language auto/EN/PT → labels change without restart.
8. Autostart register/unregister via UI → check `HKCU\...\Run`.
9. Second instance → message and exit.
10. `--minimized` → tray only.

- [ ] **Step 4: Release build**

Run: `cargo build --release -p settcolor-app`
Expected: `target/release/settcolor.exe` (~10–20 MB), no extra runtime DLLs.

- [ ] **Step 5: Commit**

```bash
git add README.md docs
git commit -m "docs: usage, NVIDIA test checklist and validation notes"
```

---

## Self-review notes

- **Spec coverage:** all v1 bullets map to Tasks 1–14; import to Task 4/13; hotkey to Task 10; autostart to Task 13; UI/i18n to Task 11/12; errors/logs to Task 2/11/14; tests to each task.
- **Known deviation from spec:** resolution lives in a shared module instead of the backend trait; spec already updated.
- **Type consistency:** `Range`, `Attr`, `Display`, `Config`, `Profile`, `Command`, `AppState`, `SystemEvent` names are used identically across tasks.
- **Worker cache:** `Worker` must keep `current: BTreeMap<String, ColorValues>` (seeded at `new`, updated after each successful `set`) so `state()` and delta calculations never call the driver twice. Add this field in Task 9; snippet shows the intent.
- **Windows API constants** may differ in the `windows` crate version; adjust imports, not behavior.
