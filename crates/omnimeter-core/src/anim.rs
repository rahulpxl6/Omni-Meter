//! Log-scale rolling numbers and spring physics for taskbar and HUD gauges.

use crate::config::Heat;
use crate::heat;

pub const MAX_GROW: f32 = 1.28;

#[derive(Clone, Copy, Debug, Default)]
pub struct RowState {
    pub speed: f64,
    pub scale: f32,
    pub phase: f32,
    pub color: [f32; 3],
    pub heat: f32,
}

impl RowState {
    pub fn rgb(&self) -> [u8; 3] {
        [
            self.color[0].round() as u8,
            self.color[1].round() as u8,
            self.color[2].round() as u8,
        ]
    }
}

pub fn tier_ink(speed: f64, heat: &Heat, dark: bool, ink: [u8; 3]) -> ([u8; 3], f32) {
    match heat::text_color(speed, heat, dark) {
        Some(c) => (c, 1.0),
        None => (ink, 0.0),
    }
}

#[derive(Default)]
pub struct Track {
    pub row: RowState,
    pub target: f64,
    velocity: f32,
}

impl Track {
    pub fn snap(&mut self, target: f64, heat: &Heat, dark: bool, ink: [u8; 3]) {
        self.target = target;
        self.row.speed = target;
        self.row.scale = 1.0;
        self.velocity = 0.0;
        self.row.phase = 0.0;
        let (c, hot) = tier_ink(target, heat, dark, ink);
        self.row.color = [c[0] as f32, c[1] as f32, c[2] as f32];
        self.row.heat = hot;
    }

    pub fn retarget(&mut self, target: f64, heat: &Heat, dark: bool, ink: [u8; 3]) {
        if target.is_finite() && self.row.speed.is_finite() {
            self.target = target;
        } else {
            self.snap(target, heat, dark, ink);
        }
    }

    pub fn step(&mut self, dt: f32, heat: &Heat, dark: bool, ink: [u8; 3]) -> bool {
        if !self.target.is_finite() {
            return false;
        }
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        let dt = dt.clamp(0.001, 0.05);
        if !self.row.scale.is_finite() || !self.velocity.is_finite() {
            self.row.scale = 1.0;
            self.velocity = 0.0;
        }
        let x = self.row.speed.max(0.0).ln_1p();
        let goal_x = self.target.max(0.0).ln_1p();
        let next = x + (goal_x - x) * (1.0 - (-(dt as f64) / 0.22).exp());
        self.row.speed = if (goal_x - next).abs() < 0.003 {
            self.target
        } else {
            next.exp_m1()
        };

        let intensity = heat::intensity(self.row.speed, heat);
        let goal = 1.0 + (MAX_GROW - 1.0) * intensity;
        const STIFFNESS: f32 = 160.0;
        let damping = 2.0 * STIFFNESS.sqrt() * 0.55;
        let accel = STIFFNESS * (goal - self.row.scale) - damping * self.velocity;
        self.velocity += accel * dt;
        self.row.scale += self.velocity * dt;
        if (goal - self.row.scale).abs() < 0.0008 && self.velocity.abs() < 0.01 {
            self.row.scale = goal;
            self.velocity = 0.0;
        }
        if intensity > 0.02 {
            self.row.phase = (self.row.phase + dt * (0.6 + 1.9 * intensity)) % 10_000.0;
        }

        let (goal_color, goal_hot) = tier_ink(self.row.speed, heat, dark, ink);
        let k = 1.0 - (-dt / 0.12).exp();
        self.row.color = heat::lerp_rgb(self.row.color, goal_color, k);
        self.row.heat += (goal_hot - self.row.heat) * k;
        let fading = self
            .row
            .color
            .iter()
            .zip(goal_color)
            .any(|(a, b)| (a - b as f32).abs() > 0.5)
            || (self.row.heat - goal_hot).abs() > 0.004;
        if !fading {
            self.row.color = [
                goal_color[0] as f32,
                goal_color[1] as f32,
                goal_color[2] as f32,
            ];
            self.row.heat = goal_hot;
        }

        self.row.speed != self.target || self.velocity != 0.0 || fading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_eases_between_observations_and_snaps_on_data_loss_and_recovery() {
        let mut track = Track::default();
        let heat = Heat::default();
        let ink = [255; 3];
        track.snap(100.0, &heat, true, ink);
        track.retarget(10_000.0, &heat, true, ink);
        assert!(track.step(0.016, &heat, true, ink));
        assert!((100.0..10_000.0).contains(&track.row.speed));
        track.retarget(f64::NAN, &heat, true, ink);
        assert!(!track.step(0.016, &heat, true, ink));
        assert!(track.row.speed.is_nan());
        track.retarget(100.0, &heat, true, ink);
        assert_eq!(track.row.speed, 100.0);
    }
}
