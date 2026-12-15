use crate::backend::ColorBackend;
use crate::config::{Config, NightMode, Profile};
use crate::gamma::{GammaCurve, NEUTRAL_KELVIN};
use crate::model::{ALL_ATTRS, Attr, ColorValues, Display, DisplayMode, GAMMA_ATTRS};
use crate::profile::{Foreground, match_profile};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub trait ResolutionOps: Send {
    fn current(&mut self, device: &str) -> std::result::Result<DisplayMode, String>;
    fn apply(&mut self, device: &str, mode: &DisplayMode) -> std::result::Result<(), String>;
}

pub trait GammaOps: Send {
    /// Remembers the current ramp of `device`; returns false if the device has no gamma ramp.
    fn capture(&mut self, device: &str) -> bool;
    fn apply(&mut self, device: &str, curve: &GammaCurve) -> std::result::Result<(), String>;
    fn restore_all(&mut self);
}

#[derive(Clone, Copy)]
pub enum ProfileRef {
    Desktop,
    Index(usize),
}

pub enum Command {
    Foreground(Foreground),
    ToggleBoost,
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
    SetFocusDelay(u32),
    SetNotifications(bool),
    SetNight(NightMode),
    NightKelvin(u32),
    ReplaceConfig(Box<Config>),
    HotkeyStatus(bool),
    SetHotkeys {
        toggle: String,
        cycle: String,
        compare: String,
    },
    CycleProfile,
    Compare(bool),
    Shutdown,
}

#[derive(Clone)]
pub struct DisplayState {
    pub display: Display,
    pub current: ColorValues,
}

pub struct AppState {
    pub displays: Vec<DisplayState>,
    pub active_profile: Option<String>,
    pub boost: bool,
    pub hotkey_ok: bool,
    pub config: Config,
    pub warnings: Vec<String>,
    pub night_kelvin: u32,
}

impl AppState {
    pub fn empty(config: Config) -> Self {
        Self {
            displays: Vec::new(),
            active_profile: None,
            boost: true,
            hotkey_ok: true,
            config,
            warnings: Vec::new(),
            night_kelvin: NEUTRAL_KELVIN,
        }
    }
}

pub struct Worker<B: ColorBackend, R: ResolutionOps, G: GammaOps> {
    backend: B,
    pub res: R,
    gamma: G,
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
    applied: u64,
    /// Set while re-pushing colors: bypasses the delta cache, which cannot see a reset
    /// done behind our back by the driver.
    force: bool,
    /// The compare hotkey is showing the driver defaults; do not overwrite them.
    comparing: bool,
    night_kelvin: u32,
    gamma_applied: BTreeMap<String, GammaCurve>,
}

