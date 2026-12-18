//! Hardware-accelerated Direct2D + DirectWrite taskbar pill & Separate Micro-Pill renderer.
//!
//! Uses `omnimeter_core::pill_layout` as the single source of truth so Floating
//! Pills, Docked Taskbar Capsules, Separate Micro-Pills, and Studio's Preview match 1:1.

use omnimeter_core::anim::RowState;
use omnimeter_core::config::{bottleneck_badge, BottleneckKind, Config, MetricChip};
use omnimeter_core::fonts;
use omnimeter_core::format;
use omnimeter_core::heat;
use omnimeter_core::pill_layout::{
    self, build_spark_curve, chip_display, palette_for_config, PillLiveValues, PillMetrics,
    PillPalette,
};
use omnimeter_core::sys::wide;
use std::collections::VecDeque;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{BOOL, E_FAIL, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteFontFileLoader, IDWriteInMemoryFontFileLoader, IDWriteRenderingParams,
    IDWriteTextFormat, IDWriteTextLayout, IDWriteTypography, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PIXEL_GEOMETRY_FLAT,
    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

pub struct PillScene<'a> {
    pub cfg: &'a Config,
    pub chips: &'a [MetricChip],
    pub down: RowState,
    pub up: RowState,
    pub ping_ms: f32,
    pub cpu_pct: f32,
    pub cpu_temp_c: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub gpu_pct: f32,
    pub gpu_temp_c: f32,
    pub disk_bps: f32,
    pub battery_pct: f32,
    pub fps: f32,
    pub screen_secs: u64,
    pub focus_active: bool,
    pub focus_remaining_secs: u32,
    pub focus_total_secs: u32,
    pub daily_screen_limit_secs: u64,
    pub tracking_paused: bool,
    pub alert_active: bool,
    pub limit_fraction: Option<f32>,
    pub spark_down: &'a VecDeque<f32>,
    pub dark: bool,
    pub floating: bool,
    pub hover: f32,
    pub scale: f32,
}

impl<'a> PillScene<'a> {
    fn live_values(&self) -> PillLiveValues {
        PillLiveValues {
            ping_ms: self.ping_ms,
            cpu_pct: self.cpu_pct,
            cpu_temp_c: self.cpu_temp_c,
            ram_used_gb: self.ram_used_gb,
            ram_total_gb: self.ram_total_gb,
            ram_used_bytes: self.ram_used_bytes,
            ram_total_bytes: self.ram_total_bytes,
            gpu_pct: self.gpu_pct,
            gpu_temp_c: self.gpu_temp_c,
            disk_bps: self.disk_bps,
            battery_pct: self.battery_pct,
            fps: self.fps,
            screen_secs: self.screen_secs,
            focus_active: self.focus_active,
            focus_remaining_secs: self.focus_remaining_secs,
            focus_total_secs: self.focus_total_secs,
            daily_screen_limit_secs: self.daily_screen_limit_secs,
            tracking_paused: self.tracking_paused,
        }
    }
}

pub struct OsdScene<'a> {
    pub cfg: &'a Config,
    pub fps: f32,
    pub frametime_ms: f32,
    pub fps_1pct_low: f32,
    pub fps_01pct_low: f32,
    pub frametime_p99_ms: f32,
    pub fps_stutters: u32,
    pub frametimes: &'a [f32],
    pub cpu_pct: f32,
    pub cpu_temp_c: f32,
    pub gpu_pct: f32,
    pub gpu_temp_c: f32,
    pub gpu_power_w: f32,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub disk_bps: f32,
    pub battery_pct: f32,
    pub down_bps: f64,
    pub up_bps: f64,
    pub ping_ms: f32,
    pub screen_secs: u64,
    pub focus_active: bool,
    pub focus_remaining_secs: u32,
    pub dark: bool,
}

pub struct HoverFlyoutScene<'a> {
    pub cfg: &'a Config,
    pub app_name: &'a str,
    pub context: &'a str,
    pub category: &'a str,
    pub top_app_name: &'a str,
    pub top_down_bps: f64,
    pub top_up_bps: f64,
    pub top_cpu_pct: f32,
    pub cpu_pct: f32,
    pub cpu_temp_c: f32,
    pub gpu_pct: f32,
    pub gpu_temp_c: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub ping_ms: f32,
    pub dns_rtt_ms: f32,
    pub has_battery: bool,
    pub battery_pct: f32,
    pub battery_watts: f32,
    pub ac_online: bool,
    pub screen_secs: u64,
    pub focus_active: bool,
    pub focus_remaining_secs: u32,
    pub active_preset: Option<&'static str>,
    pub auto_compacted: bool,
    pub dark: bool,
}

struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
    #[cfg_attr(not(test), allow(dead_code))]
    bits: *mut u8,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp);
            let _ = DeleteDC(self.dc);
        }
    }
}

struct FontFormats {
    val: IDWriteTextFormat,
    chip_val: IDWriteTextFormat,
    unit: IDWriteTextFormat,
    tag: IDWriteTextFormat,
    temp: IDWriteTextFormat,
    inline_val: IDWriteTextFormat,
    inline_tag: IDWriteTextFormat,
    inline_unit: IDWriteTextFormat,
}

pub struct PillRenderer {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    _mem_loader: Option<IDWriteInMemoryFontFileLoader>,
    bundled_fonts: Option<IDWriteFontCollection>,
    sys_fonts: Option<IDWriteFontCollection>,
    text_params: Option<IDWriteRenderingParams>,
    round_stroke: Option<ID2D1StrokeStyle>,
    rt: Option<ID2D1DCRenderTarget>,
    surface: Option<Surface>,
    surface_pool: Vec<Surface>,
    tnum: IDWriteTypography,
    fmts: Option<FontFormats>,
    cached_font: String,
    cached_size: u32,
}

fn rgba(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb[0] as f32 / 255.0,
        g: rgb[1] as f32 / 255.0,
        b: rgb[2] as f32 / 255.0,
        a,
    }
}

fn animated_speed_color(st: RowState, cfg: &Config, pal: &PillPalette) -> [u8; 3] {
    if st.heat > 0.02 && st.color.iter().sum::<f32>() > 0.5 {
        st.rgb()
    } else if st.speed >= cfg.heat.heavy {
        heat::text_color(st.speed, &cfg.heat, pal.effective_dark).unwrap_or(pal.ink)
    } else {
        pal.ink
    }
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn rrect(l: f32, t: f32, r: f32, b: f32, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: l,
            top: t,
            right: r,
            bottom: b,
        },
        radiusX: rad,
        radiusY: rad,
    }
}

fn has_family(col: &IDWriteFontCollection, name: &str) -> bool {
    let fam = wide(name);
    let mut idx = 0u32;
    let mut exists = BOOL(0);
    unsafe {
        col.FindFamilyName(PCWSTR(fam.as_ptr()), &mut idx, &mut exists)
            .is_ok()
            && exists.as_bool()
    }
}

fn build_bundled_collection(
    dw: &IDWriteFactory,
) -> Option<(IDWriteInMemoryFontFileLoader, IDWriteFontCollection)> {
    unsafe {
        let dw5: IDWriteFactory5 = dw.cast().ok()?;
        let loader: IDWriteInMemoryFontFileLoader = dw5.CreateInMemoryFontFileLoader().ok()?;
        let base_loader: IDWriteFontFileLoader = loader.cast().ok()?;
        if dw.RegisterFontFileLoader(&base_loader).is_err() {
            return None;
        }
        let result = (|| -> Option<(IDWriteInMemoryFontFileLoader, IDWriteFontCollection)> {
            let builder = dw5.CreateFontSetBuilder().ok()?;
            for bytes in fonts::bundled_fonts() {
                if let Ok(file) = loader.CreateInMemoryFontFileReference(
                    dw,
                    bytes.as_ptr() as *const core::ffi::c_void,
                    bytes.len() as u32,
                    None,
                ) {
                    let _ = builder.AddFontFile(&file);
                }
            }
            let set = builder.CreateFontSet().ok()?;
            let col1 = dw5.CreateFontCollectionFromFontSet(&set).ok()?;
            let col: IDWriteFontCollection = col1.cast().ok()?;
            Some((loader.clone(), col))
        })();
        if result.is_none() {
            let _ = dw.UnregisterFontFileLoader(&base_loader);
        }
        result
    }
}

