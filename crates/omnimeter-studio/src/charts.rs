//! Custom high-precision telemetry charts built on `gpui_kit::component::plot`
//! and `PathBuilder` canvases.
//!
//! Solves `gpui_base::plot::shape::Area`'s hardcoded 1px stroke by layering a
//! smooth vertical gradient `Area` fill beneath a `Line` with explicit
//! stroke widths (2.25px primary / 1.85px secondary), and adds a stacked
//! Coral/Indigo `HistoryTrafficChart` plus Catmull-Rom `SparklineCurve`
//! canvases for the Pill Designer preview and Diagnostics latency chart.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::plot::label::{measure_text_width, Text, TEXT_GAP, TEXT_SIZE};
use gpui_kit::component::plot::scale::{Scale, ScaleBand, ScaleLinear, ScalePoint};
use gpui_kit::component::plot::shape::{Bar, BarAlignment};
use gpui_kit::component::plot::tooltip::{CrossLine, Dot, PlotHover, Tooltip, TooltipState};
use gpui_kit::component::plot::{
    axis_gutter, AxisText, Grid, Plot, PlotAxis, PlotElement, PlotLabel,
};
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;

/// Builds a Fritsch–Carlson monotone cubic Bezier path through `pts`, clamping control
/// points inside `[min_y, max_y]` so flat baselines transitioning into sharp telemetry
/// spikes never overshoot below the zero baseline or above chart bounds.
fn build_monotone_curve(pts: &[Point<Pixels>], min_y: f32, max_y: f32, builder: &mut PathBuilder) {
    let n = pts.len();
    if n == 0 {
        return;
    }
    builder.move_to(pts[0]);
    if n == 1 {
        return;
    }
    if n == 2 {
        builder.line_to(pts[1]);
        return;
    }

    let mut d = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let dx = pts[i + 1].x.as_f32() - pts[i].x.as_f32();
        let dy = pts[i + 1].y.as_f32() - pts[i].y.as_f32();
        d.push(if dx.abs() > 1e-4 { dy / dx } else { 0.0 });
    }

    let mut m = vec![0.0_f32; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        if d[i - 1] * d[i] > 0.0 {
            m[i] = 2.0 * d[i - 1] * d[i] / (d[i - 1] + d[i]);
        }
    }

    for i in 0..n - 1 {
        let di = d[i];
        if di.abs() < 1e-6 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let a = m[i] / di;
            let b = m[i + 1] / di;
            let s = a * a + b * b;
            if s > 9.0 {
                let tau = 3.0 / s.sqrt();
                m[i] = tau * a * di;
                m[i + 1] = tau * b * di;
            }
        }
    }

    for i in 0..n - 1 {
        let x0 = pts[i].x.as_f32();
        let y0 = pts[i].y.as_f32();
        let x1 = pts[i + 1].x.as_f32();
        let y1 = pts[i + 1].y.as_f32();
        let dx3 = (x1 - x0) / 3.0;
        let c1y = (y0 + m[i] * dx3).clamp(min_y, max_y);
        let c2y = (y1 - m[i + 1] * dx3).clamp(min_y, max_y);
        builder.cubic_bezier_to(
            pts[i + 1],
            point(px(x0 + dx3), px(c1y)),
            point(px(x1 - dx3), px(c2y)),
        );
    }
}

const HOVER_DOT_SIZE: Pixels = px(8.0);
const HOVER_HALO_SIZE: Pixels = px(20.0);
const MIN_VALUE_AXIS_GAP: f32 = 36.0;

#[inline]
fn chart_axis_gap() -> f32 {
    axis_gutter(px(TEXT_SIZE))
}

/// Constrains cursor passed to `plot::tooltip::Tooltip` so tooltips flip cleanly
/// and never overflow near narrow edges or short chart heights.
pub fn constrained_tooltip_cursor(
    cursor: Point<Pixels>,
    within: Size<Pixels>,
    est_w: f32,
    est_h: f32,
    gap: f32,
) -> Point<Pixels> {
    let w = within.width.as_f32().max(1.0);
    let h = within.height.as_f32().max(1.0);
    let margin = 4.0_f32;
    let cx = cursor.x.as_f32();
    let cy = cursor.y.as_f32();
    let x = if cx < w * 0.5 {
        let max_cx = (w - margin - est_w - gap).max(margin);
        cx.clamp(margin, max_cx)
    } else {
        let min_cx = (est_w + gap + margin).min(w - margin);
        cx.clamp(min_cx, w - margin)
    };
    let y = if cy < h * 0.5 {
        let max_cy = (h - margin - est_h - gap).max(margin);
        cy.clamp(margin, max_cy)
    } else {
        let min_cy = (est_h + gap + margin).min(h - margin);
        cy.clamp(min_cy, h - margin)
    };
    point(px(x), px(y))
}

#[derive(Clone)]
pub struct ChartSeries<T: 'static> {
    pub name: SharedString,
    pub stroke: Hsla,
    pub stroke_width: f32,
    pub fill_top_alpha: f32,
    pub fill_bottom_alpha: f32,
    pub y: Rc<dyn Fn(&T) -> f64>,
}

impl<T: 'static> ChartSeries<T> {
    pub fn new(
        name: impl Into<SharedString>,
        stroke: Hsla,
        stroke_width: f32,
        y: impl Fn(&T) -> f64 + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            stroke,
            stroke_width,
            fill_top_alpha: 0.26,
            fill_bottom_alpha: 0.01,
            y: Rc::new(y),
        }
    }

    pub fn fill_alpha(mut self, top: f32, bottom: f32) -> Self {
        self.fill_top_alpha = top;
        self.fill_bottom_alpha = bottom;
        self
    }
}

type TooltipValueFn<T> = Rc<dyn Fn(&T, usize, f64) -> SharedString>;
type PartialCoverageFn<T> = Rc<dyn Fn(&T) -> Option<String>>;
type ChartLayoutOut = Rc<(std::cell::Cell<Bounds<Pixels>>, std::cell::Cell<f32>)>;
type PointChartScales = (ScalePoint<usize>, ScaleLinear<f64>, (f64, f64, f32, f32));
type BandChartScales = (ScaleBand<usize>, ScaleLinear<f64>, (f64, f64, f32, f32));

/// Multi-series smooth telemetry area + thick stroke chart with responsive gutter,
/// dashed grid, reference lines, and interactive crosshair tooltip.
pub struct TelemetryAreaChart<T: 'static> {
    interactive: bool,
    id: ElementId,
    data: Vec<T>,
    x: Rc<dyn Fn(&T) -> SharedString>,
    series: Vec<ChartSeries<T>>,
    y_domain: Option<(f64, f64)>,
    min_y_ceil: f64,
    y_tick_count: usize,
    y_tick_format: Rc<dyn Fn(f64) -> SharedString>,
    tooltip_value: Option<TooltipValueFn<T>>,
    x_tick_count: Option<usize>,
    reference_lines: Vec<f64>,
    min_y_label_gap: f32,
    y_label_gap: f32,
    pinned_index: Option<usize>,
    focused_index: Option<usize>,
    crosshair_index: Option<usize>,
    selection_range: Option<(usize, usize)>,
    bounds_out: Option<ChartLayoutOut>,
}

