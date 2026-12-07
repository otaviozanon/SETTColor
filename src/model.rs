use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Amd,
    Nvidia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Attr {
    Brightness,
    Contrast,
    Saturation,
    Hue,
}

pub const ALL_ATTRS: [Attr; 4] = [
    Attr::Saturation,
    Attr::Brightness,
    Attr::Contrast,
    Attr::Hue,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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

    pub fn supports(&self, attr: Attr) -> bool {
        self.range(attr).is_some()
    }

    pub fn set_range(&mut self, attr: Attr, range: Range) {
        let range = range.normalized();
        match attr {
            Attr::Brightness => self.brightness = Some(range),
            Attr::Contrast => self.contrast = Some(range),
            Attr::Saturation => self.saturation = Some(range),
            Attr::Hue => self.hue = Some(range),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    pub device: String,
    pub name: String,
    pub primary: bool,
    #[serde(default)]
    pub caps: Caps,
}

pub type ColorValues = BTreeMap<Attr, i32>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
}

pub fn to_fraction(value: i32, range: &Range) -> f32 {
    (range.clamp(value) - range.min) as f32 / range.span() as f32
}

#[allow(dead_code)]
pub fn from_fraction(fraction: f32, range: &Range) -> i32 {
    let raw = range.min as f32 + fraction.clamp(0.0, 1.0) * range.span() as f32;
    let snapped = (raw / range.step as f32).round() as i32 * range.step + range.min % range.step;
    range.clamp(snapped)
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
    fn from_fraction_snaps_and_clamps() {
        let r = Range {
            min: 0,
            max: 63,
            default: 0,
            step: 3,
        };
        assert_eq!(from_fraction(2.0, &r), 63);
        assert_eq!(from_fraction(-1.0, &r), 0);
        assert_eq!(from_fraction(0.5, &r), 33);
    }

    #[test]
    fn percent_is_relative_to_range() {
        assert_eq!(percent(100, &range()), 50);
        assert_eq!(percent(0, &range()), 0);
    }
}
