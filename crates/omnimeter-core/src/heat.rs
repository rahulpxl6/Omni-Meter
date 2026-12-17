//! Unified heat & telemetry severity color scales.

use crate::config::Heat;

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Calm,
    Busy,
    Heavy,
    Extreme,
}

pub fn tier(bytes_per_sec: f64, h: &Heat) -> Tier {
    if !h.enabled || !bytes_per_sec.is_finite() || bytes_per_sec < h.busy {
        Tier::Calm
    } else if bytes_per_sec < h.heavy {
        Tier::Busy
    } else if bytes_per_sec < h.extreme {
        Tier::Heavy
    } else {
        Tier::Extreme
    }
}

pub struct Ramp {
    pub calm: Rgb,
    pub busy: Rgb,
    pub heavy: Rgb,
    pub extreme: Rgb,
}

pub const DARK: Ramp = Ramp {
    calm: [130, 144, 164],
    busy: [76, 194, 255],
    heavy: [255, 200, 61],
    extreme: [255, 107, 94],
};

pub const LIGHT: Ramp = Ramp {
    calm: [120, 134, 152],
    busy: [0, 103, 192],
    heavy: [166, 99, 0],
    extreme: [196, 43, 28],
};

pub fn ramp(dark: bool) -> &'static Ramp {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn text_color(bytes_per_sec: f64, h: &Heat, dark: bool) -> Option<Rgb> {
    let r = ramp(dark);
    match tier(bytes_per_sec, h) {
        Tier::Calm => None,
        Tier::Busy => Some(r.busy),
        Tier::Heavy => Some(r.heavy),
        Tier::Extreme => Some(r.extreme),
    }
}

pub fn intensity(bytes_per_sec: f64, h: &Heat) -> f32 {
    if !bytes_per_sec.is_finite()
        || !h.busy.is_finite()
        || !h.extreme.is_finite()
        || h.busy <= 0.0
        || h.extreme <= h.busy
        || bytes_per_sec <= h.busy
    {
        return 0.0;
    }
    ((bytes_per_sec / h.busy).ln() / (h.extreme / h.busy).ln()).clamp(0.0, 1.0) as f32
}

pub fn speed_color(bytes_per_sec: f64, h: &Heat, dark: bool) -> Rgb {
    let r = ramp(dark);
    if !h.enabled {
        return r.busy;
    }
    match tier(bytes_per_sec, h) {
        Tier::Calm => r.calm,
        Tier::Busy => r.busy,
        Tier::Heavy => r.heavy,
        Tier::Extreme => r.extreme,
    }
}

pub fn pct_color(pct: f32, dark: bool) -> Rgb {
    let r = ramp(dark);
    if pct >= 90.0 {
        r.extreme
    } else if pct >= 70.0 {
        r.heavy
    } else if pct >= 35.0 {
        r.busy
    } else {
        r.calm
    }
}

pub fn temp_color(c: f32, dark: bool) -> Rgb {
    let r = ramp(dark);
    if c >= 85.0 {
        r.extreme
    } else if c >= 72.0 {
        r.heavy
    } else if c >= 55.0 {
        r.busy
    } else {
        r.calm
    }
}

pub fn ping_color(ms: f32, dark: bool) -> Rgb {
    let r = ramp(dark);
    if ms >= 120.0 {
        r.extreme
    } else if ms >= 60.0 {
        r.heavy
    } else if ms >= 25.0 {
        r.busy
    } else {
        r.calm
    }
}

pub fn share_color(t: f64, dark: bool) -> Rgb {
    let r = ramp(dark);
    if !t.is_finite() || t < 0.15 {
        r.calm
    } else if t < 0.5 {
        r.busy
    } else if t < 0.8 {
        r.heavy
    } else {
        r.extreme
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Normal,
    Warning,
    Critical,
}

/// Evaluates warning/critical severity against configurable thresholds.
pub fn severity(value: f32, warn: f32, crit: f32) -> Severity {
    if !value.is_finite() {
        return Severity::Normal;
    }
    if value >= crit {
        Severity::Critical
    } else if value >= warn {
        Severity::Warning
    } else {
        Severity::Normal
    }
}

pub fn severity_color(sev: Severity, default: Rgb, dark: bool) -> Rgb {
    let r = ramp(dark);
    match sev {
        Severity::Normal => default,
        Severity::Warning => r.heavy,
        Severity::Critical => r.extreme,
    }
}

pub fn lerp_rgb(a: [f32; 3], b: Rgb, t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] as f32 - a[0]) * t,
        a[1] + (b[1] as f32 - a[1]) * t,
        a[2] + (b[2] as f32 - a[2]) * t,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_inputs_stay_calm_instead_of_extreme() {
        let heat = Heat::default();
        assert_eq!(tier(f64::NAN, &heat), Tier::Calm);
        assert_eq!(tier(f64::INFINITY, &heat), Tier::Calm);
        assert_eq!(text_color(f64::NAN, &heat, true), None);
        assert_eq!(share_color(f64::NAN, true), ramp(true).calm);
    }
}