impl<T: 'static> TelemetryAreaChart<T> {
    pub fn new<I>(
        id: impl Into<ElementId>,
        data: I,
        x: impl Fn(&T) -> SharedString + 'static,
    ) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        Self {
            interactive: true,
            id: id.into(),
            data: data.into_iter().collect(),
            x: Rc::new(x),
            series: Vec::new(),
            y_domain: None,
            min_y_ceil: 1.0,
            y_tick_count: 5,
            y_tick_format: Rc::new(|v| {
                if (v - v.round()).abs() < 0.05 {
                    format!("{:.0}", v).into()
                } else {
                    format!("{:.1}", v).into()
                }
            }),
            tooltip_value: None,
            x_tick_count: Some(5),
            reference_lines: Vec::new(),
            min_y_label_gap: MIN_VALUE_AXIS_GAP,
            y_label_gap: MIN_VALUE_AXIS_GAP,
            pinned_index: None,
            focused_index: None,
            crosshair_index: None,
            selection_range: None,
            bounds_out: None,
        }
    }

    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    pub fn pinned_index(mut self, idx: Option<usize>) -> Self {
        self.pinned_index = idx;
        self
    }

    pub fn focused_index(mut self, idx: Option<usize>) -> Self {
        self.focused_index = idx;
        self
    }

    pub fn crosshair_index(mut self, idx: Option<usize>) -> Self {
        self.crosshair_index = idx;
        self
    }

    pub fn selection_range(mut self, range: Option<(usize, usize)>) -> Self {
        self.selection_range = range;
        self
    }

    pub fn track_layout(mut self, out: ChartLayoutOut) -> Self {
        self.bounds_out = Some(out);
        self
    }

    pub fn series(mut self, series: ChartSeries<T>) -> Self {
        self.series.push(series);
        self
    }

    pub fn y_domain(mut self, min: f64, max: f64) -> Self {
        self.y_domain = Some((min, max));
        self
    }

    pub fn min_y_ceil(mut self, ceil: f64) -> Self {
        self.min_y_ceil = ceil.max(0.01);
        self
    }

    pub fn y_tick_count(mut self, count: usize) -> Self {
        self.y_tick_count = count.max(2);
        self
    }

    pub fn y_tick_format<S: Into<SharedString> + 'static>(
        mut self,
        f: impl Fn(f64) -> S + 'static,
    ) -> Self {
        self.y_tick_format = Rc::new(move |v| f(v).into());
        self
    }

    pub fn tooltip_value<S: Into<SharedString> + 'static>(
        mut self,
        f: impl Fn(&T, usize, f64) -> S + 'static,
    ) -> Self {
        self.tooltip_value = Some(Rc::new(move |d, ix, v| f(d, ix, v).into()));
        self
    }

    pub fn x_tick_count(mut self, count: usize) -> Self {
        self.x_tick_count = Some(count.max(2));
        self
    }

    pub fn reference_lines(mut self, vals: Vec<f64>) -> Self {
        self.reference_lines = vals;
        self
    }

    pub fn min_y_label_gap(mut self, gap: f32) -> Self {
        self.min_y_label_gap = gap.max(MIN_VALUE_AXIS_GAP);
        self.y_label_gap = self.y_label_gap.max(self.min_y_label_gap);
        self
    }

    fn value_bounds(&self) -> (f64, f64) {
        if let Some((lo, hi)) = self.y_domain {
            if (hi - lo).abs() > 1e-9 {
                return (lo, hi);
            }
            return (lo, lo + self.min_y_ceil);
        }
        let mut hi = 0.0_f64;
        for d in &self.data {
            for s in &self.series {
                let v = (s.y)(d);
                if v.is_finite() {
                    hi = hi.max(v);
                }
            }
        }
        let top = (hi * 1.12).max(self.min_y_ceil);
        (0.0, top)
    }

    fn scales(&self, bounds: Bounds<Pixels>) -> Option<PointChartScales> {
        if self.data.is_empty() || self.series.is_empty() {
            return None;
        }
        let w = bounds.size.width.as_f32() - self.y_label_gap;
        let h = bounds.size.height.as_f32() - chart_axis_gap();
        if w < 12.0 || h < 12.0 {
            return None;
        }

        let x_scale = ScalePoint::new(0..self.data.len(), [self.y_label_gap, self.y_label_gap + w]);

        let (lo, hi) = self.value_bounds();
        let top_pad = 8.0_f32.min(h * 0.12);
        let bottom_pad = 1.0_f32;
        let y_scale = ScaleLinear::new([lo, hi], [h - bottom_pad, top_pad]);

        Some((x_scale, y_scale, (lo, hi, top_pad, h - bottom_pad)))
    }

    fn y_ticks(&self, extent: (f64, f64, f32, f32)) -> Vec<(f64, f32)> {
        let (lo, hi, top, bottom) = extent;
        let n = self.y_tick_count.max(2);
        if (hi - lo).abs() < 1e-9 {
            return vec![(lo, bottom)];
        }
        (0..n)
            .map(|i| {
                let frac = 1.0 - (i as f64 / (n - 1) as f64);
                let val = lo + (hi - lo) * frac;
                let y = bottom - frac as f32 * (bottom - top);
                (val, y)
            })
            .collect()
    }

    fn position_of(val: f64, (lo, hi, top, bottom): (f64, f64, f32, f32)) -> Option<f32> {
        if !val.is_finite() || (hi - lo).abs() < 1e-9 {
            return None;
        }
        Some(bottom - ((val - lo) / (hi - lo)) as f32 * (bottom - top))
    }
}

impl<T: 'static> IntoElement for TelemetryAreaChart<T> {
    type Element = PlotElement<Self>;

    fn into_element(self) -> Self::Element {
        PlotElement::new(self)
    }
}

