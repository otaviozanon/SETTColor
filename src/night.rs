use crate::config::NightMode;
use crate::gamma::NEUTRAL_KELVIN;

const DAY: f64 = 1440.0;

/// Returns the color temperature for `minute` (minutes after local midnight) and whether a
/// transition is in progress.
pub fn kelvin_at(night: &NightMode, minute: f64) -> (u32, bool) {
    if !night.enabled || night.start == night.end {
        return (NEUTRAL_KELVIN, false);
    }
    let fade = if night.fast_transition {
        20.0 / 60.0
    } else {
        60.0
    };
    let start = f64::from(night.start);
    let span = since(start, f64::from(night.end));
    let into_night = since(start, minute);
    let bedtime = f64::from(night.bedtime_start);
    let has_bedtime = night.bedtime_enabled && since(start, bedtime) < span;
    let night_kelvin = f64::from(night.kelvin);
    let bedtime_kelvin = f64::from(night.bedtime_kelvin);

    if into_night < span {
        if has_bedtime && into_night >= since(start, bedtime) {
            let into_bedtime = since(bedtime, minute);
            if into_bedtime < fade {
                return blend(night_kelvin, bedtime_kelvin, into_bedtime / fade);
            }
            return (night.bedtime_kelvin, false);
        }
        if into_night < fade {
            return blend(f64::from(NEUTRAL_KELVIN), night_kelvin, into_night / fade);
        }
        return (night.kelvin, false);
    }

    let into_day = since(f64::from(night.end), minute);
    if into_day < fade {
        let from = if has_bedtime {
            bedtime_kelvin
        } else {
            night_kelvin
        };
        return blend(from, f64::from(NEUTRAL_KELVIN), into_day / fade);
    }
    (NEUTRAL_KELVIN, false)
}

fn since(from: f64, to: f64) -> f64 {
    (to - from).rem_euclid(DAY)
}

fn blend(from: f64, to: f64, t: f64) -> (u32, bool) {
    (
        (from + (to - from) * t.clamp(0.0, 1.0)).round() as u32,
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn night() -> NightMode {
        NightMode {
            enabled: true,
            ..NightMode::default()
        }
    }

    fn at(hour: u32, minute: u32) -> f64 {
        f64::from(hour * 60 + minute)
    }

    #[test]
    fn disabled_is_neutral() {
        assert_eq!(kelvin_at(&NightMode::default(), at(22, 0)), (6500, false));
    }

    #[test]
    fn day_and_night_levels() {
        assert_eq!(kelvin_at(&night(), at(12, 0)), (6500, false));
        assert_eq!(kelvin_at(&night(), at(22, 0)), (3400, false));
        assert_eq!(kelvin_at(&night(), at(3, 0)), (3400, false));
    }

    #[test]
    fn slow_transition_blends_over_an_hour() {
        assert_eq!(kelvin_at(&night(), at(19, 30)), (4950, true));
        assert_eq!(kelvin_at(&night(), at(7, 30)), (4950, true));
    }

    #[test]
    fn fast_transition_finishes_in_twenty_seconds() {
        let fast = NightMode {
            fast_transition: true,
            ..night()
        };
        assert_eq!(kelvin_at(&fast, at(19, 1)), (3400, false));
        assert!(kelvin_at(&fast, at(19, 0) + 10.0 / 60.0).1);
    }

    #[test]
    fn bedtime_goes_warmer_and_morning_starts_from_it() {
        let bedtime = NightMode {
            bedtime_enabled: true,
            ..night()
        };
        assert_eq!(kelvin_at(&bedtime, at(22, 0)), (3400, false));
        assert_eq!(kelvin_at(&bedtime, at(23, 30)), (3050, true));
        assert_eq!(kelvin_at(&bedtime, at(2, 0)), (2700, false));
        assert_eq!(kelvin_at(&bedtime, at(7, 30)), (4600, true));
    }
}