impl<B: ColorBackend, R: ResolutionOps, G: GammaOps> Worker<B, R, G> {
    pub fn new(mut backend: B, res: R, mut gamma: G, mut config: Config) -> Result<Self, String> {
        let mut displays = backend.displays().map_err(|e| e.to_string())?;
        let mut current = BTreeMap::new();
        for display in &mut displays {
            let mut values = backend.get(&display.device).unwrap_or_default();
            if !config.desktop.colors.contains_key(&display.device) && !values.is_empty() {
                config
                    .desktop
                    .colors
                    .insert(display.device.clone(), values.clone());
            }
            if gamma.capture(&display.device) {
                for attr in GAMMA_ATTRS {
                    if let Some(range) = attr.gamma_range() {
                        display.caps.set_range(attr, range);
                        values.insert(attr, range.default);
                    }
                }
            }
            current.insert(display.device.clone(), values);
        }
        Ok(Self {
            backend,
            res,
            gamma,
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
            applied: 0,
            force: false,
            comparing: false,
            night_kelvin: NEUTRAL_KELVIN,
            gamma_applied: BTreeMap::new(),
        })
        .map(|mut worker| {
            worker.seed_missing_desktop();
            worker.apply_desktop();
            worker
        })
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// Returns whether the state visible to the UI may have changed.
    pub fn handle(&mut self, command: Command) -> bool {
        let focus_only = matches!(command, Command::Foreground(_));
        let before = self.visible_state();
        match command {
            Command::Foreground(fg) => self.on_foreground(&fg),
            Command::ToggleBoost => {
                self.boost = !self.boost;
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
            Command::SetFocusDelay(ms) => {
                self.config.focus_delay_ms = ms;
                self.dirty = true;
            }
            Command::SetNotifications(on) => {
                self.config.notifications = on;
                self.dirty = true;
            }
            Command::SetNight(night) => {
                self.config.night = night;
                self.dirty = true;
            }
            Command::NightKelvin(kelvin) => self.night_kelvin = kelvin,
            Command::ReplaceConfig(config) => {
                self.config = *config;
                self.seed_missing_desktop();
                self.reapply();
                self.dirty = true;
            }
            Command::HotkeyStatus(ok) => {
                self.hotkey_ok = ok;
            }
            Command::SetHotkeys {
                toggle,
                cycle,
                compare,
            } => {
                self.config.hotkey = toggle;
                self.config.cycle_hotkey = cycle;
                self.config.compare_hotkey = compare;
                self.dirty = true;
            }
            Command::CycleProfile => self.cycle_profile(),
            Command::Compare(on) => {
                self.comparing = on;
                if on {
                    self.apply_defaults();
                } else {
                    self.reapply();
                }
            }
            Command::Shutdown => {}
        }
        self.refresh_all_gamma();
        !focus_only || self.visible_state() != before
    }

    fn effective_kelvin(&self) -> u32 {
        let in_game = self.active.is_some() && self.boost;
        if in_game && self.config.night.pause_in_games {
            NEUTRAL_KELVIN
        } else {
            self.night_kelvin
        }
    }

    fn refresh_all_gamma(&mut self) {
        let devices: Vec<String> = self
            .displays
            .iter()
            .filter(|d| d.caps.supports(Attr::Midtones))
            .map(|d| d.device.clone())
            .collect();
        for device in devices {
            self.refresh_gamma(&device);
        }
    }

    fn refresh_gamma(&mut self, device: &str) {
        let values = self.current.get(device).cloned().unwrap_or_default();
        let curve = GammaCurve::from_values(&values, self.effective_kelvin());
        if self.gamma_applied.get(device) == Some(&curve) {
            return;
        }
        match self.gamma.apply(device, &curve) {
            Ok(()) => {
                self.gamma_applied.insert(device.to_string(), curve);
                self.applied += 1;
            }
            Err(e) => self.warn(e),
        }
    }

    fn apply_defaults(&mut self) {
        let displays = self.displays.clone();
        for display in displays {
            if self.config.affect_primary_only && !display.primary {
                continue;
            }
            let defaults: ColorValues = ALL_ATTRS
                .iter()
                .filter_map(|&attr| display.caps.range(attr).map(|range| (attr, range.default)))
                .collect();
            self.apply_values(&display.device, defaults);
        }
    }

    fn visible_state(&self) -> (Option<usize>, bool, usize, u64) {
        (self.active, self.boost, self.warnings.len(), self.applied)
    }

    fn seed_missing_desktop(&mut self) {
        for display in &self.displays {
            let Some(values) = self.current.get(&display.device) else {
                continue;
            };
            if values.is_empty() {
                continue;
            }
            let desktop = self
                .config
                .desktop
                .colors
                .entry(display.device.clone())
                .or_default();
            for (attr, value) in values {
                desktop.entry(*attr).or_insert(*value);
            }
        }
    }

    fn on_foreground(&mut self, fg: &Foreground) {
        match match_profile(&self.config.profiles, fg) {
            Some(index) => {
                let was_boost = self.boost;
                self.boost = true;
                if self.active != Some(index) || !was_boost {
                    crate::logging::log(&format!(
                        "perfil na frente: {} ({})",
                        self.config.profiles[index].name,
                        fg.exe.as_deref().unwrap_or("?")
                    ));
                    self.restore_resolutions();
                    self.active = Some(index);
                    self.active_device = fg.device.clone();
                    self.apply_profile(index);
                }
            }
            None => {
                if self.active.take().is_some() || !self.boost {
                    crate::logging::log(&format!(
                        "perfil na frente: nenhum ({})",
                        fg.exe.as_deref().unwrap_or("?")
                    ));
                    self.active_device = None;
                    self.restore_resolutions();
                    self.apply_desktop();
                }
            }
        }
    }

    fn apply_profile(&mut self, index: usize) {
        let profile = self.config.profiles[index].clone();
        if !self.config.never_change_resolution
            && let Some(mode) = profile.resolution
            && let Some(device) = self.active_device.clone().or_else(|| self.primary_device())
        {
            self.change_resolution(&device, mode);
        }
        self.apply_profile_colors(index);
    }

    fn apply_profile_colors(&mut self, index: usize) {
        let profile = self.config.profiles[index].clone();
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

    /// Re-pushes the colors that should be visible. Entering a game (or any display mode
    /// switch) can make the driver drop the levels on its own, and the delta cache cannot
    /// notice that; VibranceGUI compares with the driver on every event for the same reason.
    pub fn resync(&mut self) {
        if self.comparing {
            return;
        }
        self.force = true;
        match self.active {
            Some(index) if self.boost => self.apply_profile_colors(index),
            _ => self.apply_desktop(),
        }
        self.force = false;
    }

    fn apply_values(&mut self, device: &str, desired: ColorValues) {
        let current = self.current.get(device).cloned().unwrap_or_default();
        let mut delta = ColorValues::new();
        for (attr, value) in &desired {
            if self.force || current.get(attr) != Some(value) {
                delta.insert(*attr, *value);
            }
        }
        if delta.is_empty() {
            return;
        }
        let (gamma, driver): (ColorValues, ColorValues) =
            delta.into_iter().partition(|(attr, _)| attr.is_gamma());
        if !driver.is_empty() {
            match self.backend.set(device, &driver) {
                Ok(()) => {
                    self.current
                        .entry(device.to_string())
                        .or_default()
                        .extend(driver);
                    self.applied += 1;
                }
                Err(e) => self.warn(format!("{device}: {e}")),
            }
        }
        if !gamma.is_empty() {
            self.current
                .entry(device.to_string())
                .or_default()
                .extend(gamma);
            if self.force {
                self.gamma_applied.remove(device);
            }
            self.refresh_gamma(device);
        }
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
        self.gamma.restore_all();
        self.gamma_applied.clear();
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
            boost: self.boost,
            hotkey_ok: self.hotkey_ok,
            config: self.config.clone(),
            warnings: self.warnings.clone(),
            night_kelvin: self.effective_kelvin(),
        }
    }
}

/// Holds the latest focus change until it has been stable for the configured delay.
#[derive(Default)]
pub struct FocusDebounce {
    pending: Option<(Foreground, Instant)>,
}

impl FocusDebounce {
    pub fn push(&mut self, fg: Foreground, now: Instant, delay: Duration) -> Option<Foreground> {
        if delay.is_zero() {
            self.pending = None;
            return Some(fg);
        }
        self.pending = Some((fg, now + delay));
        None
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|(_, at)| *at)
    }

    /// Drops a pending change when something more recent already knows the answer.
    pub fn cancel(&mut self) {
        self.pending = None;
    }

    pub fn due(&mut self, now: Instant) -> Option<Foreground> {
        if self.deadline().is_some_and(|at| at <= now) {
            self.pending.take().map(|(fg, _)| fg)
        } else {
            None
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

    #[derive(Default)]
    struct MockGamma {
        supported: bool,
        applied: BTreeMap<String, GammaCurve>,
        restored: bool,
    }

    impl GammaOps for MockGamma {
        fn capture(&mut self, _device: &str) -> bool {
            self.supported
        }

        fn apply(&mut self, device: &str, curve: &GammaCurve) -> std::result::Result<(), String> {
            self.applied.insert(device.to_string(), *curve);
            Ok(())
        }

        fn restore_all(&mut self) {
            self.restored = true;
            self.applied.clear();
        }
    }

    const D1: &str = r"\\.\DISPLAY1";
    const D2: &str = r"\\.\DISPLAY2";

    fn display(device: &str, primary: bool) -> Display {
        let mut caps = crate::model::Caps::default();
        caps.set_range(
            Attr::Saturation,
            crate::model::Range {
                min: 0,
                max: 200,
                default: 100,
                step: 1,
            },
        );
        Display {
            device: device.into(),
            name: device.into(),
            primary,
            caps,
        }
    }

    type TestWorker = Worker<MockBackend, MockRes, MockGamma>;

    fn test_worker() -> TestWorker {
        test_worker_with_gamma(false)
    }

    fn test_worker_with_gamma(supported: bool) -> TestWorker {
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
        let gamma = MockGamma {
            supported,
            ..Default::default()
        };
        Worker::new(backend, MockRes::default(), gamma, config).unwrap()
    }

    fn test_worker_with_resolution() -> TestWorker {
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
        assert_eq!(w.active, Some(0));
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

    #[test]
    fn compare_shows_driver_defaults_then_restores_profile() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
        w.handle(Command::Compare(true));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
        w.handle(Command::Compare(false));
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 160);
        assert_eq!(w.state().active_profile.as_deref(), Some("CS2"));
    }

    #[test]
    fn compare_respects_primary_only() {
        let mut w = test_worker();
        w.config.affect_primary_only = true;
        w.config
            .desktop
            .colors
            .insert(D2.into(), ColorValues::from([(Attr::Saturation, 130)]));
        w.backend
            .values
            .insert(D2.into(), ColorValues::from([(Attr::Saturation, 130)]));
        w.current
            .insert(D2.into(), ColorValues::from([(Attr::Saturation, 130)]));
        w.handle(Command::Compare(true));
        assert_eq!(w.state().displays[1].current[&Attr::Saturation], 130);
    }

    fn set_desktop(w: &mut TestWorker, attr: Attr, value: i32) {
        w.handle(Command::SetColor {
            profile: ProfileRef::Desktop,
            device: D1.into(),
            attr,
            value,
        });
    }

    #[test]
    fn gamma_attrs_bypass_the_driver_backend() {
        let mut w = test_worker_with_gamma(true);
        set_desktop(&mut w, Attr::Shadows, 20);
        assert!(
            w.backend
                .sets
                .iter()
                .all(|(_, v)| !v.contains_key(&Attr::Shadows))
        );
        assert_eq!(w.gamma.applied[D1].shadows, 0.2);
        assert_eq!(w.state().displays[0].current[&Attr::Shadows], 20);
    }

    #[test]
    fn gamma_attrs_unavailable_without_gamma_ramp() {
        let mut w = test_worker();
        set_desktop(&mut w, Attr::Shadows, 20);
        assert!(w.gamma.applied.is_empty());
        assert!(!w.displays[0].caps.supports(Attr::Shadows));
    }

    #[test]
    fn profile_gamma_reverts_to_desktop_on_exit() {
        let mut w = test_worker_with_gamma(true);
        w.config.profiles[0]
            .colors
            .get_mut(D1)
            .unwrap()
            .insert(Attr::Midtones, 150);
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.gamma.applied[D1].midtones, 1.5);
        w.handle(Command::Foreground(fg(
            r"C:\Windows\explorer.exe",
            "explorer",
        )));
        assert_eq!(w.gamma.applied[D1].midtones, 1.0);
    }

    #[test]
    fn night_mode_pauses_while_a_game_profile_is_active() {
        let mut w = test_worker_with_gamma(true);
        w.handle(Command::NightKelvin(3400));
        assert_eq!(w.gamma.applied[D1].kelvin, 3400);
        assert_eq!(w.gamma.applied[D2].kelvin, 3400);
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        assert_eq!(w.gamma.applied[D1].kelvin, 6500);
        w.config.night.pause_in_games = false;
        w.handle(Command::NightKelvin(3400));
        assert_eq!(w.gamma.applied[D1].kelvin, 3400);
    }

    #[test]
    fn exit_restores_original_gamma_ramps() {
        let mut w = test_worker_with_gamma(true);
        w.handle(Command::NightKelvin(3400));
        w.restore_on_exit();
        assert!(w.gamma.restored);
        assert!(w.gamma.applied.is_empty());
    }

    #[test]
    fn focus_debounce_keeps_only_the_stable_window() {
        let mut debounce = FocusDebounce::default();
        let start = Instant::now();
        let delay = Duration::from_millis(300);
        assert!(
            debounce
                .push(fg(r"C:\discord.exe", "discord"), start, delay)
                .is_none()
        );
        let later = start + Duration::from_millis(100);
        assert!(
            debounce
                .push(fg(r"C:\games\cs2.exe", "cs2"), later, delay)
                .is_none()
        );
        assert!(debounce.due(start + Duration::from_millis(350)).is_none());
        let fired = debounce.due(later + delay).unwrap();
        assert_eq!(fired.exe.as_deref(), Some("cs2"));
        assert!(debounce.deadline().is_none());
    }

    #[test]
    fn resync_repushes_values_the_driver_reset() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        // Driver drops the level on its own; our cache still says 160.
        w.backend
            .values
            .insert(D1.into(), ColorValues::from([(Attr::Saturation, 100)]));
        w.resync();
        assert_eq!(w.backend.values[D1][&Attr::Saturation], 160);
    }