impl<T: 'static> Plot for TelemetryAreaChart<T> {
    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn prepaint(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut App,
    ) -> Vec<AnyElement> {
        let h = (bounds.size.height.as_f32() - chart_axis_gap()).max(16.0);
        let top_pad = 8.0_f32.min(h * 0.12);
        let (lo, hi) = self.value_bounds();
        let extent = (lo, hi, top_pad, h - 1.0);
        let mut max_w = self.min_y_label_gap.max(MIN_VALUE_AXIS_GAP);
        for (val, _) in self.y_ticks(extent) {
            let txt = (self.y_tick_format)(val);
            let tw = measure_text_width(&txt, px(TEXT_SIZE), window) + TEXT_GAP * 3.0;
            max_w = max_w.max(tw);
        }
        self.y_label_gap = max_w;
        if let Some(out) = &self.bounds_out {
            out.0.set(bounds);
            out.1.set(max_w);
        }
        vec![]
    }

    fn hover(&mut self, _hover: Option<&PlotHover>, _window: &mut Window, _cx: &mut App) {}

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some((x_scale, y_scale, extent)) = self.scales(bounds) else {
            return;
        };

        let left = self.y_label_gap;
        let height = bounds.size.height.as_f32() - chart_axis_gap();
        let plot_bounds = Bounds {
            origin: bounds.origin + point(px(left), px(0.0)),
            size: Size::new(bounds.size.width - px(left), px(height)),
        };

        // Horizontal gridlines aligned with domain tick values (excluding bottom baseline)
        let ticks = self.y_ticks(extent);
        let grid_ys: Vec<f32> = ticks
            .iter()
            .take(ticks.len().saturating_sub(1))
            .map(|&(_, y)| y)
            .collect();
        Grid::new()
            .y(grid_ys)
            .stroke(cx.theme().chart_grid)
            .dash_array(&[px(3.0), px(3.0)])
            .paint(&plot_bounds, window);

        // Optional reference lines (e.g. 50% / 100%)
        let ref_rows: Vec<f32> = self
            .reference_lines
            .iter()
            .filter_map(|v| Self::position_of(*v, extent))
            .filter(|y| (2.0..=height - 2.0).contains(y))
            .collect();
        if !ref_rows.is_empty() {
            Grid::new()
                .y(ref_rows)
                .stroke(cx.theme().muted_foreground.opacity(0.28))
                .dash_array(&[px(4.0), px(3.0)])
                .paint(&plot_bounds, window);
        }

        // X axis labels aligned inside plot bounds
        let mut x_labels = Vec::new();
        let n = self.data.len();
        let target_ticks = self.x_tick_count.unwrap_or(5).min(n.max(1));
        if n > 0 {
            let color = cx.theme().muted_foreground;
            if n == 1 {
                if let Some(tx) = x_scale.tick_at(0) {
                    x_labels.push(
                        AxisText::new((self.x)(&self.data[0]), tx - left, color)
                            .align(TextAlign::Left),
                    );
                }
            } else {
                for k in 0..target_ticks {
                    let ix = (k as f32 * (n - 1) as f32 / (target_ticks - 1).max(1) as f32).round()
                        as usize;
                    if let Some(tx) = x_scale.tick_at(ix) {
                        let align = if ix == 0 {
                            TextAlign::Left
                        } else if ix >= n - 1 {
                            TextAlign::Right
                        } else {
                            TextAlign::Center
                        };
                        x_labels.push(
                            AxisText::new((self.x)(&self.data[ix]), tx - left, color).align(align),
                        );
                    }
                }
            }
        }

        let axis_bounds = Bounds {
            origin: bounds.origin + point(px(left), px(0.0)),
            size: Size::new(bounds.size.width - px(left), bounds.size.height),
        };
        PlotAxis::new()
            .stroke(cx.theme().border.opacity(0.8))
            .x(height)
            .x_label(x_labels)
            .paint(&axis_bounds, window, cx);

        // Clip plotted series cleanly inside the plot region
        let mask = ContentMask {
            bounds: Bounds::from_corners(
                bounds.origin + point(px(left - 2.0), px(-2.0)),
                gpui_kit::point(bounds.right() + px(2.0), bounds.top() + px(height + 2.0)),
            ),
        };

        let series_refs = &self.series;
        let data_ref = &self.data;
        let (_, _, top_pad, bottom_pad) = extent;
        let min_y_px = bounds.top().as_f32() + top_pad - 1.0;
        let max_y_px = bounds.top().as_f32() + bottom_pad;
        let base_y_px = bounds.top().as_f32() + height;

        let mut segments = Vec::new();
        for series in series_refs {
            let mut segment = Vec::new();
            for (i, d) in data_ref.iter().enumerate() {
                let value = (series.y)(d);
                let screen = x_scale.tick_at(i).zip(y_scale.tick(&value));
                if let Some((x, y)) = screen.filter(|(_, y)| value.is_finite() && y.is_finite()) {
                    segment.push(bounds.origin + point(px(x), px(y)));
                } else if !segment.is_empty() {
                    segments.push((series, std::mem::take(&mut segment)));
                }
            }
            if !segment.is_empty() {
                segments.push((series, segment));
            }
        }

        window.with_content_mask(Some(mask), |window| {
            // Paint hatched "No Agent Data / Offline" spans wherever every series in a contiguous slice is non-finite.
            if n >= 2 {
                let mut span_start: Option<usize> = None;
                for (i, is_gap) in data_ref
                    .iter()
                    .map(|d| series_refs.iter().all(|s| !(s.y)(d).is_finite()))
                    .chain(std::iter::once(false))
                    .enumerate()
                {
                    if is_gap {
                        if span_start.is_none() {
                            span_start = Some(i);
                        }
                    } else if let Some(s_ix) = span_start.take() {
                        let e_ix = i - 1;
                        if let (Some(x0), Some(x1)) = (x_scale.tick_at(s_ix), x_scale.tick_at(e_ix))
                        {
                            let gx0 = bounds.left() + px(x0.min(x1));
                            let gw = (x1 - x0).abs().max(4.0);
                            let gy0 = px(min_y_px);
                            let gh = px((base_y_px - min_y_px).max(1.0));
                            window.paint_quad(fill(
                                Bounds::new(point(gx0, gy0), size(px(gw), gh)),
                                cx.theme().muted.opacity(0.26),
                            ));
                            let mut hatch = PathBuilder::stroke(px(1.0));
                            let mut hx = x0.min(x1) - (base_y_px - min_y_px);
                            let x_end = x0.max(x1) + 4.0;
                            while hx < x_end {
                                hatch.move_to(point(bounds.left() + px(hx), px(base_y_px)));
                                hatch.line_to(point(
                                    bounds.left() + px(hx + (base_y_px - min_y_px)),
                                    px(min_y_px),
                                ));
                                hx += 10.0;
                            }
                            if let Ok(hp) = hatch.build() {
                                window.paint_path(hp, cx.theme().muted_foreground.opacity(0.11));
                            }
                        }
                    }
                }
            }

            // Paint translucent gradient fills back-to-front (secondary first so primary sits crisp on top)
            for (s, pts) in segments.iter().rev() {
                if pts.len() < 2 {
                    continue;
                }
                let mut area_builder = PathBuilder::fill();
                build_monotone_curve(pts, min_y_px, max_y_px, &mut area_builder);
                area_builder.line_to(point(pts[pts.len() - 1].x, px(base_y_px)));
                area_builder.line_to(point(pts[0].x, px(base_y_px)));
                area_builder.close();
                if let Ok(path) = area_builder.build() {
                    let fill = linear_gradient(
                        0.0,
                        linear_color_stop(s.stroke.opacity(s.fill_bottom_alpha), 0.0),
                        linear_color_stop(s.stroke.opacity(s.fill_top_alpha), 1.0),
                    );
                    window.paint_path(path, fill);
                }
            }

            // Paint thick crisp monotone Bezier strokes on top
            for (s, pts) in segments.iter().rev() {
                if pts.len() == 1 {
                    window.paint_quad(fill(
                        Bounds::new(pts[0] - point(px(1.5), px(1.5)), size(px(3.), px(3.))),
                        s.stroke,
                    ));
                    continue;
                }
                let mut stroke_builder = PathBuilder::stroke(px(s.stroke_width));
                build_monotone_curve(pts, min_y_px, max_y_px, &mut stroke_builder);
                if let Ok(path) = stroke_builder.build() {
                    window.paint_path(path, s.stroke);
                }
            }

            // Paint active drag-scrub selection band if dragging across points
            if let Some((a, b)) = self.selection_range {
                let lo = a.min(b);
                let hi = a.max(b);
                if hi > lo && hi < data_ref.len() {
                    if let (Some(xa), Some(xb)) = (x_scale.tick_at(lo), x_scale.tick_at(hi)) {
                        let x0 = bounds.left() + px(xa.min(xb));
                        let w = (xb - xa).abs().max(2.0);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(x0, px(min_y_px)),
                                size(px(w), px((base_y_px - min_y_px).max(1.0))),
                            ),
                            cx.theme().primary.opacity(0.14),
                        ));
                        for edge_x in [x0, x0 + px(w)] {
                            let mut eb = PathBuilder::stroke(px(1.0));
                            eb.move_to(point(edge_x, px(min_y_px)));
                            eb.line_to(point(edge_x, px(base_y_px)));
                            if let Ok(ep) = eb.build() {
                                window.paint_path(ep, cx.theme().primary.opacity(0.55));
                            }
                        }
                    }
                }
            }

            // Paint keyboard focus hairline + halo
            if let Some(focus_ix) = self.focused_index.filter(|&i| i < data_ref.len()) {
                if let Some(tx) = x_scale.tick_at(focus_ix) {
                    let fx = bounds.left() + px(tx);
                    if self.pinned_index != Some(focus_ix) {
                        let mut line_b = PathBuilder::stroke(px(1.5));
                        line_b.move_to(point(fx, px(min_y_px)));
                        line_b.line_to(point(fx, px(base_y_px)));
                        if let Ok(p) = line_b.build() {
                            window.paint_path(p, cx.theme().ring.opacity(0.85));
                        }
                    }
                    let d = &data_ref[focus_ix];
                    for s in series_refs {
                        let v = (s.y)(d);
                        if v.is_finite() {
                            if let Some(py) = y_scale.tick(&v) {
                                let center = bounds.origin + point(px(tx), px(py));
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            center - point(px(5.0), px(5.0)),
                                            size(px(10.0), px(10.0)),
                                        ),
                                        gpui_kit::transparent_black(),
                                    )
                                    .border_widths(Edges::all(px(1.5)))
                                    .border_color(cx.theme().ring)
                                    .corner_radii(Corners::all(px(5.0))),
                                );
                            }
                        }
                    }
                }
            }

            // Paint synchronized hover crosshair hairline + dots
            if let Some(cx_ix) = self
                .crosshair_index
                .filter(|&i| i < data_ref.len() && self.pinned_index != Some(i))
            {
                if let Some(tx) = x_scale.tick_at(cx_ix) {
                    let ch_x = bounds.left() + px(tx);
                    let mut line_b = PathBuilder::stroke(px(1.0));
                    line_b.move_to(point(ch_x, px(min_y_px)));
                    line_b.line_to(point(ch_x, px(base_y_px)));
                    if let Ok(p) = line_b.build() {
                        window.paint_path(p, cx.theme().muted_foreground.opacity(0.45));
                    }
                    let d = &data_ref[cx_ix];
                    for s in series_refs {
                        let v = (s.y)(d);
                        if v.is_finite() {
                            if let Some(py) = y_scale.tick(&v) {
                                let center = bounds.origin + point(px(tx), px(py));
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            center - point(px(3.2), px(3.2)),
                                            size(px(6.4), px(6.4)),
                                        ),
                                        s.stroke.opacity(0.85),
                                    )
                                    .corner_radii(Corners::all(px(3.2))),
                                );
                            }
                        }
                    }
                }
            }

            // Paint pinned marker hairline + dots if user pinned a spike
            if let Some(pin_ix) = self.pinned_index.filter(|&i| i < data_ref.len()) {
                if let Some(tx) = x_scale.tick_at(pin_ix) {
                    let pin_x = bounds.left() + px(tx);
                    let mut line_b = PathBuilder::stroke(px(1.5));
                    line_b.move_to(point(pin_x, px(min_y_px)));
                    line_b.line_to(point(pin_x, px(base_y_px)));
                    if let Ok(p) = line_b.build() {
                        window.paint_path(p, cx.theme().primary.opacity(0.75));
                    }
                    let d = &data_ref[pin_ix];
                    for s in series_refs {
                        let v = (s.y)(d);
                        if v.is_finite() {
                            if let Some(py) = y_scale.tick(&v) {
                                let center = bounds.origin + point(px(tx), px(py));
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            center - point(px(4.), px(4.)),
                                            size(px(8.), px(8.)),
                                        ),
                                        s.stroke,
                                    )
                                    .corner_radii(Corners::all(px(4.))),
                                );
                            }
                        }
                    }
                }
            }
        });

        // Paint Y-axis labels in left gutter aligned exactly to domain ticks
        let label_color = cx.theme().muted_foreground;
        let y_labels = ticks
            .into_iter()
            .map(|(val, y)| {
                let txt = (self.y_tick_format)(val);
                let top = (y - TEXT_SIZE / 2.0).clamp(0.0, (height - TEXT_SIZE).max(0.0));
                Text::new(txt, point(left - TEXT_GAP * 2.5, top), label_color)
                    .align(TextAlign::Right)
            })
            .collect();
        PlotLabel::new(y_labels).paint(&bounds, window, cx);
    }

    fn tooltip_state(
        &self,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
        _cx: &App,
    ) -> Option<TooltipState> {
        if !self.interactive {
            return None;
        }
        let (x_scale, y_scale, _) = self.scales(bounds)?;
        let height = bounds.size.height.as_f32() - chart_axis_gap();
        if position.y.as_f32() > height || position.x.as_f32() < self.y_label_gap {
            return None;
        }
        let ix = x_scale.nearest_index(position.x.as_f32());
        let d = self.data.get(ix)?;
        let tx = x_scale.tick_at(ix)?;
        let dots = self
            .series
            .iter()
            .filter(|s| (s.y)(d).is_finite())
            .filter_map(|s| Some(point(px(tx), px(y_scale.tick(&(s.y)(d))?))))
            .collect();
        Some(TooltipState::new(ix, point(px(tx), position.y), dots))
    }

    fn tooltip(
        &self,
        state: &TooltipState,
        cursor: Point<Pixels>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if !self.interactive {
            return None;
        }
        let d = self.data.get(state.index)?;
        let height = bounds.size.height.as_f32() - chart_axis_gap();
        let tip_cursor = constrained_tooltip_cursor(cursor, bounds.size, 185.0, 88.0, 8.0);
        let mut tip = Tooltip::new(tip_cursor, bounds.size)
            .gap(px(8.0))
            .cross_line(CrossLine::new(state.cross_line).height(height))
            .dots(state.dots.iter().enumerate().map(|(i, p)| {
                let color = self
                    .series
                    .iter()
                    .filter(|s| (s.y)(d).is_finite())
                    .nth(i)
                    .map(|s| s.stroke)
                    .unwrap_or(cx.theme().primary);
                Dot::new(*p)
                    .size(HOVER_DOT_SIZE)
                    .halo(HOVER_HALO_SIZE)
                    .stroke(cx.theme().background)
                    .fill(color)
            }))
            .title((self.x)(d));

        for (i, s) in self.series.iter().enumerate() {
            let v = (s.y)(d);
            let txt = if !v.is_finite() {
                "No sample".into()
            } else if let Some(fmt) = &self.tooltip_value {
                fmt(d, i, v)
            } else {
                (self.y_tick_format)(v)
            };
            tip = tip.row(s.stroke, s.name.clone(), txt);
        }

        Some(tip.into_any_element())
    }
}

