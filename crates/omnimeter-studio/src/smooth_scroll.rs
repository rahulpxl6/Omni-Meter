//! 120Hz Smooth Wheel Scroll Controller for GPUI ScrollHandles.
//!
//! Intercepts discrete wheel / trackpad `ScrollEvent`s via `cx.stop_propagation()`,
//! accumulates an exponential target offset in `[-max_offset.y, 0.0]`, and glides smoothly
//! frame-by-frame via `window.on_next_frame(...)`.

use gpui_kit::{point, px, Context, Entity, Render, ScrollEvent, ScrollHandle, Window};
use std::time::Instant;

pub struct SmoothScroll {
    pub handle: ScrollHandle,
    target_y: f32,
    animating: bool,
    last_frame: Instant,
}

impl SmoothScroll {
    pub fn new() -> Self {
        Self {
            handle: ScrollHandle::new(),
            target_y: 0.0,
            animating: false,
            last_frame: Instant::now(),
        }
    }

    /// Resets scroll offset immediately (used when switching between Studio pages).
    pub fn reset(&mut self) {
        self.restore_y(px(0.));
    }

    /// GPUI clamps the restored offset once the destination has been laid out.
    pub fn restore_y(&mut self, y: gpui_kit::Pixels) {
        self.target_y = f32::from(y);
        self.animating = false;
        self.handle.set_offset(point(px(0.), y));
    }

    /// Handles a mouse wheel / trackpad scroll event cleanly with damped momentum.
    pub fn on_wheel<V: Render + 'static>(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<V>,
        get_scroll: impl Fn(&mut V) -> &mut SmoothScroll + Copy + 'static,
    ) {
        let max_down = f32::from(self.handle.max_offset().y).max(0.0);
        if max_down <= 0.5 {
            return;
        }
        cx.stop_propagation();
        let delta_y = f32::from(event.delta.pixel_delta(window.line_height()).y);
        if delta_y.abs() < 0.01 {
            return;
        }

        // Re-sync target from actual offset if user previously dragged the scrollbar thumb.
        let cur_y = f32::from(self.handle.offset().y);
        if !self.animating {
            self.target_y = cur_y;
        }

        // Smooth wheel impulse (slightly responsive multiplier without overshooting small pages).
        let gain = if event.delta.precise() { 1.0 } else { 1.25 };
        self.target_y = (self.target_y + delta_y * gain).clamp(-max_down, 0.0);

        if !self.animating {
            self.animating = true;
            self.last_frame = Instant::now();
            let view = cx.entity().clone();
            Self::schedule_frame(view, window, get_scroll);
        }
        cx.notify();
    }

    /// Handles vertical wheel input for nested scrollable panels while always stopping
    /// propagation to ancestor page scroll containers (including at bounds or with reduced motion).
    pub fn on_wheel_locked<V: Render + 'static>(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<V>,
        animate: bool,
        get_scroll: impl Fn(&mut V) -> &mut SmoothScroll + Copy + 'static,
    ) {
        let delta_y = f32::from(event.delta.pixel_delta(window.line_height()).y);
        if delta_y.abs() < 0.01 {
            return;
        }
        cx.stop_propagation();
        let max_down = f32::from(self.handle.max_offset().y).max(0.0);
        if max_down <= 0.5 {
            return;
        }
        let cur_y = f32::from(self.handle.offset().y);
        if !animate {
            let next_y = (cur_y + delta_y).clamp(-max_down, 0.0);
            self.target_y = next_y;
            self.animating = false;
            self.handle.set_offset(point(px(0.), px(next_y)));
            cx.notify();
            return;
        }
        if !self.animating {
            self.target_y = cur_y;
        }
        let gain = if event.delta.precise() { 1.0 } else { 1.25 };
        self.target_y = (self.target_y + delta_y * gain).clamp(-max_down, 0.0);
        if !self.animating {
            self.animating = true;
            self.last_frame = Instant::now();
            let view = cx.entity().clone();
            Self::schedule_frame(view, window, get_scroll);
        }
        cx.notify();
    }

    fn schedule_frame<V: Render + 'static>(
        view: Entity<V>,
        window: &mut Window,
        get_scroll: impl Fn(&mut V) -> &mut SmoothScroll + Copy + 'static,
    ) {
        window.on_next_frame(move |window, cx| {
            let mut keep_going = false;
            view.update(cx, |this, cx| {
                let s = get_scroll(this);
                if !s.animating {
                    return;
                }
                let now = Instant::now();
                let dt = now
                    .duration_since(s.last_frame)
                    .as_secs_f32()
                    .clamp(0.001, 0.05);
                s.last_frame = now;

                let cur = s.handle.offset();
                let max_down = f32::from(s.handle.max_offset().y).max(0.0);
                s.target_y = s.target_y.clamp(-max_down, 0.0);
                let cur_y = f32::from(cur.y);
                let diff = s.target_y - cur_y;

                if diff.abs() <= 0.4 {
                    s.handle.set_offset(point(cur.x, px(s.target_y)));
                    s.animating = false;
                } else {
                    let k = 1.0 - (-dt / 0.052).exp();
                    s.handle.set_offset(point(cur.x, px(cur_y + diff * k)));
                    keep_going = true;
                }
                cx.notify();
            });
            if keep_going {
                Self::schedule_frame(view, window, get_scroll);
            }
        });
    }
}