    #[test]
    fn resync_leaves_the_compare_preview_alone() {
        let mut w = test_worker();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        w.handle(Command::Compare(true));
        w.resync();
        assert_eq!(w.state().displays[0].current[&Attr::Saturation], 100);
    }

    #[test]
    fn resync_does_not_touch_the_resolution() {
        let mut w = test_worker_with_resolution();
        w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2")));
        let applied = w.res.applied.len();
        w.res
            .modes
            .insert(D1.into(), DisplayMode { width: 800, height: 600, refresh: 60 });
        w.resync();
        assert_eq!(w.res.applied.len(), applied);
    }

    #[test]
    fn focus_debounce_cancel_drops_the_pending_change() {
        let mut debounce = FocusDebounce::default();
        let now = Instant::now();
        debounce.push(
            fg(r"C:\discord.exe", "discord"),
            now,
            Duration::from_millis(300),
        );
        debounce.cancel();
        assert!(debounce.due(now + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn focus_debounce_zero_delay_is_immediate() {
        let mut debounce = FocusDebounce::default();
        let now = Instant::now();
        assert!(
            debounce
                .push(fg(r"C:\games\cs2.exe", "cs2"), now, Duration::ZERO)
                .is_some()
        );
        assert!(debounce.deadline().is_none());
    }

    #[test]
    fn focus_change_reports_only_visible_changes() {
        let mut w = test_worker();
        assert!(!w.handle(Command::Foreground(fg(
            r"C:\Windows\explorer.exe",
            "explorer"
        ))));
        assert!(w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2"))));
        assert!(!w.handle(Command::Foreground(fg(r"C:\games\cs2.exe", "cs2"))));
        assert!(w.handle(Command::Foreground(fg(
            r"C:\Windows\explorer.exe",
            "explorer"
        ))));
        assert!(w.handle(Command::SetAutostart(true)));
    }
}