/// Recorded bar geometry from the last [`StackedTrafficChart`] paint pass so outer
/// pointer handlers can hit-test clicked bars without duplicating scale constants.
#[derive(Clone, Copy, Debug)]
pub struct BandHitTest {
    pub bounds: Bounds<Pixels>,
    pub y_label_gap: f32,
    pub count: usize,
}

impl BandHitTest {
    /// Returns the bar index under `window_pos`, or `None` when outside the plot area.
    pub fn index_at(&self, window_pos: Point<Pixels>) -> Option<usize> {
        if self.count == 0 {
            return None;
        }
        let local_x = (window_pos.x - self.bounds.origin.x).as_f32();
        let local_y = (window_pos.y - self.bounds.origin.y).as_f32();
        let total_w = self.bounds.size.width.as_f32();
        let height = self.bounds.size.height.as_f32() - chart_axis_gap();
        let w = total_w - self.y_label_gap;
        if w < 12.0
            || height < 12.0
            || local_x < self.y_label_gap
            || local_x > total_w
            || local_y < 0.0
            || local_y > height
        {
            return None;
        }
        let band_scale = ScaleBand::new(0..self.count, [self.y_label_gap, self.y_label_gap + w])
            .padding_inner(0.32)
            .padding_outer(0.18);
        let ix = band_scale.nearest_index(local_x);
        (ix < self.count).then_some(ix)
    }
}

