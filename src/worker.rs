use crate::backend::ColorBackend;
use crate::config::{Config, Profile};
use crate::model::{Attr, ColorValues, Display, DisplayMode};
use crate::profile::{Foreground, match_profile};
use std::collections::BTreeMap;

pub trait ResolutionOps: Send {
    fn current(&mut self, device: &str) -> std::result::Result<DisplayMode, String>;
    fn apply(&mut self, device: &str, mode: &DisplayMode) -> std::result::Result<(), String>;
}

#[derive(Clone, Copy)]
pub enum ProfileRef {
    Desktop,
    Index(usize),
}

#[allow(dead_code)]
pub enum Command {
    Foreground(Foreground),
    ToggleBoost,
    SetBoost(bool),
    SetColor {
        profile: ProfileRef,
        device: String,
        attr: Attr,
        value: i32,
    },
    UpsertProfile(Profile),
    RemoveProfile(usize),
    SetGlobalFlags {
        affect_primary_only: bool,
        never_change_resolution: bool,
    },
    SetAutostart(bool),
    SetLanguage(crate::config::Language),
    SetGpu(crate::config::GpuChoice),
    ReplaceConfig(Box<Config>),
    RescanDisplays,
    HotkeyStatus(bool),
    SetHotkeys {
        toggle: String,
        cycle: String,
    },
    CycleProfile,
    Shutdown,
}

#[derive(Clone)]
pub struct DisplayState {
    pub display: Display,
    pub current: ColorValues,
}

