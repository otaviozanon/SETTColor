use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Amd,
    Nvidia,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attr {
    Brightness,
    Contrast,
    Saturation,
    Hue,
    Shadows,
    Midtones,
    Highlights,
    Red,
    Green,
    Blue,
}

pub const DRIVER_ATTRS: [Attr; 4] = [
    Attr::Saturation,
    Attr::Brightness,
    Attr::Contrast,
    Attr::Hue,
];

pub const GAMMA_ATTRS: [Attr; 6] = [
    Attr::Shadows,
    Attr::Midtones,
    Attr::Highlights,
    Attr::Red,
    Attr::Green,
    Attr::Blue,
];

pub const ALL_ATTRS: [Attr; 10] = [
    Attr::Saturation,
    Attr::Brightness,
    Attr::Contrast,
    Attr::Hue,
    Attr::Shadows,
    Attr::Midtones,
    Attr::Highlights,
    Attr::Red,
    Attr::Green,
    Attr::Blue,
];

impl Attr {
    /// Attributes applied through the Windows gamma ramp instead of the GPU driver.
    pub fn is_gamma(self) -> bool {
        GAMMA_ATTRS.contains(&self)
    }

    pub fn gamma_range(self) -> Option<Range> {
        let (min, max, default) = match self {
            Self::Shadows => (-50, 50, 0),
            Self::Midtones => (50, 200, 100),
            Self::Highlights => (50, 150, 100),
            Self::Red | Self::Green | Self::Blue => (0, 100, 100),
            _ => return None,
        };
        Some(Range {
            min,
            max,
            default,
            step: 1,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub min: i32,
    pub max: i32,
    pub default: i32,
    pub step: i32,
}

impl Range {
    pub fn clamp(&self, value: i32) -> i32 {
        value.clamp(self.min, self.max)
    }

    pub fn span(&self) -> i32 {
        (self.max - self.min).max(1)
    }

    pub fn normalized(mut self) -> Self {
        if self.step <= 0 {
            self.step = 1;
        }
        if self.min > self.max {
            std::mem::swap(&mut self.min, &mut self.max);
        }
        self.default = self.default.clamp(self.min, self.max);
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Caps(BTreeMap<Attr, Range>);

impl Caps {
    pub fn range(&self, attr: Attr) -> Option<Range> {
        self.0.get(&attr).copied()
    }

    pub fn supports(&self, attr: Attr) -> bool {
        self.0.contains_key(&attr)
    }

    pub fn set_range(&mut self, attr: Attr, range: Range) {
        self.0.insert(attr, range.normalized());
    }

    pub fn has_driver_attrs(&self) -> bool {
        self.0.keys().any(|attr| !attr.is_gamma())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Display {
    pub device: String,
    pub name: String,
    pub primary: bool,
    pub caps: Caps,
}

pub type ColorValues = BTreeMap<Attr, i32>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconPosition {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Default,
    Competitive,
    Vivid,
    Cinema,
}

pub const ALL_PRESETS: [Preset; 4] = [
    Preset::Default,
    Preset::Competitive,
    Preset::Vivid,
    Preset::Cinema,
];

impl Preset {
    /// Levels where 100 is the driver default, 0 the minimum and 200 the maximum.
    pub fn levels(self) -> &'static [(Attr, i32)] {
        match self {
            Self::Default => &[
                (Attr::Saturation, 100),
                (Attr::Brightness, 100),
                (Attr::Contrast, 100),
                (Attr::Hue, 100),
                (Attr::Shadows, 100),
                (Attr::Midtones, 100),
                (Attr::Highlights, 100),
                (Attr::Red, 100),
                (Attr::Green, 100),
                (Attr::Blue, 100),
            ],
            Self::Competitive => &[
                (Attr::Saturation, 185),
                (Attr::Brightness, 110),
                (Attr::Contrast, 105),
            ],
            Self::Vivid => &[
                (Attr::Saturation, 140),
                (Attr::Brightness, 100),
                (Attr::Contrast, 100),
            ],
            Self::Cinema => &[
                (Attr::Saturation, 95),
                (Attr::Brightness, 95),
                (Attr::Contrast, 105),
            ],
        }
    }
}

impl Preset {
    /// Values for a display. Without driver brightness/contrast (Intel, Optimus), those levels
    /// fall back to the gamma curve: brightness lifts shadows, contrast scales highlights.
    pub fn values_for(self, caps: &Caps) -> Vec<(Attr, i32)> {
        let mut values = ColorValues::new();
        for &(attr, level) in self.levels() {
            let fallback = match attr {
                Attr::Brightness => Some(Attr::Shadows),
                Attr::Contrast => Some(Attr::Highlights),
                _ => None,
            };
            let target = if caps.supports(attr) {
                Some(attr)
            } else {
                fallback.filter(|&f| caps.supports(f))
            };
            if let Some(target) = target
                && let Some(range) = caps.range(target)
            {
                values
                    .entry(target)
                    .or_insert(level_to_value(level, &range));
            }
        }
        values.into_iter().collect()
    }
}

pub fn level_to_value(level: i32, range: &Range) -> i32 {
    let offset = (level - 100) as f64 / 100.0;
    let span = if offset >= 0.0 {
        range.max - range.default
    } else {
        range.default - range.min
    };
    range.clamp(range.default + (offset * span as f64).round() as i32)
}

pub fn to_fraction(value: i32, range: &Range) -> f32 {
    (range.clamp(value) - range.min) as f32 / range.span() as f32
}

pub fn percent(value: i32, range: &Range) -> i32 {
    (to_fraction(value, range) * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range() -> Range {
        Range {
            min: 0,
            max: 200,
            default: 100,
            step: 1,
        }
    }

    #[test]
    fn fraction_maps_endpoints() {
        assert_eq!(to_fraction(0, &range()), 0.0);
        assert_eq!(to_fraction(200, &range()), 1.0);
        assert_eq!(to_fraction(100, &range()), 0.5);
    }

    #[test]
    fn preset_levels_follow_driver_default() {
        let saturation = range();
        let brightness = Range {
            min: -100,
            max: 100,
            default: 0,
            step: 1,
        };
        let nvidia_dvc = Range {
            min: 0,
            max: 63,
            default: 0,
            step: 1,
        };
        assert_eq!(level_to_value(185, &saturation), 185);
        assert_eq!(level_to_value(110, &brightness), 10);
        assert_eq!(level_to_value(95, &brightness), -5);
        assert_eq!(level_to_value(100, &brightness), 0);
        assert_eq!(level_to_value(185, &nvidia_dvc), 54);
        assert_eq!(level_to_value(50, &nvidia_dvc), 0);
    }

    #[test]
    fn presets_fall_back_to_gamma_without_driver_controls() {
        let mut caps = Caps::default();
        for attr in GAMMA_ATTRS {
            caps.set_range(attr, attr.gamma_range().unwrap());
        }
        let values = Preset::Competitive.values_for(&caps);
        assert_eq!(values, [(Attr::Shadows, 5), (Attr::Highlights, 103)]);

        caps.set_range(Attr::Saturation, range());
        caps.set_range(
            Attr::Brightness,
            Range {
                min: -100,
                max: 100,
                default: 0,
                step: 1,
            },
        );
        let values = Preset::Competitive.values_for(&caps);
        assert!(values.contains(&(Attr::Saturation, 185)));
        assert!(values.contains(&(Attr::Brightness, 10)));
        assert!(values.contains(&(Attr::Highlights, 103)));
        assert!(!values.iter().any(|(attr, _)| *attr == Attr::Shadows));
    }

    #[test]
    fn percent_is_relative_to_range() {
        assert_eq!(percent(100, &range()), 50);
        assert_eq!(percent(0, &range()), 0);
    }
}