/// Stacked bar plot for History Traffic (Download bottom in primary Coral, Upload
/// stacked on top in cool steel-blue `chart_2`) with zero duplicate Y ticks and
/// rich Down + Up + Total tooltips.
pub struct StackedTrafficChart<T: 'static> {
    stacked: bool,
    custom_axis: bool,
    series_labels: (&'static str, Option<&'static str>),
    fixed_max: Option<f64>,
    interactive: bool,
    decimal_gb: bool,
    id: ElementId,
    data: Vec<T>,
    band: Rc<dyn Fn(&T) -> SharedString>,
    title: Rc<dyn Fn(&T) -> SharedString>,
    has_values: Rc<dyn Fn(&T) -> bool>,
    partial_coverage: Option<PartialCoverageFn<T>>,
    rx: Rc<dyn Fn(&T) -> f64>,
    tx: Rc<dyn Fn(&T) -> f64>,
    format_bytes: Rc<dyn Fn(f64) -> SharedString>,
    y_label_gap: f32,
    hover_index: Option<usize>,
    hover_focus: f32,
    pinned_index: Option<usize>,
    focused_index: Option<usize>,
    hit_out: Option<Rc<RefCell<Option<BandHitTest>>>>,
}

impl<T: 'static> StackedTrafficChart<T> {
    pub fn new<I>(
        id: impl Into<ElementId>,
        data: I,
        band: impl Fn(&T) -> SharedString + 'static,
        rx: impl Fn(&T) -> f64 + 'static,
        tx: impl Fn(&T) -> f64 + 'static,
        format_bytes: impl Fn(f64) -> SharedString + 'static,
    ) -> Self
    where
        I: IntoIterator<Item = T>,
    {
        let band_rc: Rc<dyn Fn(&T) -> SharedString> = Rc::new(band);
        Self {
            stacked: true,
            custom_axis: false,
            series_labels: ("Download", Some("Upload")),
            fixed_max: None,
            interactive: true,
            decimal_gb: true,
            id: id.into(),
            data: data.into_iter().collect(),
            band: band_rc.clone(),
            title: band_rc,
            has_values: Rc::new(|_| true),
            partial_coverage: None,
            rx: Rc::new(rx),
            tx: Rc::new(tx),
            format_bytes: Rc::new(format_bytes),
            y_label_gap: MIN_VALUE_AXIS_GAP,
            hover_index: None,
            hover_focus: 0.0,
            pinned_index: None,
            focused_index: None,
            hit_out: None,
        }
    }

    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    pub fn decimal_gb(mut self, decimal_gb: bool) -> Self {
        self.decimal_gb = decimal_gb;
        self
    }

    pub fn pinned_index(mut self, idx: Option<usize>) -> Self {
        self.pinned_index = idx;
        self
    }

    pub fn focused_index(mut self, idx: Option<usize>) -> Self {
        self.focused_index = idx;
        self
    }

    pub fn band_hit_test(mut self, out: Rc<RefCell<Option<BandHitTest>>>) -> Self {
        self.hit_out = Some(out);
        self
    }

    pub fn partial_coverage(mut self, note_fn: impl Fn(&T) -> Option<String> + 'static) -> Self {
        self.partial_coverage = Some(Rc::new(note_fn));
        self
    }

    pub fn tooltip_has_values(mut self, has_values: impl Fn(&T) -> bool + 'static) -> Self {
        self.has_values = Rc::new(has_values);
        self
    }

    pub fn tooltip_title(mut self, title: impl Fn(&T) -> SharedString + 'static) -> Self {
        self.title = Rc::new(title);
        self
    }

    pub fn independent_series(
        self,
        first: &'static str,
        second: Option<&'static str>,
        fixed_max: Option<f64>,
    ) -> Self {
        self.series(first, second, fixed_max, false)
    }

    pub fn series(
        mut self,
        first: &'static str,
        second: Option<&'static str>,
        fixed_max: Option<f64>,
        stacked: bool,
    ) -> Self {
        self.stacked = stacked;
        self.custom_axis = true;
        self.series_labels = (first, second);
        self.fixed_max = fixed_max;
        self
    }

    fn max_total(&self) -> f64 {
        if let Some(max) = self.fixed_max {
            return max;
        }
        let mut mx = 0.0_f64;
        for d in &self.data {
            let raw1 = (self.rx)(d);
            let raw2 = (self.tx)(d);
            let first = if raw1.is_finite() { raw1.max(0.0) } else { 0.0 };
            let second = if raw2.is_finite() { raw2.max(0.0) } else { 0.0 };
            mx = mx.max(if self.stacked {
                first + second
            } else {
                first.max(second)
            });
        }
        (mx * 1.12).max(if !self.custom_axis && self.stacked {
            1024.0
        } else {
            60.0
        })
    }

    fn scales(&self, bounds: Bounds<Pixels>) -> Option<BandChartScales> {
        if self.data.is_empty() {
            return None;
        }
        let w = bounds.size.width.as_f32() - self.y_label_gap;
        let h = bounds.size.height.as_f32() - chart_axis_gap();
        if w < 12.0 || h < 12.0 {
            return None;
        }
        let band_scale =
            ScaleBand::new(0..self.data.len(), [self.y_label_gap, self.y_label_gap + w])
                .padding_inner(0.32)
                .padding_outer(0.18);
        let hi = self.max_total();
        let top_pad = 8.0_f32.min(h * 0.12);
        let y_scale = ScaleLinear::new([0.0, hi], [h, top_pad]);
        Some((band_scale, y_scale, (0.0, hi, top_pad, h)))
    }
}

impl<T: 'static> IntoElement for StackedTrafficChart<T> {
    type Element = PlotElement<Self>;

    fn into_element(self) -> Self::Element {
        PlotElement::new(self)
    }
}