#[allow(dead_code)]
pub struct AppState {
    pub displays: Vec<DisplayState>,
    pub active_profile: Option<String>,
    pub active_index: Option<usize>,
    pub boost: bool,
    pub hotkey_ok: bool,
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
    hotkey_ok: bool,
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
                config
                    .desktop
                    .colors
                    .insert(display.device.clone(), values.clone());
            }
            current.insert(display.device.clone(), values);
        }
        Ok(Self {
            backend,
            res,
            config,
            displays,
            current,
            active: None,
            active_device: None,
            boost: true,
            hotkey_ok: true,
            saved_modes: BTreeMap::new(),
            warnings: Vec::new(),
            dirty: false,
        })
        .map(|mut worker| {
            worker.apply_desktop();
            worker
        })
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn handle(&mut self, command: Command) {
        match command {
            Command::Foreground(fg) => self.on_foreground(&fg),
            Command::ToggleBoost => {
                self.boost = !self.boost;
                self.reapply();
            }
            Command::SetBoost(on) => {
                self.boost = on;
                self.reapply();
            }
            Command::SetColor {
                profile,
                device,
                attr,
                value,
            } => self.set_color(profile, &device, attr, value),
            Command::UpsertProfile(profile) => self.upsert_profile(profile),
            Command::RemoveProfile(index) => self.remove_profile(index),
            Command::SetGlobalFlags {
                affect_primary_only,
                never_change_resolution,
            } => {
                self.config.affect_primary_only = affect_primary_only;
                self.config.never_change_resolution = never_change_resolution;
                self.reapply();
                self.dirty = true;
            }
            Command::SetAutostart(on) => {
                self.config.autostart = on;
                self.dirty = true;
            }
            Command::SetLanguage(language) => {
                self.config.language = language;
                self.dirty = true;
            }
            Command::SetGpu(gpu) => {
                self.config.gpu = gpu;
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
                    let missing: Vec<String> = self
                        .displays
                        .iter()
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
            Command::HotkeyStatus(ok) => {
                self.hotkey_ok = ok;
            }
            Command::SetHotkeys { toggle, cycle } => {
                self.config.hotkey = toggle;
                self.config.cycle_hotkey = cycle;
                self.dirty = true;
            }
            Command::CycleProfile => self.cycle_profile(),
            Command::Shutdown => {}
        }
    }

    fn seed_missing_desktop(&mut self) {
        for display in &self.displays {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.config.desktop.colors.entry(display.device.clone())
            {
                if let Some(values) = self.current.get(&display.device) {
                    if !values.is_empty() {
                        entry.insert(values.clone());
                    }
                }
            }
        }
    }

    fn on_foreground(&mut self, fg: &Foreground) {
        let matched = match_profile(&self.config.profiles, fg).map(|p| p as *const Profile);
        let index = matched.and_then(|ptr| {
            self.config
                .profiles
                .iter()
                .position(|p| std::ptr::eq(p, ptr))
        });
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
        let displays = self.displays.clone();
        for display in displays {
            if self.config.affect_primary_only && !display.primary {
                continue;
            }
            let desktop = self
                .config
                .desktop
                .colors
                .get(&display.device)
                .cloned()
                .unwrap_or_default();
            let desired = profile
                .colors
                .get(&display.device)
                .cloned()
                .unwrap_or_default();
            self.apply_values(&display.device, merge_values(desktop, desired));
        }
    }

    fn apply_desktop(&mut self) {
        let displays = self.displays.clone();
        for display in displays {
            if self.config.affect_primary_only && !display.primary {
                continue;
            }
            if let Some(values) = self.config.desktop.colors.get(&display.device).cloned() {
                self.apply_values(&display.device, values);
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
            if current.get(attr) != Some(value) {
                delta.insert(*attr, *value);
            }
        }
        if delta.is_empty() {
            return;
        }
        if let Err(e) = self.backend.set(device, &delta) {
            self.warn(format!("{device}: {e}"));
            return;
        }
        self.current
            .entry(device.to_string())
            .or_default()
            .extend(delta);
    }

    fn cycle_profile(&mut self) {
        if self.config.profiles.is_empty() {
            return;
        }
        let next = match self.active {
            Some(index) => (index + 1) % self.config.profiles.len(),
            None => 0,
        };
        self.restore_resolutions();
        self.boost = true;
        self.active = Some(next);
        self.active_device = self.primary_device();
        self.apply_profile(next);
    }

    fn set_color(&mut self, profile: ProfileRef, device: &str, attr: Attr, value: i32) {
        let Some(range) = self
            .displays
            .iter()
            .find(|d| d.device == device)
            .and_then(|d| d.caps.range(attr))
        else {
            return;
        };
        let value = range.clamp(value);
        match profile {
            ProfileRef::Desktop => {
                self.config
                    .desktop
                    .colors
                    .entry(device.to_string())
                    .or_default()
                    .insert(attr, value);
                if self.active.is_none() || !self.boost {
                    self.apply_values(device, ColorValues::from([(attr, value)]));
                }
            }
            ProfileRef::Index(index) => {
                if let Some(profile) = self.config.profiles.get_mut(index) {
                    profile
                        .colors
                        .entry(device.to_string())
                        .or_default()
                        .insert(attr, value);
                }
                if self.active == Some(index) && self.boost {
                    self.apply_values(device, ColorValues::from([(attr, value)]));
                }
            }
        }
        self.dirty = true;
    }

    fn upsert_profile(&mut self, profile: Profile) {
        let index = self
            .config
            .profiles
            .iter()
            .position(|p| p.path.eq_ignore_ascii_case(&profile.path));
        match index {
            Some(index) => self.config.profiles[index] = profile,
            None => self.config.profiles.push(profile),
        }
        self.reapply();
        self.dirty = true;
    }

    fn remove_profile(&mut self, index: usize) {
        if index >= self.config.profiles.len() {
            return;
        }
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
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn primary_device(&self) -> Option<String> {
        self.displays
            .iter()
            .find(|d| d.primary)
            .or_else(|| self.displays.first())
            .map(|d| d.device.clone())
    }

    fn change_resolution(&mut self, device: &str, mode: DisplayMode) {
        if self.saved_modes.contains_key(device) {
            return;
        }
        match self.res.current(device) {
            Ok(current) => {
                self.saved_modes.insert(device.to_string(), current);
                if let Err(e) = self.res.apply(device, &mode) {
                    self.warn(format!("resolução: {e}"));
                }
            }
            Err(e) => self.warn(format!("resolução: {e}")),
        }
    }

    fn restore_resolutions(&mut self) {
        for (device, mode) in std::mem::take(&mut self.saved_modes) {
            if let Err(e) = self.res.apply(&device, &mode) {
                self.warn(format!("restaurar resolução {device}: {e}"));
            }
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
            displays: self
                .displays
                .iter()
                .map(|display| DisplayState {
                    display: display.clone(),
                    current: self
                        .current
                        .get(&display.device)
                        .cloned()
                        .unwrap_or_default(),
                })
                .collect(),
            active_profile: self
                .active
                .and_then(|i| self.config.profiles.get(i))
                .map(|p| p.name.clone()),
            active_index: self.active,
            boost: self.boost,
            hotkey_ok: self.hotkey_ok,
            config: self.config.clone(),
            warnings: self.warnings.clone(),
        }
    }
}

fn merge_values(mut base: ColorValues, overlay: ColorValues) -> ColorValues {
    base.extend(overlay);
    base
}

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
        fn vendor(&self) -> crate::model::Vendor {
            crate::model::Vendor::Amd
        }

        fn displays(&mut self) -> crate::backend::Result<Vec<Display>> {
            Ok(self.displays.clone())
        }

        fn get(&mut self, display: &str) -> crate::backend::Result<ColorValues> {
            Ok(self.values.get(display).cloned().unwrap_or_default())
        }

        fn set(&mut self, display: &str, values: &ColorValues) -> crate::backend::Result<()> {
            self.sets.push((display.to_string(), values.clone()));
            self.values
                .entry(display.to_string())
                .or_default()
                .extend(values.clone());
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockRes {
        modes: BTreeMap<String, DisplayMode>,
        applied: Vec<(String, DisplayMode)>,
    }

    impl ResolutionOps for MockRes {
        fn current(&mut self, device: &str) -> std::result::Result<DisplayMode, String> {
            self.modes
                .get(device)
                .copied()
                .ok_or_else(|| "sem modo".into())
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
            device: device.into(),
            name: device.into(),
            primary,
            caps: crate::model::Caps {
                saturation: Some(crate::model::Range {
                    min: 0,
                    max: 200,
                    default: 100,
                    step: 1,
                }),
                ..Default::default()
            },
        }
    }

    fn test_worker() -> Worker<MockBackend, MockRes> {
        let mut backend = MockBackend {
            displays: vec![display(D1, true), display(D2, false)],
            ..Default::default()
        };
        backend
            .values
            .insert(D1.into(), ColorValues::from([(Attr::Saturation, 100)]));
        backend
            .values
            .insert(D2.into(), ColorValues::from([(Attr::Saturation, 100)]));
        let mut config = crate::config::Config::default();
        config
            .desktop
            .colors
            .insert(D1.into(), ColorValues::from([(Attr::Saturation, 100)]));
        config
            .desktop
            .colors
            .insert(D2.into(), ColorValues::from([(Attr::Saturation, 100)]));
        config.profiles.push(Profile {
            name: "CS2".into(),
            path: r"C:\games\cs2.exe".into(),
            exe: "cs2".into(),
            colors: [(D1.into(), ColorValues::from([(Attr::Saturation, 160)]))].into(),
            resolution: None,
        });
        Worker::new(backend, MockRes::default(), config).unwrap()
    }

    fn test_worker_with_resolution() -> Worker<MockBackend, MockRes> {
        let mut worker = test_worker();
        worker.config.profiles[0].resolution = Some(DisplayMode {
            width: 1280,
            height: 720,
            refresh: 60,
        });
        worker.res.modes.insert(
            D1.into(),
            DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 144,
            },
        );
        worker
    }

    fn fg(path: &str, exe: &str) -> Foreground {
        Foreground {
            pid: 1,
            path: Some(path.into()),
            exe: Some(exe.into()),
            device: Some(D1.into()),
        }
    }

    #[test]
    fn activates_profile_and_restores_desktop() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
        w.handle(Command::Foreground(fg(
            r"C:\Windows\explorer.exe",
            "explorer",
        )));
        assert_eq!(w.state().active_profile, None);
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
    }

    #[test]
    fn unknown_display_inherits_desktop() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.state().displays[1].current[&Attr::Saturation], 100);
    }

    #[test]
    fn primary_only_skips_secondary() {
        let mut w = test_worker();
        w.config.affect_primary_only = true;
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.state().displays[1].current[&Attr::Saturation], 100);
    }

    #[test]
    fn resolution_snapshot_and_restore() {
        let mut w = test_worker_with_resolution();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(
            w.res.modes.get(D1).copied(),
            Some(DisplayMode {
                width: 1280,
                height: 720,
                refresh: 60
            })
        );
        w.handle(Command::Foreground(fg(
            r"C:\Windows\explorer.exe",
            "explorer",
        )));
        assert_eq!(
            w.res.modes.get(D1).copied(),
            Some(DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 144
            })
        );
    }

    #[test]
    fn never_change_resolution_flag_skips_switch() {
        let mut w = test_worker_with_resolution();
        w.config.never_change_resolution = true;
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(
            w.res.modes.get(D1).copied(),
            Some(DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 144
            })
        );
    }

    #[test]
    fn boost_off_forces_desktop_and_profile_reactivates() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        w.handle(Command::ToggleBoost);
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
        assert!(!w.state().boost);
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert!(w.state().boost);
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
    }

    #[test]
    fn cycle_profile_walks_the_list() {
        let mut w = test_worker();
        let mut second = w.config.profiles[0].clone();
        second.name = "Second".into();
        second.path = r"C:\games\second.exe".into();
        w.config.profiles.push(second);

        w.handle(Command::CycleProfile);
        assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));
        w.handle(Command::CycleProfile);
        assert_eq!(w.state().active_profile.as_deref(), Some("Second"));
        w.handle(Command::CycleProfile);
        assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));
    }

    #[test]
    fn removing_active_profile_restores_desktop() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);

        w.handle(Command::RemoveProfile(0));

        assert_eq!(w.state().active_profile, None);
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
    }

    #[test]
    fn removing_active_profile_restores_resolution() {
        let mut w = test_worker_with_resolution();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(
            w.res.modes.get(D1).copied(),
            Some(DisplayMode {
                width: 1280,
                height: 720,
                refresh: 60
            })
        );

        w.handle(Command::RemoveProfile(0));

        assert_eq!(w.state().active_profile, None);
        assert_eq!(
            w.res.modes.get(D1).copied(),
            Some(DisplayMode {
                width: 1920,
                height: 1080,
                refresh: 144
            })
        );
    }

    #[test]
    fn removing_profile_before_active_keeps_it_active() {
        let mut w = test_worker();
        let mut second = w.config.profiles[0].clone();
        second.name = "Second".into();
        second.path = r"C:\games\second.exe".into();
        second.exe = "second".into();
        second.colors = [(D1.into(), ColorValues::from([(Attr::Saturation, 180)]))].into();
        w.config.profiles.push(second);

        w.handle(Command::Foreground(fg(r"C:\games\second.exe", "second")));
        assert_eq!(w.state().active_profile.as_deref(), Some("Second"));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 180);

        w.handle(Command::RemoveProfile(0));

        assert_eq!(w.state().active_profile.as_deref(), Some("Second"));
        assert_eq!(w.state().active_index, Some(0));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 180);
    }

    #[test]
    fn removing_inactive_profile_leaves_active_untouched() {
        let mut w = test_worker();
        let mut second = w.config.profiles[0].clone();
        second.name = "Second".into();
        second.path = r"C:\games\second.exe".into();
        second.exe = "second".into();
        w.config.profiles.push(second);

        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));

        w.handle(Command::RemoveProfile(1));

        assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
    }
}
