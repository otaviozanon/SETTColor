use crate::model::{Attr, ColorValues};

pub const NEUTRAL_KELVIN: u32 = 6500;

pub type Ramp = [[u16; 256]; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GammaCurve {
    pub shadows: f64,
    pub midtones: f64,
    pub highlights: f64,
    pub rgb: [f64; 3],
    pub kelvin: u32,
}

impl Default for GammaCurve {
    fn default() -> Self {
        Self {
            shadows: 0.0,
            midtones: 1.0,
            highlights: 1.0,
            rgb: [1.0; 3],
            kelvin: NEUTRAL_KELVIN,
        }
    }
}

impl GammaCurve {
    pub fn from_values(values: &ColorValues, kelvin: u32) -> Self {
        let level = |attr: Attr| {
            let default = attr.gamma_range().map_or(0, |range| range.default);
            f64::from(values.get(&attr).copied().unwrap_or(default)) / 100.0
        };
        Self {
            shadows: level(Attr::Shadows),
            midtones: level(Attr::Midtones).max(0.1),
            highlights: level(Attr::Highlights),
            rgb: [level(Attr::Red), level(Attr::Green), level(Attr::Blue)],
            kelvin,
        }
    }

    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
    }
}

pub fn identity() -> Ramp {
    let mut ramp = [[0u16; 256]; 3];
    for channel in &mut ramp {
        for (i, value) in channel.iter_mut().enumerate() {
            *value = (i * 257) as u16;
        }
    }
    ramp
}

/// Applies the curve on top of `base`, so an ICC calibration already loaded is preserved.
pub fn build(curve: &GammaCurve, base: &Ramp) -> Ramp {
    let temperature = kelvin_rgb(curve.kelvin);
    let mut ramp = [[0u16; 256]; 3];
    for (channel, out) in ramp.iter_mut().enumerate() {
        let gain = curve.rgb[channel] * temperature[channel];
        for (i, value) in out.iter_mut().enumerate() {
            let x = i as f64 / 255.0;
            let mut y = x + curve.shadows * (1.0 - x);
            y *= curve.highlights;
            y = y.clamp(0.0, 1.0).powf(1.0 / curve.midtones);
            y = (y * gain).clamp(0.0, 1.0);
            *value = sample(&base[channel], y);
        }
    }
    ramp
}

/// Moves `strength` (0..=1) of the way from `base` to `target`.
pub fn blend(base: &Ramp, target: &Ramp, strength: f64) -> Ramp {
    let mut ramp = *base;
    for (channel, out) in ramp.iter_mut().enumerate() {
        for (i, value) in out.iter_mut().enumerate() {
            let from = f64::from(base[channel][i]);
            let to = f64::from(target[channel][i]);
            *value = (from + (to - from) * strength).round() as u16;
        }
    }
    ramp
}

fn sample(channel: &[u16; 256], position: f64) -> u16 {
    let scaled = position * 255.0;
    let low = scaled.floor() as usize;
    let high = (low + 1).min(255);
    let fraction = scaled - low as f64;
    let value = f64::from(channel[low]) * (1.0 - fraction) + f64::from(channel[high]) * fraction;
    value.round() as u16
}

/// Black-body approximation (Tanner Helland), normalized so 6500K is neutral.
pub fn kelvin_rgb(kelvin: u32) -> [f64; 3] {
    let raw = raw_kelvin_rgb(kelvin);
    let neutral = raw_kelvin_rgb(NEUTRAL_KELVIN);
    [
        (raw[0] / neutral[0]).min(1.0),
        (raw[1] / neutral[1]).min(1.0),
        (raw[2] / neutral[2]).min(1.0),
    ]
}

fn raw_kelvin_rgb(kelvin: u32) -> [f64; 3] {
    let t = f64::from(kelvin.clamp(1000, 40000)) / 100.0;
    let red = if t <= 66.0 {
        255.0
    } else {
        329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2)
    };
    let green = if t <= 66.0 {
        99.470_802_586_1 * t.ln() - 161.119_568_166_1
    } else {
        288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2)
    };
    let blue = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
    };
    [red, green, blue].map(|c| c.clamp(0.0, 255.0) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_curve_keeps_base_ramp() {
        let base = identity();
        assert_eq!(build(&GammaCurve::default(), &base), base);
    }

    #[test]
    fn neutral_kelvin_is_white() {
        assert_eq!(kelvin_rgb(NEUTRAL_KELVIN), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn warm_kelvin_cuts_blue_more_than_red() {
        let [red, green, blue] = kelvin_rgb(3400);
        assert_eq!(red, 1.0);
        assert!(green < 1.0 && blue < green);
    }

    #[test]
    fn shadows_lift_blacks_and_channel_gain_scales() {
        let values = ColorValues::from([(Attr::Shadows, 20), (Attr::Red, 50)]);
        let ramp = build(
            &GammaCurve::from_values(&values, NEUTRAL_KELVIN),
            &identity(),
        );
        assert!(ramp[1][0] > 10_000);
        assert!(ramp[0][255] < 33_000);
        assert_eq!(ramp[2][255], 65_535);
    }
}