impl<T: 'static> Plot for StackedTrafficChart<T> {
    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn prepaint(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut App,
    ) -> Vec<AnyElement> {
        let _h = (bounds.size.height.as_f32() - chart_axis_gap()).max(16.0);
        let hi = self.max_total();
        let mut max_w = MIN_VALUE_AXIS_GAP;
        for i in 0..5 {
            let val = hi * (1.0 - i as f64 / 4.0);
            let txt = if self.stacked && !self.custom_axis {
                format_axis_bytes_with_unit(val.max(0.0), self.decimal_gb)
            } else {
                (self.format_bytes)(val)
            };
            max_w = max_w.max(measure_text_width(&txt, px(TEXT_SIZE), window) + TEXT_GAP * 3.0);
        }
        self.y_label_gap = max_w;
        vec![]
    }

    fn hover(&mut self, hover: Option<&PlotHover>, _window: &mut Window, _cx: &mut App) {
        if let Some(h) = hover {
            self.hover_index = Some(h.state().index);
            self.hover_focus = h.progress();
        } else {
            self.hover_index = None;
            self.hover_focus = 0.0;
        }
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if let Some(hit) = &self.hit_out {
            *hit.borrow_mut() = Some(BandHitTest {
                bounds,
                y_label_gap: self.y_label_gap,
                count: self.data.len(),
            });
        }
        let Some((band_scale, y_scale, (lo, hi, top_pad, height))) = self.scales(bounds) else {
            return;
        };
        let left = self.y_label_gap;
        let plot_bounds = Bounds {
            origin: bounds.origin + point(px(left), px(0.0)),
            size: Size::new(bounds.size.width - px(left), px(height)),
        };

        let ticks: Vec<(f64, f32)> = (0..5)
            .map(|i| {
                let frac = 1.0 - i as f64 / 4.0;
                let val = lo + (hi - lo) * frac;
                let y = height - frac as f32 * (height - top_pad);
                (val, y)
            })
            .collect();
        Grid::new()
            .y(ticks[..4].iter().map(|&(_, y)| y))
            .stroke(cx.theme().chart_grid)
            .dash_array(&[px(3.0), px(3.0)])
            .paint(&plot_bounds, window);

        let bw = band_scale.band_width().min(32.0);
        let label_color = cx.theme().muted_foreground;
        let mut last_label_x: Option<f32> = None;
        let x_labels: Vec<AxisText> = self
            .data
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let tx = band_scale.tick(&i)? + band_scale.band_width() * 0.5 - left;
                if last_label_x.is_some_and(|prev_x| (tx - prev_x).abs() < 38.0) {
                    return None;
                }
                last_label_x = Some(tx);
                Some(AxisText::new((self.band)(d), tx, label_color).align(TextAlign::Center))
            })
            .collect();

        let axis_bounds = Bounds {
            origin: bounds.origin + point(px(left), px(0.0)),
            size: Size::new(bounds.size.width - px(left), bounds.size.height),
        };
        PlotAxis::new()
            .stroke(cx.theme().border.opacity(0.8))
            .x(height)
            .x_label(x_labels)
            .paint(&axis_bounds, window, cx);

        let rx_color = cx.theme().primary;
        let tx_color = cx.theme().chart_2;
        if let Some(focus_ix) = self.focused_index.filter(|&i| self.pinned_index != Some(i)) {
            if let Some(bx) = band_scale.tick(&focus_ix) {
                let bar_x = bx + (band_scale.band_width() - bw) * 0.5;
                let band_bounds = Bounds {
                    origin: bounds.origin + point(px(bar_x - 3.0), px(top_pad)),
                    size: Size::new(px(bw + 6.0), px((height - top_pad).max(0.0))),
                };
                window.paint_quad(
                    gpui_kit::fill(band_bounds, gpui_kit::transparent_black())
                        .border_widths(Edges::all(px(1.5)))
                        .border_color(cx.theme().ring),
                );
            }
        }
        if let Some(pin_ix) = self.pinned_index {
            if let Some(bx) = band_scale.tick(&pin_ix) {
                let bar_x = bx + (band_scale.band_width() - bw) * 0.5;
                let band_bounds = Bounds {
                    origin: bounds.origin + point(px(bar_x - 3.0), px(top_pad)),
                    size: Size::new(px(bw + 6.0), px((height - top_pad).max(0.0))),
                };
                window.paint_quad(gpui_kit::fill(band_bounds, rx_color.opacity(0.08)));
                let cap_bounds = Bounds {
                    origin: bounds.origin + point(px(bar_x - 3.0), px(top_pad)),
                    size: Size::new(px(bw + 6.0), px(2.5)),
                };
                window.paint_quad(gpui_kit::fill(cap_bounds, rx_color));
            }
        }
        let rx_fn = &self.rx;
        let tx_fn = &self.tx;
        let has_val_fn = &self.has_values;
        // Paint subtle hatched columns for intervals with no agent telemetry.
        let gap_mask = ContentMask {
            bounds: Bounds::from_corners(
                bounds.origin + point(px(left), px(top_pad)),
                gpui_kit::point(bounds.right(), bounds.top() + px(height)),
            ),
        };
        window.with_content_mask(Some(gap_mask), |window| {
            for (i, d) in self.data.iter().enumerate() {
                let no_val = !has_val_fn(d);
                let partial_note = self.partial_coverage.as_ref().and_then(|f| f(d));
                if no_val || partial_note.is_some() {
                    if let Some(bx) = band_scale.tick(&i) {
                        let gx = bx + (band_scale.band_width() - bw) * 0.5;
                        let gh = if no_val {
                            (height - top_pad).max(0.0)
                        } else {
                            (height - top_pad).clamp(0.0, 14.0)
                        };
                        window.paint_quad(gpui_kit::fill(
                            Bounds {
                                origin: bounds.origin + point(px(gx), px(top_pad)),
                                size: size(px(bw), px(gh)),
                            },
                            cx.theme().muted.opacity(if no_val { 0.24 } else { 0.16 }),
                        ));
                        let mut hatch = PathBuilder::stroke(px(1.0));
                        let mut sy = top_pad;
                        let end_y = top_pad + gh + bw;
                        while sy < end_y {
                            hatch.move_to(bounds.origin + point(px(gx), px(sy)));
                            hatch.line_to(bounds.origin + point(px(gx + bw), px(sy - bw)));
                            sy += 8.0;
                        }
                        if let Ok(hp) = hatch.build() {
                            window.paint_path(
                                hp,
                                cx.theme().muted_foreground.opacity(if no_val {
                                    0.14
                                } else {
                                    0.20
                                }),
                            );
                        }
                    }
                }
            }
        });
        let hover_ix = self.hover_index.or(self.pinned_index);
        if let Some(hx) = self.hover_index {
            if let Some(bx) = band_scale.tick(&hx) {
                let cx_line = bounds.origin.x + px(bx + band_scale.band_width() * 0.5);
                let mut ch = PathBuilder::stroke(px(1.0));
                ch.move_to(point(cx_line, bounds.origin.y + px(top_pad)));
                ch.line_to(point(cx_line, bounds.origin.y + px(height)));
                if let Ok(cp) = ch.build() {
                    window.paint_path(cp, cx.theme().muted_foreground.opacity(0.38));
                }
            }
        }
        let hover_focus = if self.hover_index.is_some() {
            self.hover_focus
        } else if self.pinned_index.is_some() {
            1.0
        } else {
            0.0
        };

        let alpha_for = move |i: usize| -> f32 {
            match hover_ix {
                Some(hi_ix) if hi_ix != i => 1.0 - 0.58 * hover_focus,
                _ => 1.0,
            }
        };

        let stacked = self.stacked;
        let paired = !stacked && self.series_labels.1.is_some();
        let bar_width = if paired { bw * 0.46 } else { bw };

        // Independent series share a baseline and have adjacent bars.
        let rx_bar = Bar::new()
            .data(self.data.iter().enumerate())
            .alignment(BarAlignment::Bottom)
            .band_width(bar_width)
            .cross({
                let bs = band_scale.clone();
                move |(i, _)| bs.tick(i).map(|x| x + (bs.band_width() - bw) * 0.5)
            })
            .base(move |_| height)
            .value({
                let ys = y_scale.clone();
                let rx_fn = rx_fn.clone();
                move |(_, d)| {
                    let r = rx_fn(d);
                    if !r.is_finite() || r <= 0.0 {
                        return None;
                    }
                    ys.tick(&r.min(hi))
                }
            })
            .corner_radii(Corners {
                top_left: px(3.0),
                top_right: px(3.0),
                bottom_left: px(0.0),
                bottom_right: px(0.0),
            })
            .fill(move |(i, _), _, align| {
                let a = alpha_for(*i);
                linear_gradient(
                    align.gradient_angle(),
                    linear_color_stop(rx_color.opacity(0.76 * a), 0.0),
                    linear_color_stop(rx_color.opacity(0.98 * a), 1.0),
                )
            });
        rx_bar.paint(&bounds, window, cx);

        // Position the second series beside or above the first.
        let tx_bar = Bar::new()
            .data(self.data.iter().enumerate())
            .alignment(BarAlignment::Bottom)
            .band_width(bar_width)
            .cross({
                let bs = band_scale.clone();
                move |(i, _)| {
                    bs.tick(i).map(|x| {
                        x + (bs.band_width() - bw) * 0.5 + if paired { bw - bar_width } else { 0.0 }
                    })
                }
            })
            .base({
                let ys = y_scale.clone();
                let rx_fn = rx_fn.clone();
                move |(_, d)| {
                    let raw = rx_fn(d);
                    let r = if raw.is_finite() { raw.max(0.0) } else { 0.0 };
                    if stacked {
                        ys.tick(&r).unwrap_or(height)
                    } else {
                        height
                    }
                }
            })
            .value({
                let ys = y_scale.clone();
                let rx_fn = rx_fn.clone();
                let tx_fn = tx_fn.clone();
                move |(_, d)| {
                    let r_raw = rx_fn(d);
                    let u_raw = tx_fn(d);
                    let r = if r_raw.is_finite() {
                        r_raw.max(0.0)
                    } else {
                        0.0
                    };
                    let u = if u_raw.is_finite() {
                        u_raw.max(0.0)
                    } else {
                        0.0
                    };
                    if u <= 0.0 {
                        return None;
                    }
                    let tot = (if stacked { r + u } else { u }).min(hi);
                    ys.tick(&tot)
                }
            })
            .corner_radii(Corners {
                top_left: px(3.0),
                top_right: px(3.0),
                bottom_left: px(0.0),
                bottom_right: px(0.0),
            })
            .fill(move |(i, _), _, _| {
                let a = alpha_for(*i);
                Background::from(tx_color.opacity(0.92 * a))
            });
        tx_bar.paint(&bounds, window, cx);

        // Paint non-duplicate human Y-axis labels aligned to gridlines
        let y_labels = ticks
            .into_iter()
            .map(|(val, y)| {
                let txt = if self.custom_axis || !self.stacked {
                    (self.format_bytes)(val.max(0.0))
                } else {
                    format_axis_bytes_with_unit(val.max(0.0), self.decimal_gb)
                };
                let top = (y - TEXT_SIZE / 2.0).clamp(0.0, (height - TEXT_SIZE).max(0.0));
                Text::new(txt, point(left - TEXT_GAP * 2.5, top), label_color)
                    .align(TextAlign::Right)
            })
            .collect();
        PlotLabel::new(y_labels).paint(&bounds, window, cx);
    }

    fn tooltip_state(
        &self,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
        _cx: &App,
    ) -> Option<TooltipState> {
        if !self.interactive {
            return None;
        }
        let (band_scale, _, _) = self.scales(bounds)?;
        let height = bounds.size.height.as_f32() - chart_axis_gap();
        if position.y.as_f32() > height || position.x.as_f32() < self.y_label_gap {
            return None;
        }
        let ix = band_scale.nearest_index(position.x.as_f32());
        let cx_pos = band_scale.tick(&ix)? + band_scale.band_width() * 0.5;
        Some(TooltipState::new(ix, point(px(cx_pos), position.y), vec![]))
    }

    fn tooltip(
        &self,
        state: &TooltipState,
        cursor: Point<Pixels>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if !self.interactive {
            return None;
        }
        let (band_scale, _, _) = self.scales(bounds)?;
        let d = self.data.get(state.index)?;
        let height = bounds.size.height.as_f32() - chart_axis_gap();
        let rx_raw = (self.rx)(d);
        let tx_raw = (self.tx)(d);
        let rx_v = if rx_raw.is_finite() {
            rx_raw.max(0.0)
        } else {
            0.0
        };
        let tx_v = if tx_raw.is_finite() {
            tx_raw.max(0.0)
        } else {
            0.0
        };
        let total_v = rx_v + tx_v;

        let tip_cursor = constrained_tooltip_cursor(cursor, bounds.size, 185.0, 92.0, 8.0);
        let tip = Tooltip::new(tip_cursor, bounds.size)
            .gap(px(8.0))
            .cross_line(
                CrossLine::new(state.cross_line)
                    .band(band_scale.band_width().min(36.0))
                    .height(height),
            )
            .title((self.title)(d));
        if !(self.has_values)(d) {
            return Some(
                tip.plain_row("Agent Status", "Offline / No Sample")
                    .into_any_element(),
            );
        }
        let tip = tip.row(
            cx.theme().primary,
            self.series_labels.0,
            (self.format_bytes)(rx_v),
        );
        let tip = if let Some(second) = self.series_labels.1 {
            tip.row(cx.theme().chart_2, second, (self.format_bytes)(tx_v))
        } else {
            tip
        };
        let tip = if self.stacked {
            tip.plain_row("Total", (self.format_bytes)(total_v))
        } else {
            tip
        };
        let tip = if let Some(note) = self.partial_coverage.as_ref().and_then(|f| f(d)) {
            tip.plain_row("Coverage", note)
        } else {
            tip
        };

        Some(tip.into_any_element())
    }
}