impl PillRenderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tnum = dw.CreateTypography()?;
            tnum.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            let (mem_loader, bundled_fonts) = match build_bundled_collection(&dw) {
                Some((l, c)) => (Some(l), Some(c)),
                None => (None, None),
            };
            let mut sys_fonts = None;
            let _ = dw.GetSystemFontCollection(&mut sys_fonts, false);
            let text_params = dw
                .CreateCustomRenderingParams(
                    1.6,
                    0.45,
                    0.0,
                    DWRITE_PIXEL_GEOMETRY_FLAT,
                    DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                )
                .ok();
            let round_stroke = d2d
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 1.0,
                        dashStyle: D2D1_DASH_STYLE_SOLID,
                        dashOffset: 0.0,
                    },
                    None,
                )
                .ok();
            Ok(Self {
                d2d,
                dw,
                _mem_loader: mem_loader,
                bundled_fonts,
                sys_fonts,
                text_params,
                round_stroke,
                rt: None,
                surface: None,
                surface_pool: Vec::new(),
                tnum,
                fmts: None,
                cached_font: String::new(),
                cached_size: 0,
            })
        }
    }

    fn resolve_collection<'a>(
        &'a self,
        requested: &str,
    ) -> (String, Option<&'a IDWriteFontCollection>) {
        if let Some(col) = &self.bundled_fonts {
            if has_family(col, requested) {
                return (requested.to_string(), Some(col));
            }
        }
        if let Some(sys) = &self.sys_fonts {
            if has_family(sys, requested) {
                return (requested.to_string(), Some(sys));
            }
        }
        if requested == "Cascadia Mono" {
            if let Some(col) = &self.bundled_fonts {
                if has_family(col, fonts::MONO_FONT_FAMILY) {
                    return (fonts::MONO_FONT_FAMILY.to_string(), Some(col));
                }
            }
        }
        (
            fonts::UI_FONT_FAMILY.to_string(),
            self.bundled_fonts.as_ref(),
        )
    }

    fn make_format(
        &self,
        family: &str,
        col: Option<&IDWriteFontCollection>,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        trail: bool,
    ) -> Result<IDWriteTextFormat> {
        unsafe {
            let fam = wide(family);
            let f = self.dw.CreateTextFormat(
                PCWSTR(fam.as_ptr()),
                col,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            f.SetTextAlignment(if trail {
                DWRITE_TEXT_ALIGNMENT_TRAILING
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            })?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        }
    }

    fn ensure_fonts(&mut self, cfg: &Config) -> Result<()> {
        let clamped_fs = cfg.font_size.clamp(8.5, 16.0);
        let sz = (clamped_fs * 100.0) as u32;
        if self.cached_font == cfg.font && self.cached_size == sz && self.fmts.is_some() {
            return Ok(());
        }
        let metrics = PillMetrics::compute(cfg, &cfg.chips, true, None);
        let (lbl_fam, lbl_col) = self.resolve_collection(metrics.label_family);
        let (val_fam, val_col) = self.resolve_collection(metrics.value_family);

        self.fmts = Some(FontFormats {
            val: self.make_format(
                &val_fam,
                val_col,
                metrics.val_pt,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                true,
            )?,
            chip_val: self.make_format(
                &val_fam,
                val_col,
                metrics.val_pt,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                false,
            )?,
            unit: self.make_format(
                &lbl_fam,
                lbl_col,
                metrics.unit_pt,
                DWRITE_FONT_WEIGHT_MEDIUM,
                false,
            )?,
            tag: self.make_format(
                &lbl_fam,
                lbl_col,
                metrics.label_pt,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                false,
            )?,
            temp: self.make_format(
                &lbl_fam,
                lbl_col,
                metrics.label_pt,
                DWRITE_FONT_WEIGHT_MEDIUM,
                true,
            )?,
            inline_val: self.make_format(
                &val_fam,
                val_col,
                metrics.inline_val_pt,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                false,
            )?,
            inline_tag: self.make_format(
                &lbl_fam,
                lbl_col,
                metrics.inline_label_pt,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                false,
            )?,
            inline_unit: self.make_format(
                &lbl_fam,
                lbl_col,
                metrics.inline_unit_pt,
                DWRITE_FONT_WEIGHT_MEDIUM,
                false,
            )?,
        });
        self.cached_font = cfg.font.clone();
        self.cached_size = sz;
        Ok(())
    }

    fn layout(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        w: f32,
        h: f32,
    ) -> Result<IDWriteTextLayout> {
        unsafe {
            let s: Vec<u16> = text.encode_utf16().collect();
            let l = self.dw.CreateTextLayout(&s, fmt, w, h)?;
            l.SetTypography(
                &self.tnum,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: s.len() as u32,
                },
            )?;
            Ok(l)
        }
    }

    pub fn measure(
        &mut self,
        cfg: &Config,
        chips: &[MetricChip],
        floating: bool,
        scale: f32,
        height: Option<i32>,
    ) -> Result<(i32, i32)> {
        self.ensure_fonts(cfg)?;
        let m = PillMetrics::compute(cfg, chips, floating, height.map(|h| h as f32 / scale));
        let pw = ((m.width * scale).ceil() as i32).max(40);
        let ph_raw = ((m.height * scale).ceil() as i32).max(22);
        let ph = match (floating, height) {
            (false, Some(tb_h)) => ph_raw.min(tb_h.max(22)),
            _ => ph_raw,
        };
        Ok((pw, ph))
    }

    fn ensure_surface(&mut self, w: i32, h: i32) -> Result<HDC> {
        if let Some(s) = &self.surface {
            if s.w == w && s.h == h {
                return Ok(s.dc);
            }
        }
        if let Some(prev) = self.surface.take() {
            self.surface_pool.push(prev);
            if self.surface_pool.len() > 12 {
                self.surface_pool.remove(0);
            }
        }
        if let Some(idx) = self.surface_pool.iter().position(|s| s.w == w && s.h == h) {
            let s = self.surface_pool.remove(idx);
            let dc = s.dc;
            self.surface = Some(s);
            return Ok(dc);
        }
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(windows::core::Error::from(E_FAIL));
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bmp);
            self.surface = Some(Surface {
                dc,
                bmp,
                old,
                w,
                h,
                bits: bits as *mut u8,
            });
            Ok(dc)
        }
    }

    fn ensure_target(&mut self) -> Result<ID2D1DCRenderTarget> {
        if let Some(rt) = &self.rt {
            return Ok(rt.clone());
        }
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = self.d2d.CreateDCRenderTarget(&props)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            if let Some(params) = &self.text_params {
                rt.SetTextRenderingParams(params);
            }
            self.rt = Some(rt.clone());
            Ok(rt)
        }
    }

    pub fn draw(&mut self, scene: &PillScene, w: i32, h: i32) -> Result<HDC> {
        self.ensure_fonts(scene.cfg)?;
        let dc = self.ensure_surface(w, h)?;
        let mut last_err = None;
        for _ in 0..2 {
            let rt = self.ensure_target()?;
            let res = unsafe {
                if let Err(e) = rt.BindDC(
                    dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                ) {
                    Err(e)
                } else {
                    rt.SetDpi(96.0 * scene.scale, 96.0 * scene.scale);
                    rt.BeginDraw();
                    self.paint(&rt, scene, w as f32 / scene.scale, h as f32 / scene.scale);
                    rt.EndDraw(None, None)
                }
            };
            match res {
                Ok(()) => return Ok(dc),
                Err(e) => {
                    self.rt = None;
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| windows::core::Error::from(E_FAIL)))
    }

    fn paint(&self, rt: &ID2D1DCRenderTarget, s: &PillScene, w: f32, h: f32) {
        let Some(fmts) = &self.fmts else { return };
        let m = PillMetrics::compute(s.cfg, s.chips, s.floating, Some(h));
        let pal =
            omnimeter_core::pill_layout::palette_for_config(s.cfg, s.dark, s.hover, s.floating);
        let live = s.live_values();

        unsafe {
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            let Ok(brush) = rt.CreateSolidColorBrush(&rgba(pal.ink, 1.0), None) else {
                return;
            };

            let capsule = rrect(
                m.capsule_x,
                m.capsule_y,
                w - m.capsule_x,
                m.capsule_y + m.capsule_h,
                m.corner_radius,
            );

            if !s.floating && s.hover <= 0.01 && pal.bg_alpha <= 0.01 {
                brush.SetColor(&rgba(pal.bg, 1.0 / 255.0));
                rt.FillRoundedRectangle(&capsule, &brush);
            }

            if s.floating || s.hover > 0.01 || pal.bg_alpha > 0.01 {
                let appearance = s.cfg.pill_appearance;
                if s.floating {
                    let (spread, opacity) = appearance.shadow.style();
                    for layer in (1..=spread).rev() {
                        let d = f32::from(layer);
                        brush.SetColor(&rgba(
                            [0; 3],
                            opacity * (1.0 - d / (f32::from(spread) + 1.0)) / f32::from(spread)
                                * 2.0,
                        ));
                        let shadow = rrect(
                            m.capsule_x - d,
                            m.capsule_y - d,
                            w - m.capsule_x + d,
                            m.capsule_y + m.capsule_h + d,
                            m.corner_radius + d,
                        );
                        rt.FillRoundedRectangle(&shadow, &brush);
                    }
                }
                let opacity = if s.floating {
                    f32::from(appearance.opacity) / 100.0
                } else {
                    1.0
                };
                brush.SetColor(&rgba(pal.bg, pal.bg_alpha * opacity));
                rt.FillRoundedRectangle(&capsule, &brush);
                if !s.floating || appearance.border {
                    brush.SetColor(&rgba(pal.border, pal.border_alpha));
                    rt.DrawRoundedRectangle(
                        &capsule,
                        &brush,
                        if s.floating { 1.0 } else { 0.85 },
                        None,
                    );
                }
                if s.floating && pal.effective_dark && s.cfg.dither_fx && appearance.border {
                    let inner = rrect(
                        m.capsule_x + 0.9,
                        m.capsule_y + 0.9,
                        w - m.capsule_x - 0.9,
                        m.capsule_y + m.capsule_h - 0.9,
                        (m.corner_radius - 0.9).max(1.0),
                    );
                    brush.SetColor(&rgba([255, 255, 255], 0.035));
                    rt.DrawRoundedRectangle(&inner, &brush, 0.75, None);
                }
            }

            let n = m.chips.len();
            if m.inline {
                let mid_y = m.capsule_y + 1.0;
                let mid_h = (m.capsule_h - 2.0).max(16.0);
                for (idx, slot) in m.chips.iter().enumerate() {
                    if slot.chip == MetricChip::Net {
                        self.paint_inline_net(rt, &brush, fmts, s, &pal, &m, slot, mid_y, mid_h);
                    } else {
                        let disp = chip_display(slot.chip, s.cfg, &live, &pal, pal.effective_dark);
                        self.paint_inline_tag(
                            rt,
                            &brush,
                            fmts,
                            slot.x,
                            mid_y,
                            slot.width,
                            mid_h,
                            disp.inline_label,
                            &disp.value,
                            &pal,
                            disp.value_rgb,
                            disp.status_dot_rgb,
                        );
                    }
                    if idx + 1 < n {
                        let dx = (slot.x + slot.width + m.sep_w * 0.5).round() + 0.5;
                        brush.SetColor(&rgba(pal.divider, pal.divider_alpha));
                        rt.DrawLine(
                            pt(dx, m.capsule_y + m.sep_inset_v),
                            pt(dx, m.capsule_y + m.capsule_h - m.sep_inset_v),
                            &brush,
                            0.85,
                            None,
                        );
                    }
                }
            } else {
                let top_y = m.capsule_y + 2.5;
                let row_h = ((m.capsule_h - 5.0) * 0.5).max(10.0);
                for (idx, slot) in m.chips.iter().enumerate() {
                    if slot.chip == MetricChip::Net {
                        self.paint_stacked_net(rt, &brush, fmts, s, &pal, &m, slot, top_y, row_h);
                    } else {
                        let disp = chip_display(slot.chip, s.cfg, &live, &pal, pal.effective_dark);
                        self.paint_badge(
                            rt,
                            &brush,
                            fmts,
                            slot.x,
                            m.capsule_y,
                            &m,
                            slot.width,
                            &disp,
                            &pal,
                        );
                    }
                    if idx + 1 < n {
                        let dx = (slot.x + slot.width + m.sep_w * 0.5).round() + 0.5;
                        brush.SetColor(&rgba(pal.divider, pal.divider_alpha));
                        rt.DrawLine(
                            pt(dx, m.capsule_y + m.sep_inset_v),
                            pt(dx, m.capsule_y + m.capsule_h - m.sep_inset_v),
                            &brush,
                            0.85,
                            None,
                        );
                    }
                }
            }

            if s.alert_active {
                let ramp = heat::ramp(pal.effective_dark);
                brush.SetColor(&rgba(ramp.extreme, 0.95));
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(m.capsule_x + 5.0, m.capsule_y + 5.0),
                        radiusX: 2.1,
                        radiusY: 2.1,
                    },
                    &brush,
                );
            }

            if let Some(frac) = s.limit_fraction {
                let ramp = heat::ramp(pal.effective_dark);
                let col = if frac >= 1.0 {
                    ramp.extreme
                } else if frac >= 0.8 {
                    ramp.heavy
                } else {
                    pal.muted
                };
                let bar_y = m.capsule_y + m.capsule_h - 2.3;
                let bar_h = 1.2;
                let inset = (m.corner_radius * 0.85).max(m.pad_h) + m.capsule_x - 1.0;
                let bw = (w - inset * 2.0).max(12.0);
                brush.SetColor(&rgba(pal.track, pal.track_alpha));
                rt.FillRoundedRectangle(
                    &rrect(inset, bar_y, inset + bw, bar_y + bar_h, 0.6),
                    &brush,
                );
                let fill_w = bw * frac.clamp(0.0, 1.0);
                if fill_w > 1.5 {
                    brush.SetColor(&rgba(col, 0.88));
                    rt.FillRoundedRectangle(
                        &rrect(inset, bar_y, inset + fill_w, bar_y + bar_h, 0.6),
                        &brush,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_arrow(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        cx: f32,
        cy: f32,
        is_up: bool,
        col: [u8; 3],
    ) {
        brush.SetColor(&rgba(col, 0.94));
        let stroke = self.round_stroke.as_ref();
        rt.DrawLine(pt(cx, cy - 2.6), pt(cx, cy + 2.6), brush, 1.25, stroke);
        if is_up {
            rt.DrawLine(
                pt(cx - 2.2, cy - 0.3),
                pt(cx, cy - 2.6),
                brush,
                1.25,
                stroke,
            );
            rt.DrawLine(
                pt(cx + 2.2, cy - 0.3),
                pt(cx, cy - 2.6),
                brush,
                1.25,
                stroke,
            );
        } else {
            rt.DrawLine(
                pt(cx - 2.2, cy + 0.3),
                pt(cx, cy + 2.6),
                brush,
                1.25,
                stroke,
            );
            rt.DrawLine(
                pt(cx + 2.2, cy + 0.3),
                pt(cx, cy + 2.6),
                brush,
                1.25,
                stroke,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_stacked_net(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        fmts: &FontFormats,
        s: &PillScene,
        pal: &PillPalette,
        m: &PillMetrics,
        slot: &pill_layout::ChipSlot,
        top_y: f32,
        row_h: f32,
    ) {
        let up_s = format::speed_with_base(
            s.up.speed,
            s.cfg.unit,
            s.cfg.decimals,
            s.cfg.limits.decimal_gb,
        );
        let dn_s = format::speed_with_base(
            s.down.speed,
            s.cfg.unit,
            s.cfg.decimals,
            s.cfg.limits.decimal_gb,
        );
        let rows = if s.cfg.upload_first {
            [(true, &up_s, s.up), (false, &dn_s, s.down)]
        } else {
            [(false, &dn_s, s.down), (true, &up_s, s.up)]
        };

        for (idx, (is_up, sp, st)) in rows.iter().enumerate() {
            let y = top_y + idx as f32 * row_h;
            let arrow_col = if *is_up {
                pal.up_accent
            } else {
                pal.down_accent
            };
            let text_rgb = animated_speed_color(*st, s.cfg, pal);
            if s.cfg.show_arrows {
                self.paint_arrow(rt, brush, slot.x + 3.5, y + row_h * 0.5, *is_up, arrow_col);
            }
            let vx = slot.x + m.arrow_w;
            if let Ok(l) = self.layout(&sp.value, &fmts.val, slot.net_val_w, row_h) {
                brush.SetColor(&rgba(text_rgb, 0.98));
                rt.DrawTextLayout(pt(vx, y), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            if let Ok(l) = self.layout(sp.unit, &fmts.unit, slot.net_unit_w, row_h) {
                brush.SetColor(&rgba(pal.muted, 0.88));
                rt.DrawTextLayout(
                    pt(
                        vx + slot.net_val_w + pill_layout::STACKED_VAL_UNIT_GAP,
                        y + 0.5,
                    ),
                    &l,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }

        if s.cfg.show_sparkline_in_taskbar {
            let sy = m.capsule_y + (m.capsule_h - m.spark_h) * 0.5;
            self.paint_spark(
                rt,
                brush,
                s,
                slot.net_spark_x,
                sy,
                m.spark_h,
                m.spark_w,
                pal.down_accent,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_inline_net(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        fmts: &FontFormats,
        s: &PillScene,
        pal: &PillPalette,
        m: &PillMetrics,
        slot: &pill_layout::ChipSlot,
        mid_y: f32,
        mid_h: f32,
    ) {
        let up_s = format::speed_with_base(
            s.up.speed,
            s.cfg.unit,
            s.cfg.decimals,
            s.cfg.limits.decimal_gb,
        );
        let dn_s = format::speed_with_base(
            s.down.speed,
            s.cfg.unit,
            s.cfg.decimals,
            s.cfg.limits.decimal_gb,
        );
        let pairs = if s.cfg.upload_first {
            [(true, &up_s, s.up), (false, &dn_s, s.down)]
        } else {
            [(false, &dn_s, s.down), (true, &up_s, s.up)]
        };

        let mut cx = slot.x;
        for (i, (is_up, sp, st)) in pairs.iter().enumerate() {
            let arrow_col = if *is_up {
                pal.up_accent
            } else {
                pal.down_accent
            };
            let text_rgb = animated_speed_color(*st, s.cfg, pal);
            if s.cfg.show_arrows {
                self.paint_arrow(rt, brush, cx + 3.5, mid_y + mid_h * 0.5, *is_up, arrow_col);
                cx += m.arrow_w;
            }
            if let Ok(l) = self.layout(&sp.value, &fmts.inline_val, slot.net_val_w, mid_h) {
                let _ = l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                brush.SetColor(&rgba(text_rgb, 0.98));
                rt.DrawTextLayout(pt(cx, mid_y), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            cx += slot.net_val_w + pill_layout::INLINE_VAL_UNIT_GAP;
            if let Ok(l) = self.layout(sp.unit, &fmts.inline_unit, slot.net_unit_w, mid_h) {
                brush.SetColor(&rgba(pal.muted, 0.88));
                rt.DrawTextLayout(pt(cx, mid_y + 0.5), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            cx += slot.net_unit_w;
            if i == 0 {
                cx += pill_layout::INLINE_PAIR_GAP;
            }
        }

        if s.cfg.show_sparkline_in_taskbar {
            let sy = m.capsule_y + (m.capsule_h - m.spark_h) * 0.5;
            self.paint_spark(
                rt,
                brush,
                s,
                slot.net_spark_x,
                sy,
                m.spark_h,
                m.spark_w,
                pal.down_accent,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_spark(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        s: &PillScene,
        sx: f32,
        sy0: f32,
        sh: f32,
        spark_w: f32,
        line_col: [u8; 3],
    ) {
        let n = s.spark_down.len().min(pill_layout::SPARK_SAMPLE_COUNT);
        let samples: Vec<f32> = s
            .spark_down
            .iter()
            .skip(s.spark_down.len().saturating_sub(n))
            .copied()
            .collect();
        let curve = build_spark_curve(&samples, sx, sy0, spark_w, sh);
        if curve.idle {
            if curve.start.x >= curve.end_x {
                return;
            }
            brush.SetColor(&rgba(line_col, 0.22));
            rt.DrawLine(
                pt(curve.start.x, curve.baseline_y),
                pt(curve.end_x, curve.baseline_y),
                brush,
                1.0,
                self.round_stroke.as_ref(),
            );
            return;
        }

        if let Ok(area_geo) = self.d2d.CreatePathGeometry() {
            if let Ok(sink) = area_geo.Open() {
                sink.BeginFigure(
                    pt(curve.start.x, curve.baseline_y),
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(pt(curve.start.x, curve.start.y));
                for seg in &curve.segments {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(seg.cp1.x, seg.cp1.y),
                        point2: pt(seg.cp2.x, seg.cp2.y),
                        point3: pt(seg.to.x, seg.to.y),
                    });
                }
                sink.AddLine(pt(curve.end_x, curve.baseline_y));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: rgba(line_col, 0.28),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: rgba(line_col, 0.02),
                        },
                    ];
                    if let Ok(stop_col) = rt.CreateGradientStopCollection(
                        &stops,
                        D2D1_GAMMA_2_2,
                        D2D1_EXTEND_MODE_CLAMP,
                    ) {
                        if let Ok(grad) = rt.CreateLinearGradientBrush(
                            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                startPoint: pt(sx, sy0),
                                endPoint: pt(sx, curve.baseline_y),
                            },
                            None,
                            &stop_col,
                        ) {
                            rt.FillGeometry(&area_geo, &grad, None);
                        } else {
                            brush.SetColor(&rgba(line_col, 0.16));
                            rt.FillGeometry(&area_geo, brush, None);
                        }
                    } else {
                        brush.SetColor(&rgba(line_col, 0.16));
                        rt.FillGeometry(&area_geo, brush, None);
                    }
                }
            }
        }

        if let Ok(stroke_geo) = self.d2d.CreatePathGeometry() {
            if let Ok(sink) = stroke_geo.Open() {
                sink.BeginFigure(pt(curve.start.x, curve.start.y), D2D1_FIGURE_BEGIN_HOLLOW);
                for seg in &curve.segments {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(seg.cp1.x, seg.cp1.y),
                        point2: pt(seg.cp2.x, seg.cp2.y),
                        point3: pt(seg.to.x, seg.to.y),
                    });
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    brush.SetColor(&rgba(line_col, 0.92));
                    rt.DrawGeometry(&stroke_geo, brush, 1.35, self.round_stroke.as_ref());
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_inline_tag(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        fmts: &FontFormats,
        x: f32,
        y: f32,
        cw: f32,
        h: f32,
        tag: &str,
        value: &str,
        pal: &PillPalette,
        val_col: [u8; 3],
        dot_col: Option<[u8; 3]>,
    ) {
        let dot_w = if dot_col.is_some() { 6.5 } else { 0.0 };
        if let Some(dot) = dot_col {
            brush.SetColor(&rgba(dot, 0.95));
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(x + 2.2, y + h * 0.5),
                    radiusX: 2.1,
                    radiusY: 2.1,
                },
                brush,
            );
        }
        let mut tag_actual_w = ((cw - dot_w) * 0.40).min(22.0);
        if let Ok(l) = self.layout(tag, &fmts.inline_tag, cw, h) {
            let mut tm = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut tm).is_ok() {
                tag_actual_w = tm.widthIncludingTrailingWhitespace;
            }
            brush.SetColor(&rgba(pal.muted, 0.88));
            rt.DrawTextLayout(
                pt(x + dot_w, y + 0.5),
                &l,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        let val_x = x + dot_w + tag_actual_w + 3.5;
        let val_w = (x + cw - val_x).max(12.0);
        if let Ok(l) = self.layout(value, &fmts.inline_val, val_w, h) {
            brush.SetColor(&rgba(val_col, 0.98));
            rt.DrawTextLayout(pt(val_x, y), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_badge(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        fmts: &FontFormats,
        x: f32,
        capsule_y: f32,
        m: &PillMetrics,
        cw: f32,
        disp: &pill_layout::ChipDisplay,
        pal: &PillPalette,
    ) {
        let badge = m.stacked_badge_layout(disp.bar_fraction.is_some());
        let lbl_y = capsule_y + badge.lbl_y;
        let lbl_h = badge.lbl_h;
        if let Ok(l) = self.layout(disp.label, &fmts.tag, cw, lbl_h) {
            brush.SetColor(&rgba(pal.muted, 0.88));
            rt.DrawTextLayout(pt(x, lbl_y), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        if let (Some(temp), Some(tcol)) = (&disp.temp_text, disp.temp_rgb) {
            if let Ok(l) = self.layout(temp, &fmts.temp, cw, lbl_h) {
                brush.SetColor(&rgba(tcol, 0.92));
                rt.DrawTextLayout(pt(x, lbl_y), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        } else if let Some(dot) = disp.status_dot_rgb {
            brush.SetColor(&rgba(dot, 0.96));
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: pt(x + cw - 3.0, lbl_y + lbl_h * 0.5),
                    radiusX: 2.2,
                    radiusY: 2.2,
                },
                brush,
            );
        }

        let val_y = capsule_y + badge.val_y;
        let val_h = badge.val_h;
        if let Ok(l) = self.layout(&disp.value, &fmts.chip_val, cw + 2.0, val_h) {
            brush.SetColor(&rgba(disp.value_rgb, 0.98));
            rt.DrawTextLayout(pt(x, val_y), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }

        if let Some(frac) = disp.bar_fraction {
            let bw = cw.max(18.0);
            let bh = badge.bar_h;
            let by = capsule_y + badge.bar_y;
            brush.SetColor(&rgba(pal.track, pal.track_alpha));
            rt.FillRoundedRectangle(&rrect(x, by, x + bw, by + bh, 1.1), brush);
            if frac > 0.0 {
                let fw = bw * frac.clamp(0.0, 1.0);
                brush.SetColor(&rgba(disp.accent_rgb, 0.92));
                rt.FillRoundedRectangle(&rrect(x, by, x + fw, by + bh, 1.1), brush);
            }
        }
    }

    fn osd_has_ft_graph(s: &OsdScene) -> bool {
        s.cfg.osd_show_frametime_graph && s.cfg.osd_show_fps && !s.frametimes.is_empty()
    }

    fn osd_segments(s: &OsdScene) -> Vec<(&'static str, String, [u8; 3])> {
        let mut segs: Vec<(&'static str, String, [u8; 3])> = Vec::new();
        if s.cfg.osd_show_fps && s.fps.is_finite() && s.fps > 0.0 {
            let fps_col = if s.fps >= 58.0 {
                [96, 224, 148]
            } else if s.fps >= 30.0 {
                [245, 184, 72]
            } else {
                [255, 108, 108]
            };
            let mut ft = format!("{:.0}", s.fps);
            if s.fps_1pct_low.is_finite() && s.fps_1pct_low > 0.0 {
                ft.push_str(&format!(" · 1% {:.0}", s.fps_1pct_low));
            }
            if s.cfg.osd_show_01pct_low && s.fps_01pct_low.is_finite() && s.fps_01pct_low > 0.0 {
                ft.push_str(&format!(" · 0.1% {:.0}", s.fps_01pct_low));
            }
            if s.frametime_ms.is_finite() && s.frametime_ms > 0.0 {
                ft.push_str(&format!(" · {:.1}ms", s.frametime_ms));
            }
            segs.push(("Present/s", ft, fps_col));
            if s.cfg.osd_show_stutters && s.fps_stutters > 0 {
                segs.push(("STUT", format!("{}", s.fps_stutters), [255, 130, 120]));
            }
        }
        for chip in &s.cfg.osd_chips {
            match chip {
                MetricChip::Cpu => {
                    let val = if !s.cpu_pct.is_finite() {
                        "—".into()
                    } else if s.cpu_temp_c > 0.0 && s.cpu_temp_c.is_finite() {
                        format!("{:.0}% {:.0}°", s.cpu_pct.max(0.0), s.cpu_temp_c)
                    } else {
                        format!("{:.0}%", s.cpu_pct.max(0.0))
                    };
                    segs.push(("CPU", val, [238, 240, 246]));
                }
                MetricChip::Gpu => {
                    let mut val = if s.gpu_pct.is_finite() {
                        format!("{:.0}%", s.gpu_pct.max(0.0))
                    } else {
                        "—".into()
                    };
                    if s.gpu_temp_c > 0.0 && s.gpu_temp_c.is_finite() {
                        val.push_str(&format!(" {:.0}°", s.gpu_temp_c));
                    }
                    if s.gpu_power_w > 0.5 && s.gpu_power_w.is_finite() {
                        val.push_str(&format!(" {:.0}W", s.gpu_power_w));
                    }
                    segs.push(("GPU", val, [202, 166, 255]));
                }
                MetricChip::Ram => {
                    let g = if s.cfg.limits.decimal_gb {
                        1_000_000_000.0
                    } else {
                        1_073_741_824.0
                    };
                    let ram_txt = if s.ram_total_bytes > 0 {
                        let u = s.ram_used_bytes as f64 / g;
                        format!("{u:.1}{}", if s.cfg.limits.decimal_gb { "G" } else { "Gi" })
                    } else {
                        "—".into()
                    };
                    segs.push(("RAM", ram_txt, [122, 188, 255]));
                }
                MetricChip::Net => {
                    let sp = format::speed_with_base(
                        s.down_bps,
                        s.cfg.unit,
                        format::Decimals::One,
                        s.cfg.limits.decimal_gb,
                    );
                    let up = format::speed_with_base(
                        s.up_bps,
                        s.cfg.unit,
                        format::Decimals::One,
                        s.cfg.limits.decimal_gb,
                    );
                    segs.push((
                        "NET",
                        format!("↓{}{} ↑{}{}", sp.value, sp.unit, up.value, up.unit),
                        [118, 224, 174],
                    ));
                }
                MetricChip::Ping => {
                    let val = if s.ping_ms.is_finite() {
                        format!("{:.0}ms", s.ping_ms)
                    } else {
                        "—".into()
                    };
                    segs.push(("PING", val, [245, 194, 102]));
                }
                MetricChip::Disk => {
                    let sp = format::speed_with_base(
                        s.disk_bps as f64,
                        format::UnitMode::Bytes,
                        format::Decimals::One,
                        s.cfg.limits.decimal_gb,
                    );
                    segs.push(("DSK", format!("{}{}", sp.value, sp.unit), [122, 188, 255]));
                }
                MetricChip::Battery => {
                    let val = if s.battery_pct.is_finite() {
                        format!("{:.0}%", s.battery_pct)
                    } else {
                        "—".into()
                    };
                    segs.push(("BAT", val, [118, 224, 174]));
                }
                MetricChip::Focus => {
                    let (tag, val) = if s.focus_active {
                        ("FOC", format::countdown_secs(s.focus_remaining_secs))
                    } else {
                        ("TIME", format::duration_compact(s.screen_secs))
                    };
                    segs.push((tag, val, [238, 240, 246]));
                }
            }
        }
        if s.cfg.osd_show_bottleneck {
            if let Some(kind) =
                bottleneck_badge(s.cpu_pct, s.gpu_pct, s.vram_used_bytes, s.vram_total_bytes)
            {
                let col = match kind {
                    BottleneckKind::Balanced => [118, 224, 174],
                    BottleneckKind::GpuBound => [202, 166, 255],
                    BottleneckKind::CpuBound => [122, 188, 255],
                    BottleneckKind::VramHigh => [255, 118, 118],
                };
                segs.push(("LIMIT", kind.label().to_string(), col));
            }
        }
        segs
    }

    fn measure_osd_segments(
        &self,
        segs: &[(&'static str, String, [u8; 3])],
        has_ft_graph: bool,
    ) -> (Vec<f32>, f32, f32) {
        let mut widths = Vec::with_capacity(segs.len());
        let measure_text = |text: &str, fmt: &IDWriteTextFormat, max_w: f32| -> Option<f32> {
            let l = self.layout(text, fmt, max_w, 24.0).ok()?;
            let mut tm = DWRITE_TEXT_METRICS::default();
            unsafe { l.GetMetrics(&mut tm) }.ok()?;
            Some(tm.widthIncludingTrailingWhitespace)
        };
        for (tag, val, _) in segs {
            let cw = if let Some(fmts) = self.fmts.as_ref() {
                let tw = measure_text(tag, &fmts.inline_tag, 140.0).unwrap_or(28.0);
                let vw = measure_text(val, &fmts.inline_val, 300.0).unwrap_or(38.0);
                (tw + 3.5 + vw + 4.0).max(56.0)
            } else {
                (tag.len() as f32 * 6.5 + val.len() as f32 * 7.2 + 12.0).max(66.0)
            };
            widths.push(cw);
        }
        let gap = 10.0f32;
        let spark_w = if has_ft_graph { 56.0 } else { 0.0 };
        let spark_extra = if has_ft_graph { spark_w + gap } else { 0.0 };
        let total = 22.0
            + widths.iter().sum::<f32>()
            + gap * widths.len().saturating_sub(1) as f32
            + spark_extra;
        (widths, spark_w, total.clamp(150.0, 1220.0))
    }

    unsafe fn paint_osd_frametime_spark(
        &self,
        rt: &ID2D1DCRenderTarget,
        brush: &ID2D1SolidColorBrush,
        frametimes: &[f32],
        p99_ms: f32,
        area: D2D_RECT_F,
        alpha: f32,
    ) {
        let D2D_RECT_F {
            left: x,
            top: y,
            right,
            bottom,
        } = area;
        let w = right - x;
        let h = bottom - y;
        if frametimes.is_empty() || w < 12.0 || h < 8.0 {
            return;
        }
        brush.SetColor(&rgba([255, 255, 255], 0.06 * alpha));
        rt.FillRoundedRectangle(&rrect(x, y, x + w, y + h, 3.0), brush);

        let valid: Vec<f32> = frametimes
            .iter()
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        if valid.is_empty() {
            return;
        }
        let p99_floor = if p99_ms.is_finite() && p99_ms > 0.0 {
            p99_ms
        } else {
            0.0
        };
        let max_ms = valid
            .iter()
            .copied()
            .fold(20.0f32, f32::max)
            .max(p99_floor)
            .clamp(16.7, 100.0);
        let min_ms = 2.0f32;
        let last_ms = *valid.last().unwrap_or(&8.3);
        let col = if last_ms <= 16.7 {
            [96, 224, 148]
        } else if last_ms <= 33.4 {
            [245, 184, 72]
        } else {
            [255, 108, 108]
        };

        let pad = 2.0;
        let inner_w = (w - pad * 2.0).max(4.0);
        let inner_h = (h - pad * 2.0).max(4.0);
        let count = valid.len();
        if count == 1 {
            let py =
                y + h - pad - ((valid[0] - min_ms) / (max_ms - min_ms)).clamp(0.05, 1.0) * inner_h;
            brush.SetColor(&rgba(col, 0.92 * alpha));
            rt.DrawLine(
                pt(x + pad, py),
                pt(x + w - pad, py),
                brush,
                1.35,
                self.round_stroke.as_ref(),
            );
            return;
        }
        if let Ok(geo) = self.d2d.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                for (i, &ms) in valid.iter().enumerate() {
                    let t = i as f32 / (count - 1) as f32;
                    let norm = ((ms - min_ms) / (max_ms - min_ms)).clamp(0.04, 1.0);
                    let px = x + pad + t * inner_w;
                    let py = y + h - pad - norm * inner_h;
                    if i == 0 {
                        sink.BeginFigure(pt(px, py), D2D1_FIGURE_BEGIN_HOLLOW);
                    } else {
                        sink.AddLine(pt(px, py));
                    }
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    brush.SetColor(&rgba(col, 0.95 * alpha));
                    rt.DrawGeometry(&geo, brush, 1.35, self.round_stroke.as_ref());
                }
            }
        }
    }

    /// Renders the Gaming HUD / Performance OSD v2 overlay with optional live FPS, 1% lows, frametime sparkline & bottleneck tag.
    pub fn draw_osd(&mut self, s: &OsdScene, scale: f32) -> Result<(HDC, i32, i32)> {
        self.ensure_fonts(s.cfg)?;
        let has_ft_graph = Self::osd_has_ft_graph(s);
        let segs = Self::osd_segments(s);
        let (seg_ws, spark_raw_w, measured_dip_w) = self.measure_osd_segments(&segs, has_ft_graph);
        let w = (measured_dip_w * scale).ceil() as i32;
        let h = (30.0 * scale).ceil() as i32;
        let dc = self.ensure_surface(w, h)?;
        if self.fmts.is_none() {
            return Ok((dc, w, h));
        }
        let pal = palette_for_config(s.cfg, s.dark, 0.0, true);
        let dip_w = w as f32 / scale;
        let dip_h = h as f32 / scale;
        let alpha = (f32::from(s.cfg.osd_opacity.clamp(25, 100)) / 100.0).clamp(0.25, 1.0);
        let mut last_err = None;
        for _ in 0..2 {
            let rt = self.ensure_target()?;
            let Some(fmts) = self.fmts.as_ref() else {
                return Ok((dc, w, h));
            };
            let res = unsafe {
                if let Err(e) = rt.BindDC(
                    dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                ) {
                    Err(e)
                } else {
                    rt.SetDpi(96.0 * scale, 96.0 * scale);
                    rt.BeginDraw();
                    rt.Clear(Some(&D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }));
                    if let Ok(brush) = rt.CreateSolidColorBrush(&rgba(pal.ink, 1.0), None) {
                        let card = rrect(1.0, 1.0, dip_w - 1.0, dip_h - 1.0, 8.0);
                        brush.SetColor(&rgba([14, 16, 22], alpha * 0.92));
                        rt.FillRoundedRectangle(&card, &brush);
                        brush.SetColor(&rgba([255, 255, 255], 0.14 * alpha));
                        rt.DrawRoundedRectangle(&card, &brush, 0.9, None);

                        let gap = 10.0f32;
                        let extra_slots = usize::from(has_ft_graph);
                        let total_gaps =
                            gap * segs.len().saturating_add(extra_slots).saturating_sub(1) as f32;
                        let avail = (dip_w - 22.0 - total_gaps).max(60.0);
                        let sum_w: f32 = (seg_ws.iter().sum::<f32>() + spark_raw_w).max(1.0);
                        let fit_scale = if sum_w > avail { avail / sum_w } else { 1.0 };
                        let mut x = 11.0;
                        let mut spark_drawn = false;
                        for (idx, ((tag, val, col), cw_raw)) in
                            segs.iter().zip(seg_ws.iter()).enumerate()
                        {
                            let cw = (cw_raw * fit_scale).max(40.0);
                            self.paint_inline_tag(
                                &rt,
                                &brush,
                                fmts,
                                x,
                                4.0,
                                cw,
                                dip_h - 8.0,
                                tag,
                                val,
                                &pal,
                                *col,
                                None,
                            );
                            x += cw + gap;
                            if idx == 0 && has_ft_graph && !spark_drawn {
                                let sw = (spark_raw_w * fit_scale).max(28.0);
                                let area = D2D_RECT_F {
                                    left: x,
                                    top: 7.0,
                                    right: x + sw,
                                    bottom: dip_h - 7.0,
                                };
                                self.paint_osd_frametime_spark(
                                    &rt,
                                    &brush,
                                    s.frametimes,
                                    s.frametime_p99_ms,
                                    area,
                                    alpha,
                                );
                                x += sw + gap;
                                spark_drawn = true;
                            }
                        }
                        if has_ft_graph && !spark_drawn {
                            let sw = (spark_raw_w * fit_scale).max(28.0);
                            let area = D2D_RECT_F {
                                left: x,
                                top: 7.0,
                                right: x + sw,
                                bottom: dip_h - 7.0,
                            };
                            self.paint_osd_frametime_spark(
                                &rt,
                                &brush,
                                s.frametimes,
                                s.frametime_p99_ms,
                                area,
                                alpha,
                            );
                        }
                    }
                    rt.EndDraw(None, None)
                }
            };
            match res {
                Ok(()) => return Ok((dc, w, h)),
                Err(e) => {
                    self.rt = None;
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| windows::core::Error::from(E_FAIL)))
    }

    /// Renders the Hover-to-Expand rich Direct2D flyout card above the taskbar or beside floating pills.
    pub fn draw_hover_flyout(
        &mut self,
        s: &HoverFlyoutScene,
        scale: f32,
    ) -> Result<(HDC, i32, i32)> {
        self.ensure_fonts(s.cfg)?;
        let dip_w = 324.0f32;
        let dip_h = 118.0f32;
        let w = (dip_w * scale).ceil() as i32;
        let h = (dip_h * scale).ceil() as i32;
        let dc = self.ensure_surface(w, h)?;
        if self.fmts.is_none() {
            return Ok((dc, w, h));
        }
        let pal = palette_for_config(s.cfg, s.dark, 0.0, true);
        let ellipsis = |txt: &str, max_chars: usize| -> String {
            if txt.chars().count() <= max_chars {
                txt.to_string()
            } else {
                let mut out: String = txt.chars().take(max_chars.saturating_sub(1)).collect();
                out.push('…');
                out
            }
        };

        let header_left = if s.app_name.is_empty() {
            "Idle Desktop".to_string()
        } else if !s.context.is_empty() {
            ellipsis(&format!("{} — {}", s.app_name, s.context), 32)
        } else {
            ellipsis(s.app_name, 32)
        };
        let mut badge_parts: Vec<&str> = Vec::new();
        if let Some(p) = s.active_preset {
            badge_parts.push(p);
        } else if !s.category.is_empty() {
            badge_parts.push(s.category);
        }
        if s.auto_compacted {
            badge_parts.push("Compact");
        }
        let header_right = badge_parts.join(" · ");

        let top_line = if !s.top_app_name.is_empty() {
            let dn =
                format::speed_short_with_base(s.top_down_bps, s.cfg.unit, s.cfg.limits.decimal_gb);
            let up =
                format::speed_short_with_base(s.top_up_bps, s.cfg.unit, s.cfg.limits.decimal_gb);
            let app_lbl = ellipsis(s.top_app_name, 14);
            let cpu_part = if s.top_cpu_pct.is_finite() {
                format!("{:.0}%", s.top_cpu_pct.max(0.0))
            } else {
                "—".into()
            };
            format!("{app_lbl} · ↓{dn} ↑{up} · {cpu_part}")
        } else {
            "Quiet · no active process burst".into()
        };

        let g_div = if s.cfg.limits.decimal_gb {
            1_000_000_000.0
        } else {
            1_073_741_824.0
        };
        let g_unit = if s.cfg.limits.decimal_gb { "G" } else { "Gi" };
        let cpu_s = if s.cpu_pct.is_finite() {
            if s.cpu_temp_c.is_finite() && s.cpu_temp_c > 0.0 {
                format!("{:.0}%/{:.0}°", s.cpu_pct.max(0.0), s.cpu_temp_c)
            } else {
                format!("{:.0}%", s.cpu_pct.max(0.0))
            }
        } else {
            "—".into()
        };
        let gpu_s = if s.gpu_pct.is_finite() {
            if s.gpu_temp_c.is_finite() && s.gpu_temp_c > 0.0 {
                format!("{:.0}%/{:.0}°", s.gpu_pct.max(0.0), s.gpu_temp_c)
            } else {
                format!("{:.0}%", s.gpu_pct.max(0.0))
            }
        } else {
            "—".into()
        };
        let ram_s = if s.ram_total_bytes > 0 {
            format!(
                "{:.1}/{:.0}{}",
                s.ram_used_bytes as f64 / g_div,
                s.ram_total_bytes as f64 / g_div,
                g_unit
            )
        } else {
            "—".into()
        };
        let sys_line = format!("CPU {cpu_s} · GPU {gpu_s} · RAM {ram_s}");

        let ping_s = if s.ping_ms.is_finite() {
            if s.dns_rtt_ms.is_finite() && s.dns_rtt_ms > 0.0 {
                format!("{:.0}ms (DNS {:.0}ms)", s.ping_ms, s.dns_rtt_ms)
            } else {
                format!("{:.0}ms", s.ping_ms)
            }
        } else {
            "Offline".into()
        };
        let pwr_s = if s.has_battery {
            if s.battery_pct.is_finite() {
                if !s.ac_online && s.battery_watts.is_finite() && s.battery_watts < -0.5 {
                    format!("Bat {:.0}% ({:.1}W)", s.battery_pct, -s.battery_watts)
                } else if s.ac_online {
                    format!("Bat {:.0}% AC", s.battery_pct)
                } else {
                    format!("Bat {:.0}%", s.battery_pct)
                }
            } else {
                "Bat —".into()
            }
        } else {
            "AC Power".into()
        };
        let foc_s = if s.focus_active {
            format!("Focus {}", format::countdown_secs(s.focus_remaining_secs))
        } else {
            format!("Screen {}", format::duration_compact(s.screen_secs))
        };
        let link_line = format!("{ping_s} · {pwr_s} · {foc_s}");

        let mut last_err = None;
        for _ in 0..2 {
            let rt = self.ensure_target()?;
            let Some(fmts) = self.fmts.as_ref() else {
                return Ok((dc, w, h));
            };
            let res = unsafe {
                if let Err(e) = rt.BindDC(
                    dc,
                    &RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                ) {
                    Err(e)
                } else {
                    rt.SetDpi(96.0 * scale, 96.0 * scale);
                    rt.BeginDraw();
                    rt.Clear(Some(&D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }));
                    if let Ok(brush) = rt.CreateSolidColorBrush(&rgba(pal.ink, 1.0), None) {
                        let card = rrect(2.0, 2.0, dip_w - 2.0, dip_h - 2.0, 10.0);
                        brush.SetColor(&rgba(pal.bg, 0.96));
                        rt.FillRoundedRectangle(&card, &brush);
                        brush.SetColor(&rgba(pal.border, pal.border_alpha.max(0.24)));
                        rt.DrawRoundedRectangle(&card, &brush, 1.0, None);
                        if pal.effective_dark {
                            brush.SetColor(&rgba([255, 255, 255], 0.04));
                            rt.DrawRoundedRectangle(
                                &rrect(3.0, 3.0, dip_w - 3.0, dip_h - 3.0, 9.0),
                                &brush,
                                0.75,
                                None,
                            );
                        }

                        // Header dot + Active app/context + right preset badge
                        brush.SetColor(&rgba(pal.down_accent, 0.95));
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(16.0, 21.0),
                                radiusX: 3.0,
                                radiusY: 3.0,
                            },
                            &brush,
                        );
                        if let Ok(l) = self.layout(&header_left, &fmts.inline_val, 206.0, 18.0) {
                            brush.SetColor(&rgba(pal.ink, 0.98));
                            rt.DrawTextLayout(
                                pt(24.0, 12.0),
                                &l,
                                &brush,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                            );
                        }
                        if !header_right.is_empty() {
                            if let Ok(l) = self.layout(&header_right, &fmts.temp, 86.0, 18.0) {
                                brush.SetColor(&rgba(pal.up_accent, 0.95));
                                rt.DrawTextLayout(
                                    pt(dip_w - 98.0, 12.0),
                                    &l,
                                    &brush,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                );
                            }
                        }

                        brush.SetColor(&rgba(pal.divider, pal.divider_alpha.max(0.2)));
                        rt.DrawLine(pt(12.0, 34.0), pt(dip_w - 12.0, 34.0), &brush, 0.85, None);

                        let paint_row = |y: f32, tag: &str, text: &str, col: [u8; 3]| {
                            if let Ok(tl) = self.layout(tag, &fmts.inline_tag, 38.0, 18.0) {
                                brush.SetColor(&rgba(pal.muted, 0.90));
                                rt.DrawTextLayout(
                                    pt(13.0, y),
                                    &tl,
                                    &brush,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                );
                            }
                            if let Ok(vl) = self.layout(
                                &ellipsis(text, 52),
                                &fmts.inline_val,
                                dip_w - 64.0,
                                18.0,
                            ) {
                                brush.SetColor(&rgba(col, 0.95));
                                rt.DrawTextLayout(
                                    pt(52.0, y),
                                    &vl,
                                    &brush,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                );
                            }
                        };
                        paint_row(40.0, "TOP", &top_line, pal.ink);
                        paint_row(64.0, "SYS", &sys_line, pal.ink);
                        paint_row(88.0, "LINK", &link_line, pal.muted);
                    }
                    rt.EndDraw(None, None)
                }
            };
            match res {
                Ok(()) => return Ok((dc, w, h)),
                Err(e) => {
                    self.rt = None;
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| windows::core::Error::from(E_FAIL)))
    }
}

impl Drop for PillRenderer {
    fn drop(&mut self) {
        self.fmts = None;
        self.bundled_fonts = None;
        if let Some(loader) = self._mem_loader.take() {
            if let Ok(base) = loader.cast::<IDWriteFontFileLoader>() {
                unsafe {
                    let _ = self.dw.UnregisterFontFileLoader(&base);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnimeter_core::config::{MeterLayout, FONT_CHOICES};

    #[test]
    fn bundled_fonts_and_render_smoke() {
        let mut r = PillRenderer::new().expect("create PillRenderer");
        assert!(
            r.bundled_fonts
                .as_ref()
                .is_some_and(|c| has_family(c, fonts::UI_FONT_FAMILY)
                    && has_family(c, fonts::MONO_FONT_FAMILY)),
            "Inter and JetBrains Mono must register in DirectWrite memory collection"
        );

        let spark: VecDeque<f32> = [
            12_000.0, 48_000.0, 220_000.0, 950_000.0, 420_000.0, 140_000.0, 620_000.0, 880_000.0,
            310_000.0, 80_000.0, 180_000.0, 520_000.0,
        ]
        .into_iter()
        .collect();

        for font_choice in FONT_CHOICES {
            for layout in [MeterLayout::Stacked, MeterLayout::Inline] {
                let cfg = Config {
                    font: font_choice.into(),
                    layout,
                    chips: vec![
                        MetricChip::Net,
                        MetricChip::Cpu,
                        MetricChip::Ram,
                        MetricChip::Gpu,
                        MetricChip::Ping,
                    ],
                    ..Default::default()
                };
                let (w, h) = r
                    .measure(&cfg, &cfg.chips, true, 1.25, None)
                    .expect("measure");
                assert!(w > 80 && h > 24);
                let scene = PillScene {
                    cfg: &cfg,
                    chips: &cfg.chips,
                    down: RowState {
                        speed: 1_450_000.0,
                        ..Default::default()
                    },
                    up: RowState {
                        speed: 92_000.0,
                        ..Default::default()
                    },
                    ping_ms: 16.0,
                    cpu_pct: 14.0,
                    cpu_temp_c: 52.0,
                    ram_used_gb: 6.4,
                    ram_total_gb: 16.0,
                    ram_used_bytes: 0,
                    ram_total_bytes: 0,
                    gpu_pct: 22.0,
                    gpu_temp_c: 48.0,
                    disk_bps: 3_200_000.0,
                    battery_pct: 92.0,
                    fps: f32::NAN,
                    screen_secs: 3720,
                    focus_active: false,
                    focus_remaining_secs: 0,
                    focus_total_secs: 0,
                    daily_screen_limit_secs: 0,
                    tracking_paused: false,
                    alert_active: false,
                    limit_fraction: Some(0.35),
                    spark_down: &spark,
                    dark: true,
                    floating: true,
                    hover: 0.0,
                    scale: 1.25,
                };
                r.draw(&scene, w, h).expect("draw pill");
                let surface = r.surface.as_ref().expect("dib surface");
                let px = unsafe { std::slice::from_raw_parts(surface.bits, (w * h * 4) as usize) };
                assert!(
                    px.iter().skip(3).step_by(4).any(|&a| a > 200),
                    "expected opaque rendered pixels"
                );
            }
        }
    }

    #[test]
    fn inline_bits_85pt_metrics_never_clip_or_collide() {
        let mut r = PillRenderer::new().expect("create PillRenderer");
        let spark: VecDeque<f32> = [10_000.0, 64_000.0, 240_000.0].into_iter().collect();
        for font_choice in FONT_CHOICES {
            let cfg = Config {
                font: font_choice.into(),
                font_size: 8.5,
                layout: MeterLayout::Inline,
                unit: format::UnitMode::Bits,
                chips: vec![
                    MetricChip::Net,
                    MetricChip::Ping,
                    MetricChip::Cpu,
                    MetricChip::Ram,
                    MetricChip::Disk,
                ],
                ..Default::default()
            };
            let (w, h) = r
                .measure(&cfg, &cfg.chips, true, 1.0, None)
                .expect("measure");
            let m = PillMetrics::compute(&cfg, &cfg.chips, true, None);
            let fmts = r.fmts.as_ref().expect("fonts");

            let measure_w = |txt: &str, fmt: &IDWriteTextFormat| -> f32 {
                let l = r.layout(txt, fmt, 200.0, 24.0).expect("layout");
                let mut tm = DWRITE_TEXT_METRICS::default();
                unsafe { l.GetMetrics(&mut tm) }.expect("metrics");
                tm.widthIncludingTrailingWhitespace
            };

            let net_slot = &m.chips[0];
            assert!(
                measure_w("88.8", &fmts.inline_val) <= net_slot.net_val_w + 0.5,
                "inline Net value overflowed in {font_choice}"
            );
            assert!(
                measure_w("Kbps", &fmts.inline_unit) <= net_slot.net_unit_w + 0.5
                    && measure_w("MB/s", &fmts.inline_unit) <= net_slot.net_unit_w + 0.5,
                "inline Net unit overflowed in {font_choice}"
            );
            assert!(
                measure_w("RAM", &fmts.inline_tag) + 3.5 + measure_w("15.9G", &fmts.inline_val)
                    <= m.chips[3].width + 0.5,
                "inline RAM overflowed in {font_choice}"
            );
            assert!(
                6.5 + measure_w("RTT", &fmts.inline_tag)
                    + 3.5
                    + measure_w("120ms", &fmts.inline_val)
                    <= m.chips[1].width + 0.5,
                "inline Ping overflowed in {font_choice}"
            );
            assert!(
                measure_w("DSK", &fmts.inline_tag) + 3.5 + measure_w("88.8MB/s", &fmts.inline_val)
                    <= m.chips[4].width + 0.5,
                "inline Disk overflowed in {font_choice}"
            );

            let scene = PillScene {
                cfg: &cfg,
                chips: &cfg.chips,
                down: RowState {
                    speed: 12_500_000.0,
                    ..Default::default()
                },
                up: RowState {
                    speed: 1_250_000.0,
                    ..Default::default()
                },
                ping_ms: 120.0,
                cpu_pct: 99.0,
                cpu_temp_c: 70.0,
                ram_used_gb: 15.9,
                ram_total_gb: 32.0,
                ram_used_bytes: 0,
                ram_total_bytes: 0,
                gpu_pct: 55.0,
                gpu_temp_c: 62.0,
                disk_bps: 88_800_000.0,
                battery_pct: 80.0,
                fps: f32::NAN,
                screen_secs: 3720,
                focus_active: false,
                focus_remaining_secs: 0,
                focus_total_secs: 0,
                daily_screen_limit_secs: 0,
                tracking_paused: false,
                alert_active: false,
                limit_fraction: None,
                spark_down: &spark,
                dark: true,
                floating: true,
                hover: 0.0,
                scale: 1.0,
            };
            r.draw(&scene, w, h).expect("draw 8.5pt inline bits");
        }
    }

    #[test]
    fn osd_all_chips_measure_and_draw_without_clipping() {
        let mut r = PillRenderer::new().expect("create PillRenderer");
        let cfg = Config {
            osd_show_fps: true,
            osd_chips: vec![
                MetricChip::Cpu,
                MetricChip::Gpu,
                MetricChip::Ram,
                MetricChip::Net,
                MetricChip::Ping,
                MetricChip::Disk,
                MetricChip::Battery,
                MetricChip::Focus,
            ],
            ..Default::default()
        };
        let scene = OsdScene {
            cfg: &cfg,
            fps: 120.0,
            frametime_ms: 8.3,
            fps_1pct_low: 98.0,
            fps_01pct_low: 72.0,
            frametime_p99_ms: 10.2,
            fps_stutters: 2,
            frametimes: &[8.1, 8.3, 9.5, 8.4, 11.2, 8.2],
            cpu_pct: 48.0,
            cpu_temp_c: 64.0,
            gpu_pct: 82.0,
            gpu_temp_c: 71.0,
            gpu_power_w: 185.0,
            vram_used_bytes: 4_200_000_000,
            vram_total_bytes: 8_589_934_592,
            ram_used_bytes: 18_200_000_000,
            ram_total_bytes: 34_359_738_368,
            disk_bps: 42_500_000.0,
            battery_pct: 88.0,
            down_bps: 125_000_000.0,
            up_bps: 24_500_000.0,
            ping_ms: 14.0,
            screen_secs: 7_320,
            focus_active: false,
            focus_remaining_secs: 0,
            dark: true,
        };
        let segs = PillRenderer::osd_segments(&scene);
        assert!(segs[0].1.contains("1% 98"));
        assert!(segs
            .iter()
            .any(|(tag, val, _)| *tag == "LIMIT" && val == "Balanced"));
        let (_, w, h) = r.draw_osd(&scene, 1.25).expect("draw_osd");
        assert!(
            w > 600 && h >= 36,
            "OSD width {w}x{h} should expand cleanly for all chips"
        );
    }

    #[test]
    fn hover_flyout_card_draws_cleanly() {
        let mut r = PillRenderer::new().expect("create PillRenderer");
        let cfg = Config::default();
        let fly = HoverFlyoutScene {
            cfg: &cfg,
            app_name: "Brave",
            context: "GitHub — OmniMeter",
            category: "Work & Dev",
            top_app_name: "brave.exe",
            top_down_bps: 14_200_000.0,
            top_up_bps: 820_000.0,
            top_cpu_pct: 12.5,
            cpu_pct: 28.0,
            cpu_temp_c: 58.0,
            gpu_pct: 19.0,
            gpu_temp_c: 49.0,
            ram_used_bytes: 12_400_000_000,
            ram_total_bytes: 34_359_738_368,
            ping_ms: 14.0,
            dns_rtt_ms: 8.0,
            has_battery: true,
            battery_pct: 82.0,
            battery_watts: -11.5,
            ac_online: false,
            screen_secs: 5400,
            focus_active: false,
            focus_remaining_secs: 0,
            active_preset: Some("Dev Workstation"),
            auto_compacted: true,
            dark: true,
        };
        let (_, w, h) = r.draw_hover_flyout(&fly, 1.0).expect("draw_hover_flyout");
        assert!(w >= 300 && h >= 110);
    }

    fn export_surface_rgba(path: &std::path::Path, r: &PillRenderer, w: i32, h: i32) {
        let surface = r.surface.as_ref().expect("dib surface");
        let n = (w as usize) * (h as usize) * 4;
        // SAFETY: `surface` owns a top-down `w * h * 4` byte DIB buffer initialized by Direct2D.
        let bgra = unsafe { std::slice::from_raw_parts(surface.bits, n) };
        let mut out = Vec::with_capacity(8 + n);
        out.extend_from_slice(&(w as u32).to_le_bytes());
        out.extend_from_slice(&(h as u32).to_le_bytes());
        for &[b, g, red, a] in bgra.as_chunks::<4>().0 {
            if a == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                out.extend_from_slice(&[red, g, b, 255]);
            } else {
                let af = f32::from(a);
                let ur = (f32::from(red) * 255.0 / af).round().clamp(0.0, 255.0) as u8;
                let ug = (f32::from(g) * 255.0 / af).round().clamp(0.0, 255.0) as u8;
                let ub = (f32::from(b) * 255.0 / af).round().clamp(0.0, 255.0) as u8;
                out.extend_from_slice(&[ur, ug, ub, a]);
            }
        }
        std::fs::write(path, out).expect("write rgba frame");
    }

    #[test]
    #[ignore]
    fn export_direct2d_showcase_frames() {
        let Ok(out_dir) = std::env::var("OMNIMETER_SHOWCASE_OUT") else {
            return;
        };
        let dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&dir).expect("create showcase dir");
        let mut r = PillRenderer::new().expect("create PillRenderer");
        let spark: VecDeque<f32> = [
            1.4e6, 3.8e6, 12.2e6, 24.5e6, 18.1e6, 9.4e6, 28.0e6, 46.8e6, 41.2e6, 33.6e6, 21.8e6,
            44.2e6, 49.5e6, 39.0e6,
        ]
        .into_iter()
        .collect();

        let render_pill = |r: &mut PillRenderer,
                           name: &str,
                           cfg: &Config,
                           down_bps: f64,
                           up_bps: f64,
                           ping_ms: f32,
                           cpu_pct: f32,
                           cpu_temp_c: f32,
                           gpu_pct: f32,
                           gpu_temp_c: f32,
                           disk_bps: f32,
                           focus_active: bool,
                           dark: bool| {
            let (w, h) = r
                .measure(cfg, &cfg.chips, true, 2.0, None)
                .expect("measure showcase pill");
            let scene = PillScene {
                cfg,
                chips: &cfg.chips,
                down: RowState {
                    speed: down_bps,
                    ..Default::default()
                },
                up: RowState {
                    speed: up_bps,
                    ..Default::default()
                },
                ping_ms,
                cpu_pct,
                cpu_temp_c,
                ram_used_gb: 16.4,
                ram_total_gb: 32.0,
                ram_used_bytes: 17_609_365_914,
                ram_total_bytes: 34_359_738_368,
                gpu_pct,
                gpu_temp_c,
                disk_bps,
                battery_pct: 82.0,
                fps: f32::NAN,
                screen_secs: 4 * 3600 + 18 * 60,
                focus_active,
                focus_remaining_secs: if focus_active { 23 * 60 + 45 } else { 0 },
                focus_total_secs: if focus_active { 25 * 60 } else { 0 },
                daily_screen_limit_secs: 8 * 3600,
                tracking_paused: false,
                alert_active: false,
                limit_fraction: Some(0.32),
                spark_down: &spark,
                dark,
                floating: true,
                hover: 0.0,
                scale: 2.0,
            };
            r.draw(&scene, w, h).expect("draw showcase pill");
            export_surface_rgba(&dir.join(format!("{name}.rgba")), r, w, h);
        };

        let mut stacked = Config {
            theme: omnimeter_core::config::ThemePreset::ObsidianDither,
            layout: MeterLayout::Stacked,
            chips: vec![
                MetricChip::Net,
                MetricChip::Cpu,
                MetricChip::Ram,
                MetricChip::Gpu,
                MetricChip::Disk,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-stacked",
            &stacked,
            46_800_000.0,
            6_400_000.0,
            11.0,
            24.0,
            58.0,
            38.0,
            55.0,
            18_400_000.0,
            false,
            true,
        );

        let inline_cyber = Config {
            theme: omnimeter_core::config::ThemePreset::CyberHud,
            layout: MeterLayout::Inline,
            pill_appearance: omnimeter_core::config::PillAppearance {
                shape: omnimeter_core::config::PillShape::Capsule,
                ..Default::default()
            },
            chips: vec![
                MetricChip::Net,
                MetricChip::Ping,
                MetricChip::Cpu,
                MetricChip::Ram,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-capsule-inline",
            &inline_cyber,
            28_400_000.0,
            2_100_000.0,
            11.0,
            18.0,
            53.0,
            19.0,
            49.0,
            0.0,
            false,
            true,
        );

        let cyber_stacked = Config {
            theme: omnimeter_core::config::ThemePreset::CyberHud,
            layout: MeterLayout::Stacked,
            chips: vec![
                MetricChip::Net,
                MetricChip::Ping,
                MetricChip::Cpu,
                MetricChip::Gpu,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-cyberhud",
            &cyber_stacked,
            68_400_000.0,
            9_200_000.0,
            9.0,
            34.0,
            62.0,
            45.0,
            58.0,
            0.0,
            false,
            true,
        );

        let aurora = Config {
            theme: omnimeter_core::config::ThemePreset::AuroraTeal,
            layout: MeterLayout::Stacked,
            chips: vec![
                MetricChip::Net,
                MetricChip::Cpu,
                MetricChip::Ram,
                MetricChip::Focus,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-aurora-teal",
            &aurora,
            14_600_000.0,
            1_400_000.0,
            13.0,
            22.0,
            54.0,
            16.0,
            48.0,
            0.0,
            true,
            true,
        );

        let crimson = Config {
            theme: omnimeter_core::config::ThemePreset::CrimsonNoir,
            layout: MeterLayout::Stacked,
            chips: vec![
                MetricChip::Net,
                MetricChip::Cpu,
                MetricChip::Gpu,
                MetricChip::Disk,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-crimson-noir",
            &crimson,
            94_200_000.0,
            11_400_000.0,
            18.0,
            84.0,
            79.0,
            91.0,
            76.0,
            410_000_000.0,
            false,
            true,
        );

        let amber = Config {
            theme: omnimeter_core::config::ThemePreset::SolarAmber,
            layout: MeterLayout::Stacked,
            chips: vec![
                MetricChip::Net,
                MetricChip::Cpu,
                MetricChip::Battery,
                MetricChip::Focus,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-amber-focus",
            &amber,
            8_400_000.0,
            920_000.0,
            14.0,
            19.0,
            56.0,
            12.0,
            47.0,
            0.0,
            false,
            true,
        );

        let light = Config {
            theme: omnimeter_core::config::ThemePreset::FluentLight,
            layout: MeterLayout::Inline,
            pill_appearance: omnimeter_core::config::PillAppearance {
                shape: omnimeter_core::config::PillShape::Capsule,
                ..Default::default()
            },
            chips: vec![
                MetricChip::Net,
                MetricChip::Ping,
                MetricChip::Cpu,
                MetricChip::Ram,
            ],
            ..Default::default()
        };
        render_pill(
            &mut r,
            "pill-fluent-light",
            &light,
            22_800_000.0,
            3_100_000.0,
            12.0,
            16.0,
            51.0,
            14.0,
            46.0,
            0.0,
            false,
            false,
        );

        stacked.pill_grouping = omnimeter_core::config::PillGrouping::Separate;
        stacked.pill_appearance.shape = omnimeter_core::config::PillShape::Capsule;
        for (tag, chip) in [
            ("pill-sep-net", MetricChip::Net),
            ("pill-sep-rtt", MetricChip::Ping),
            ("pill-sep-cpu", MetricChip::Cpu),
            ("pill-sep-ram", MetricChip::Ram),
        ] {
            stacked.chips = vec![chip];
            render_pill(
                &mut r,
                tag,
                &stacked,
                24_800_000.0,
                3_200_000.0,
                11.0,
                21.0,
                55.0,
                36.0,
                53.0,
                0.0,
                false,
                true,
            );
        }

        let osd_cfg = Config {
            osd_show_fps: true,
            osd_show_01pct_low: true,
            osd_show_stutters: true,
            osd_show_frametime_graph: true,
            osd_show_bottleneck: true,
            osd_chips: vec![
                MetricChip::Cpu,
                MetricChip::Gpu,
                MetricChip::Ram,
                MetricChip::Ping,
                MetricChip::Net,
            ],
            ..Default::default()
        };
        let frametimes: Vec<f32> = vec![
            6.9, 7.0, 7.1, 7.0, 7.2, 6.8, 7.0, 8.6, 7.1, 7.0, 6.9, 7.0, 7.3, 7.0, 6.9, 7.1, 7.0,
            9.2, 7.1, 7.0, 6.9, 7.0, 7.1, 7.0,
        ];
        let oscene = OsdScene {
            cfg: &osd_cfg,
            fps: 142.0,
            frametime_ms: 7.0,
            fps_1pct_low: 118.0,
            fps_01pct_low: 94.0,
            frametime_p99_ms: 8.8,
            fps_stutters: 1,
            frametimes: &frametimes,
            cpu_pct: 48.0,
            cpu_temp_c: 62.0,
            gpu_pct: 84.0,
            gpu_temp_c: 71.0,
            gpu_power_w: 185.0,
            vram_used_bytes: 5_200_000_000,
            vram_total_bytes: 8_589_934_592,
            ram_used_bytes: 19_542_100_000,
            ram_total_bytes: 34_359_738_368,
            disk_bps: 28_000_000.0,
            battery_pct: 84.0,
            down_bps: 42_600_000.0,
            up_bps: 6_800_000.0,
            ping_ms: 13.0,
            screen_secs: 8_280,
            focus_active: false,
            focus_remaining_secs: 0,
            dark: true,
        };
        let (_, ow, oh) = r.draw_osd(&oscene, 2.0).expect("draw showcase osd");
        export_surface_rgba(&dir.join("gaming-osd-v2.rgba"), &r, ow, oh);

        let fly_cfg = Config::default();
        let fly = HoverFlyoutScene {
            cfg: &fly_cfg,
            app_name: "Brave",
            context: "GitHub — OmniMeter",
            category: "Work & Dev",
            top_app_name: "brave.exe",
            top_down_bps: 14_200_000.0,
            top_up_bps: 820_000.0,
            top_cpu_pct: 12.5,
            cpu_pct: 28.0,
            cpu_temp_c: 58.0,
            gpu_pct: 19.0,
            gpu_temp_c: 49.0,
            ram_used_bytes: 13_314_398_618,
            ram_total_bytes: 34_359_738_368,
            ping_ms: 14.0,
            dns_rtt_ms: 8.0,
            has_battery: true,
            battery_pct: 82.0,
            battery_watts: -11.5,
            ac_online: false,
            screen_secs: 8_280,
            focus_active: true,
            focus_remaining_secs: 23 * 60 + 45,
            active_preset: Some("Dev Workstation"),
            auto_compacted: false,
            dark: true,
        };
        let (_, fw, fh) = r
            .draw_hover_flyout(&fly, 2.0)
            .expect("draw showcase flyout");
        export_surface_rgba(&dir.join("pill-hover-flyout.rgba"), &r, fw, fh);
    }
}