/// Formats byte Y-axis tick values without integer-truncation collisions (e.g. "0", "250M", "1.2G").
/// Formats byte Y-axis tick values respecting binary (`1024`) vs decimal (`1000`) units.
pub fn format_axis_bytes_with_unit(b: f64, decimal_gb: bool) -> SharedString {
    if !b.is_finite() || b <= 1.0 {
        return "0".into();
    }
    let base: f64 = if decimal_gb { 1000.0 } else { 1024.0 };
    let kb = base;
    let mb = kb * base;
    let gb = mb * base;
    let tb = gb * base;
    if b >= tb {
        format!("{:.1}T", b / tb).into()
    } else if b >= gb {
        let g = b / gb;
        if (g - g.round()).abs() < 0.06 {
            format!("{:.0}G", g).into()
        } else {
            format!("{:.1}G", g).into()
        }
    } else if b >= mb {
        let m = b / mb;
        if m >= 100.0 || (m - m.round()).abs() < 0.08 {
            format!("{:.0}M", m).into()
        } else {
            format!("{:.1}M", m).into()
        }
    } else if b >= kb {
        format!("{:.0}K", b / kb).into()
    } else {
        format!("{:.0}B", b).into()
    }
}

/// Smooth Catmull-Rom Bezier sparkline canvas with translucent area fill and optional
/// horizontal dashed threshold guides (used in Pill Designer live preview & Diagnostics).
pub fn smooth_sparkline(
    points: Vec<f32>,
    stroke: Hsla,
    stroke_width: f32,
    fill_alpha: f32,
    y_range: Option<(f32, f32)>,
    thresholds: Vec<(f32, Hsla)>,
    show_end_dot: bool,
) -> impl IntoElement {
    canvas(
        move |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            if w < 6.0 || h < 6.0 || points.len() < 2 {
                return;
            }

            let (lo, hi) = match y_range {
                Some((a, b)) if (b - a).abs() > 1e-4 => (a, b),
                _ => {
                    let mut min_v = f32::MAX;
                    let mut max_v = f32::MIN;
                    for &v in &points {
                        if v.is_finite() {
                            min_v = min_v.min(v);
                            max_v = max_v.max(v);
                        }
                    }
                    if !min_v.is_finite() || !max_v.is_finite() {
                        (0.0, 1.0)
                    } else if (max_v - min_v).abs() < 1e-4 {
                        (0.0, (max_v * 1.2).max(1.0))
                    } else {
                        let pad = (max_v - min_v) * 0.14;
                        ((min_v - pad).max(0.0), max_v + pad)
                    }
                }
            };
            let span = (hi - lo).max(1e-4);

            // Paint dashed threshold rules first
            for (val, col) in &thresholds {
                if *val >= lo && *val <= hi {
                    let norm = (*val - lo) / span;
                    let y = bounds.top() + px(h - 2.0 - norm * (h - 4.0));
                    let mut dash_x = 0.0_f32;
                    while dash_x < w {
                        let seg = 4.0_f32.min(w - dash_x);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(bounds.left() + px(dash_x), y),
                                size(px(seg), px(1.0)),
                            ),
                            *col,
                        ));
                        dash_x += 7.0;
                    }
                }
            }

            let n = points.len();
            let usable_h = (h - 3.0).max(2.0);
            let top_y = bounds.top().as_f32() + 1.5;
            let base_y = bounds.bottom().as_f32();
            let left_x = bounds.left().as_f32();

            let pts: Vec<Point<Pixels>> = points
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let t = i as f32 / (n - 1).max(1) as f32;
                    let x = left_x + t * w;
                    let y = if v.is_finite() {
                        let norm = ((v - lo) / span).clamp(0.0, 1.0);
                        top_y + (1.0 - norm) * usable_h
                    } else {
                        f32::NAN
                    };
                    point(px(x), px(y))
                })
                .collect();

            let min_y_px = bounds.top().as_f32();
            let max_y_px = base_y - 0.5;

            for run in pts
                .split(|p| !p.y.as_f32().is_finite())
                .filter(|s| !s.is_empty())
            {
                if run.len() == 1 {
                    window.paint_quad(fill(Bounds::new(run[0], size(px(2.), px(2.))), stroke));
                    continue;
                }
                if fill_alpha > 0.005 {
                    let mut area_builder = PathBuilder::fill();
                    build_monotone_curve(run, min_y_px, max_y_px, &mut area_builder);
                    area_builder.line_to(point(run[run.len() - 1].x, px(base_y)));
                    area_builder.line_to(point(run[0].x, px(base_y)));
                    area_builder.close();
                    if let Ok(path) = area_builder.build() {
                        let grad = linear_gradient(
                            0.0,
                            linear_color_stop(stroke.opacity(fill_alpha * 0.12), 0.0),
                            linear_color_stop(stroke.opacity(fill_alpha), 1.0),
                        );
                        window.paint_path(path, grad);
                    }
                }

                let mut stroke_builder = PathBuilder::stroke(px(stroke_width));
                build_monotone_curve(run, min_y_px, max_y_px, &mut stroke_builder);
                if let Ok(path) = stroke_builder.build() {
                    window.paint_path(path, stroke);
                }
            }
            if show_end_dot {
                if let Some(last) = pts.last().filter(|p| p.y.as_f32().is_finite()) {
                    let r = stroke_width.max(1.5) * 1.5;
                    window.paint_quad(quad(
                        Bounds::new(
                            point(last.x - px(r * 1.6), last.y - px(r * 1.6)),
                            size(px(r * 3.2), px(r * 3.2)),
                        ),
                        px(r * 1.6),
                        stroke.opacity(0.28),
                        px(0.0),
                        transparent_black(),
                        BorderStyle::default(),
                    ));
                    window.paint_quad(quad(
                        Bounds::new(
                            point(last.x - px(r * 0.8), last.y - px(r * 0.8)),
                            size(px(r * 1.6), px(r * 1.6)),
                        ),
                        px(r * 0.8),
                        stroke,
                        px(0.0),
                        transparent_black(),
                        BorderStyle::default(),
                    ));
                }
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{format_axis_bytes_with_unit, TelemetryAreaChart};

    #[test]
    fn history_axis_ticks_avoid_integer_collisions() {
        const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
        let ticks: Vec<String> = [0.0, 0.9 * GIB, 1.3 * GIB, 2.0 * GIB, 3.4 * GIB]
            .into_iter()
            .map(|v| format_axis_bytes_with_unit(v, false).to_string())
            .collect();
        assert_eq!(ticks, vec!["0", "922M", "1.3G", "2G", "3.4G"]);

        const GB: f64 = 1_000_000_000.0;
        let dec_ticks: Vec<String> = [0.0, 0.9 * GB, 1.3 * GB, 2.0 * GB, 3.4 * GB]
            .into_iter()
            .map(|v| format_axis_bytes_with_unit(v, true).to_string())
            .collect();
        assert_eq!(dec_ticks, vec!["0", "900M", "1.3G", "2G", "3.4G"]);
    }

    #[test]
    fn historical_peaks_have_independent_axes_and_baselines() {
        let chart = super::StackedTrafficChart::new(
            "test",
            [(100.0, 70.0)],
            |_| "".into(),
            |r| r.0,
            |r| r.1,
            |v| v.to_string().into(),
        )
        .independent_series("CPU", Some("GPU"), Some(100.0));
        assert_eq!(chart.max_total(), 100.0);
        assert!(!chart.stacked);
        let chart = chart.independent_series("Download", Some("Upload"), None);
        assert_eq!(chart.max_total(), 100.0 * 1.12);
    }

    #[test]
    fn area_chart_domain_ticks_never_overshoot_100_percent() {
        let chart = TelemetryAreaChart::new("t", vec![0.0_f64, 50.0, 100.0], |_| "".into())
            .y_domain(0.0, 100.0)
            .y_tick_count(5);
        let ticks = chart.y_ticks((0.0, 100.0, 8.0, 189.0));
        let vals: Vec<f64> = ticks.iter().map(|&(v, _)| v).collect();
        let ys: Vec<f32> = ticks.iter().map(|&(_, y)| y).collect();
        assert_eq!(vals, vec![100.0, 75.0, 50.0, 25.0, 0.0]);
        assert!((ys[0] - 8.0).abs() < 1e-3);
        assert!((ys[4] - 189.0).abs() < 1e-3);
    }

    #[test]
    fn area_chart_respects_min_y_label_gap_and_splits_nan_gaps() {
        let aligned = TelemetryAreaChart::new("t", vec![0.0_f64, 50.0, 100.0], |_| "".into())
            .min_y_label_gap(50.0);
        assert_eq!(aligned.min_y_label_gap, 50.0);
        assert_eq!(aligned.y_label_gap, 50.0);

        let clamped =
            TelemetryAreaChart::new("t", vec![0.0_f64, 50.0], |_| "".into()).min_y_label_gap(10.0);
        assert_eq!(clamped.min_y_label_gap, super::MIN_VALUE_AXIS_GAP);
        assert_eq!(clamped.y_label_gap, super::MIN_VALUE_AXIS_GAP);

        assert_eq!(
            TelemetryAreaChart::<f64>::position_of(f64::NAN, (0.0, 100.0, 8.0, 189.0)),
            None
        );
        assert!(TelemetryAreaChart::<f64>::position_of(50.0, (0.0, 100.0, 8.0, 189.0)).is_some());
    }

    #[test]
    fn band_hit_test_maps_bars_and_ignores_gutters() {
        use super::BandHitTest;
        use gpui_kit::{point, px, size, Bounds};
        let hit = BandHitTest {
            bounds: Bounds::new(point(px(100.0), px(200.0)), size(px(340.0), px(200.0))),
            y_label_gap: 40.0,
            count: 3,
        };
        assert_eq!(hit.index_at(point(px(120.0), px(250.0))), None); // Left Y-axis gutter
        assert_eq!(hit.index_at(point(px(200.0), px(395.0))), None); // Bottom X-axis gutter
        assert_eq!(hit.index_at(point(px(160.0), px(260.0))), Some(0));
        assert_eq!(hit.index_at(point(px(290.0), px(260.0))), Some(1));
        assert_eq!(hit.index_at(point(px(410.0), px(260.0))), Some(2));
    }
}
