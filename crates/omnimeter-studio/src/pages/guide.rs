use super::{
    eff_viewport_w, section_heading, segmented_tabs, GuideSection, SegSize, SettingsSection,
};
use crate::brand::tabular_nums;
use crate::ui::accent_icon;
use crate::{
    hairline_panel, inset_well, meta_chip, page_header_for, page_spacing, OmniStudio,
    STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, img, px, rems, AnyElement, App, Context, Div, Hsla, IntoElement, ParentElement,
    RenderImage, Role, Styled,
};
use omnimeter_core::config::{OsdShortcut, PaletteShortcut, Placement};
use omnimeter_ipc::shm::{
    StudioPage, HOTKEY_OSD_UNAVAILABLE, HOTKEY_PALETTE_UNAVAILABLE, VALID_THERMAL,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum AtlasImage {
    LiveMonitor,
    AppsProcesses,
    SystemHealth,
    UsageHistory,
    ScreenTime,
    NetworkPing,
    PillStudio,
    CommandHud,
    GamingOsd,
    PillStacked,
    PillCapsuleInline,
}

fn decode_preview_png(bytes: &[u8], max_w: u32) -> Option<(Arc<RenderImage>, u32, u32)> {
    let source = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let mut pixels = source.into_rgba8();
    let (w, h) = pixels.dimensions();
    if w > max_w && w > 0 {
        let nh = ((u64::from(h) * u64::from(max_w)) / u64::from(w)).max(1) as u32;
        pixels = image::imageops::resize(&pixels, max_w, nh, image::imageops::FilterType::Triangle);
    }
    let (rw, rh) = pixels.dimensions();
    for pixel in pixels.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let premultiply = |c| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        pixel.0 = [premultiply(b), premultiply(g), premultiply(r), a];
    }
    Some((
        Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            pixels
        )])),
        rw,
        rh,
    ))
}

enum AtlasSlot {
    Loading,
    Ready(Option<(Arc<RenderImage>, u32, u32)>),
}

static ATLAS_IMAGE_CACHE: OnceLock<Mutex<HashMap<AtlasImage, AtlasSlot>>> = OnceLock::new();

impl AtlasImage {
    fn source_spec(self) -> (&'static [u8], u32) {
        match self {
            Self::LiveMonitor => (
                include_bytes!("../../../../assets/screenshots/live-monitor.png"),
                760,
            ),
            Self::AppsProcesses => (
                include_bytes!("../../../../assets/screenshots/apps-processes.png"),
                760,
            ),
            Self::SystemHealth => (
                include_bytes!("../../../../assets/screenshots/system-health.png"),
                760,
            ),
            Self::UsageHistory => (
                include_bytes!("../../../../assets/screenshots/usage-history.png"),
                760,
            ),
            Self::ScreenTime => (
                include_bytes!("../../../../assets/screenshots/screen-time.png"),
                760,
            ),
            Self::NetworkPing => (
                include_bytes!("../../../../assets/screenshots/network-ping.png"),
                760,
            ),
            Self::PillStudio => (
                include_bytes!("../../../../assets/screenshots/pill-studio.png"),
                760,
            ),
            Self::CommandHud => (
                include_bytes!("../../../../assets/screenshots/command-hud.png"),
                760,
            ),
            Self::GamingOsd => (
                include_bytes!("../../../../assets/screenshots/gaming-osd.png"),
                480,
            ),
            Self::PillStacked => (
                include_bytes!("../../../../assets/screenshots/pill-stacked.png"),
                420,
            ),
            Self::PillCapsuleInline => (
                include_bytes!("../../../../assets/screenshots/pill-capsule-inline.png"),
                420,
            ),
        }
    }

    fn preview_async(self, cx: &Context<OmniStudio>) -> Option<(Arc<RenderImage>, u32, u32)> {
        let cache = ATLAS_IMAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut should_spawn = false;
        if let Ok(mut guard) = cache.lock() {
            match guard.get(&self) {
                Some(AtlasSlot::Ready(img)) => return img.clone(),
                Some(AtlasSlot::Loading) => return None,
                None => {
                    guard.insert(self, AtlasSlot::Loading);
                    should_spawn = true;
                }
            }
        }
        if should_spawn {
            cx.spawn(async move |this, cx| {
                let decoded = cx
                    .background_spawn(async move {
                        let (bytes, max_w) = self.source_spec();
                        decode_preview_png(bytes, max_w)
                    })
                    .await;
                if let Ok(mut guard) = cache.lock() {
                    guard.insert(self, AtlasSlot::Ready(decoded));
                }
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        None
    }
}

pub(crate) struct TourStep {
    pub(crate) page: StudioPage,
    pub(crate) icon: IconName,
    pub(crate) badge: &'static str,
    pub(crate) title: &'static str,
    pub(crate) summary: &'static str,
    pub(crate) bullets: &'static [&'static str],
    pub(crate) tip: &'static str,
}

pub(crate) const TOUR_STEPS: [TourStep; 9] = [
    TourStep {
        page: StudioPage::Overview,
        icon: IconName::Zap,
        badge: "Welcome",
        title: "Meet OmniMeter Studio",
        summary: "Your all-in-one local Windows telemetry, hardware sensor, network, and PC screen time command center.",
        bullets: &[
            "100% local on your PC — telemetry and Screen Time stay in SQLite, with zero cloud uploads.",
            "Split architecture: a tiny background agent keeps taskbar/pill telemetry alive even when Studio is closed.",
            "Quiet out of the box: all background toast alerts start muted until you enable the ones you want.",
        ],
        tip: "Replay this tour anytime via the Guide button (?) in the title bar or by pressing F1.",
    },
    TourStep {
        page: StudioPage::Overview,
        icon: IconName::Activity,
        badge: "Ctrl+1 · Live Monitor",
        title: "Real-Time Telemetry & Spike Pinning",
        summary: "Watch live 1 Hz Download/Upload speed alongside CPU, RAM, and GPU execution on dual synchronized charts.",
        bullets: &[
            "Switch resolution windows across 1m, 5m, 15m, and 1h using live memory + SQLite history.",
            "Click or drag across the throughput chart (or use Left/Right + Enter) to pin a spike and see which apps moved data then.",
            "Use Trim Working Sets (EmptyWorkingSet) when needed to shed idle process pages without closing apps.",
        ],
        tip: "Press Space on Live Monitor or Apps & Processes to pause and inspect frozen spikes.",
    },
    TourStep {
        page: StudioPage::Activity,
        icon: IconName::Layers,
        badge: "Ctrl+2 · Apps & Processes",
        title: "Grouped Apps, Processes & Services",
        summary: "See both per-application rollups (with multi-process grouping and real .exe icons) and raw Windows tasks.",
        bullets: &[
            "By App groups Chrome, Edge, or Electron child processes under one clean row with today's network + screen total.",
            "Double-click any multi-process group to filter down to its PIDs, or press Ctrl+F to search by name, path, or PID.",
            "Switch to Windows Services or Startup Apps to audit background components and boot impact.",
        ],
        tip: "Double-clicking a single process opens its full Process Inspector in the Ctrl+K palette.",
    },
    TourStep {
        page: StudioPage::Hardware,
        icon: IconName::Cpu,
        badge: "Ctrl+3 · System & Health",
        title: "Thermals, Platform Power & Health",
        summary: "Inspect CPU package temperature, RAPL power draw, GPU VRAM/clocks, NVMe storage health, and Laptop BMS or Desktop AC power.",
        bullets: &[
            "Adapts automatically to your chassis: shows Direct AC & package power on Desktops, or full Battery Longevity Advisor & cycles on Laptops.",
            "CPU/GPU/SoC/NVMe gauges adapt to available hardware sensors (Windows Energy Meter, AMD driver, PawnIO, or LHM).",
            "Memory Composition separates Active Working Set from Standby cache, Hardware Reserved, and Commit Charge alongside Deterministic Health Analysis.",
        ],
        tip: "If CPU temperature shows Unavailable on strict systems, check Guide -> Quick Start for sensor permissions.",
    },
    TourStep {
        page: StudioPage::History,
        icon: IconName::CalendarDays,
        badge: "Ctrl+4 · Usage History",
        title: "Month Heatmap & Hour Drilldown",
        summary: "Explore long-term network throughput, Process I/O, Day/Week/Month views, and optional Windows OS SRUM Baseline imports.",
        bullets: &[
            "Toggle Download, Upload, or Process I/O per app to separate internet transfers from local disk/pipe reads & writes.",
            "Click any bar in Day view or any tile in the Month Calendar to drill straight into what apps ran in that slot.",
            "Category filters let you isolate Code & Dev, Web Browsing, Media, or Communication totals.",
        ],
        tip: "Enable 'Exclude LAN traffic' in Preferences -> Monitoring if you only want external internet usage counted.",
    },
    TourStep {
        page: StudioPage::ScreenTime,
        icon: IconName::Monitor,
        badge: "Ctrl+8 · Screen Time",
        title: "Multitasking-Aware PC Screen Time",
        summary: "Unlike phone trackers, OmniMeter understands side-by-side windows and background jobs on a real desktop PC.",
        bullets: &[
            "Tracks four states: Focused (foreground), Visible Split (open beside active app), Background Work (active CPU/I/O while hidden), and Minimized.",
            "Switch to Sites & Workspaces to group YouTube, GitHub, AI tools, or code repositories under their host app.",
            "Start a Focus Session timer or configure custom Category Rules, App Limits, and Wind-Down goals.",
        ],
        tip: "Window title & website grouping can be toggled anytime in Preferences -> Wellbeing for strict .exe-only privacy.",
    },
    TourStep {
        page: StudioPage::Diagnostics,
        icon: IconName::Network,
        badge: "Ctrl+5 · Network & Ping",
        title: "Latency, Wi-Fi PHY, Traceroute & Sockets",
        summary: "Diagnose packet loss, DNS slowdowns, gateway vs. internet latency, and live TCP/UDP connections.",
        bullets: &[
            "Compares your router/Gateway ping against an Internet target side-by-side to isolate Wi-Fi vs. ISP issues.",
            "Run inline Traceroute hops and DNS resolution timing directly from the diagnostics bar.",
            "Inspect Active Network Connections with protocol/state filters (TCPv4, TCPv6, UDP, Established, Listening).",
        ],
        tip: "Click the Live/Standby badge in the top title bar from anywhere to jump straight here.",
    },
    TourStep {
        page: StudioPage::Designer,
        icon: IconName::Palette,
        badge: "Ctrl+6 · Pill Studio",
        title: "Taskbar Pill & Gaming Overlay Designer",
        summary: "Customize your always-visible Direct2D desktop pill — docked inside the Windows taskbar or floating anywhere.",
        bullets: &[
            "Pick Stacked, Capsule, Inline, or Dual-Row layouts and drag or reorder Net, CPU, RAM, GPU, Disk, Battery, or Focus chips.",
            "Use Docked mode to embed right beside the tray (auto-falls back to floating if taskbar space is full), or Floating to drag anywhere.",
            "Includes curated color presets, custom HSL themes, heat-threshold bars, and Gaming Performance OSD v2 settings.",
        ],
        tip: "Press Ctrl+Alt+Space (configurable) anywhere in Windows to open the instant Raycast Command HUD.",
    },
    TourStep {
        page: StudioPage::Guide,
        icon: IconName::FileText,
        badge: "F1 / Ctrl+9 · Visual Guide",
        title: "Quick Start, Setup Check & Feature Atlas",
        summary: "You're ready to explore! Use Visual Guide anytime for your live setup checklist, screenshots, and shortcuts.",
        bullets: &[
            "Quick Start verifies Telemetry Service, Thermal Sensors, Pill Dock Fit, and Hotkeys against live system state.",
            "Visual Atlas showcases real previews of Gaming OSD v2, Command Palette, Screen Time, and Pill styles.",
            "Workflows & Shortcuts give step-by-step recipes and every keybinding at a glance.",
        ],
        tip: "Click Finish Tour to keep using OmniMeter — or stay here to verify your Telemetry Service & sensors.",
    },
];

fn guide_kbd(label: &str, cx: &App) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded_md()
        .bg(cx.theme().background.opacity(0.9))
        .border_1()
        .border_color(cx.theme().border)
        .font_family("Cascadia Mono")
        .text_size(px(11.))
        .font_semibold()
        .text_color(cx.theme().foreground)
        .flex_shrink_0()
        .child(label.to_string())
}

fn status_badge(label: &str, tone: Hsla, cx: &App) -> Div {
    h_flex()
        .gap_1p5()
        .items_center()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(tone.opacity(0.14))
        .border_1()
        .border_color(tone.opacity(0.35))
        .flex_shrink_0()
        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(tone))
        .child(
            div()
                .text_size(px(11.))
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(label.to_string()),
        )
}

fn bullet_list(items: &[&str], dot_color: Hsla, cx: &App) -> Div {
    v_flex().gap_1p5().children(items.iter().map(|line| {
        h_flex()
            .gap_2()
            .items_start()
            .child(
                div()
                    .w(px(5.))
                    .h(px(5.))
                    .mt(px(6.))
                    .rounded_full()
                    .bg(dot_color)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .line_height(rems(1.15))
                    .text_color(cx.theme().muted_foreground)
                    .child((*line).to_string()),
            )
    }))
}

fn preview_frame(
    image: AtlasImage,
    max_box_w: f32,
    max_box_h: f32,
    cx: &Context<OmniStudio>,
) -> AnyElement {
    let Some((ri, pw, ph)) = image.preview_async(cx) else {
        let ph_w = (max_box_h * 1.6).min(max_box_w).round();
        return div()
            .w_full()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border.opacity(0.6))
            .bg(cx.theme().background.opacity(0.6))
            .p_2()
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .w(px(ph_w))
                    .h(px(max_box_h.round()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Rendering preview…"),
            )
            .into_any_element();
    };
    let ratio = (ph as f32 / (pw.max(1) as f32)).clamp(0.1, 2.0);
    let mut disp_w = max_box_w;
    let mut disp_h = disp_w * ratio;
    if disp_h > max_box_h {
        disp_h = max_box_h;
        disp_w = disp_h / ratio;
    }
    div()
        .w_full()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border.opacity(0.75))
        .bg(cx.theme().background.opacity(0.85))
        .p_2()
        .flex()
        .justify_center()
        .items_center()
        .overflow_hidden()
        .child(
            img(ri)
                .w(px(disp_w.round()))
                .h(px(disp_h.round()))
                .rounded_md(),
        )
        .into_any_element()
}

impl OmniStudio {
    pub(crate) fn start_tour(&mut self, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_palette(cx);
        }
        self.nav_return = None;
        self.tour_open = true;
        self.tour_step = 0;
        self.navigate_to_page(TOUR_STEPS[0].page, cx);
        self.pending_root_focus = true;
        cx.notify();
    }

    pub(crate) fn go_tour_step(&mut self, step: usize, cx: &mut Context<Self>) {
        let clamped = step.min(TOUR_STEPS.len().saturating_sub(1));
        self.tour_step = clamped;
        let target = TOUR_STEPS[clamped].page;
        if target == StudioPage::Guide {
            self.guide_section = GuideSection::Setup;
        }
        self.navigate_to_page(target, cx);
        cx.notify();
    }

    pub(crate) fn finish_tour(&mut self, open_guide: bool, cx: &mut Context<Self>) {
        self.tour_open = false;
        self.pending_root_focus = true;
        if !self.cfg.tour_completed {
            self.cfg.tour_completed = true;
            self.persist_studio_ui_prefs();
        }
        if open_guide {
            self.guide_section = GuideSection::Setup;
            self.navigate_to_page(StudioPage::Guide, cx);
        }
        cx.notify();
    }

    pub(crate) fn render_tour_overlay(&self, vw: f32, vh: f32, cx: &Context<Self>) -> AnyElement {
        let step_ix = self.tour_step.min(TOUR_STEPS.len() - 1);
        let step = &TOUR_STEPS[step_ix];
        let total = TOUR_STEPS.len();
        let is_first = step_ix == 0;
        let is_last = step_ix + 1 == total;
        let compact = vw < 680.0 || vh < 580.0;
        let card_w = if vw < 520.0 {
            (vw - 24.0).max(300.0)
        } else {
            468.0
        };

        div()
            .id("tour-overlay-backdrop")
            .track_focus(&self.tour_focus)
            .focusable()
            .occlude()
            .absolute()
            .inset_0()
            .bg(cx.theme().background.opacity(0.32))
            .on_click(cx.listener(|this, _, _, cx| {
                this.finish_tour(false, cx);
            }))
            .child(
                v_flex()
                    .id("tour-card-box")
                    .occlude()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .absolute()
                    .when(compact, |el| {
                        el.bottom(px(12.)).right(px(12.)).left(px(12.))
                    })
                    .when(!compact, |el| {
                        el.bottom(px(22.)).right(px(22.)).w(px(card_w))
                    })
                    .rounded_2xl()
                    .border_1()
                    .border_color(cx.theme().primary.opacity(0.55))
                    .bg(cx.theme().secondary)
                    .shadow(crate::theme_engine::hud_shadow(cx.theme().is_dark()))
                    .p_4()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .items_center()
                                    .child(accent_icon(step.icon, cx.theme().primary, 32.0))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_semibold()
                                                    .text_color(cx.theme().primary)
                                                    .truncate()
                                                    .child(format!(
                                                        "Step {} of {} · {}",
                                                        step_ix + 1,
                                                        total,
                                                        step.badge
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .truncate()
                                                    .child(step.title),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("tour-close")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::X)
                                    .accessibility_label("Skip tour")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.finish_tour(false, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .line_height(rems(1.2))
                            .text_color(cx.theme().foreground)
                            .child(step.summary),
                    )
                    .child(inset_well(cx).p_2p5().child(bullet_list(
                        step.bullets,
                        cx.theme().primary,
                        cx,
                    )))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1p5()
                            .items_start()
                            .px_1()
                            .child(
                                Icon::new(IconName::Info)
                                    .size(px(13.))
                                    .text_color(cx.theme().chart_2)
                                    .flex_shrink_0()
                                    .mt(px(2.)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .line_height(rems(1.15))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(step.tip),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .pt_1()
                            .border_t_1()
                            .border_color(cx.theme().border.opacity(0.6))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .children((0..total).map(|i| {
                                        let active = i == step_ix;
                                        let ring = cx.theme().ring;
                                        div()
                                            .id(("tour-dot", i))
                                            .role(Role::Button)
                                            .focusable()
                                            .tab_stop(true)
                                            .focus_visible(move |s| s.border_1().border_color(ring))
                                            .aria_label(format!("Tour step {} of {}", i + 1, total))
                                            .cursor_pointer()
                                            .h(px(7.))
                                            .w(px(if active { 18. } else { 7. }))
                                            .rounded_full()
                                            .bg(if active {
                                                cx.theme().primary
                                            } else {
                                                cx.theme().border
                                            })
                                            .on_key_down(cx.listener(
                                                move |this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                                                    if matches!(
                                                        ev.keystroke.key.as_str(),
                                                        "enter" | "space"
                                                    ) {
                                                        this.go_tour_step(i, cx);
                                                        cx.stop_propagation();
                                                    }
                                                },
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.go_tour_step(i, cx);
                                            }))
                                    })),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .when(!is_last, |bar| {
                                        bar.child(
                                            Button::new("tour-skip")
                                                .xsmall()
                                                .ghost()
                                                .label("Skip")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.finish_tour(false, cx);
                                                })),
                                        )
                                    })
                                    .when(!is_first, |bar| {
                                        bar.child(
                                            Button::new("tour-prev")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::ChevronLeft)
                                                .label("Back")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.go_tour_step(step_ix - 1, cx);
                                                })),
                                        )
                                    })
                                    .when(!is_last, |bar| {
                                        bar.child(
                                            Button::new("tour-next")
                                                .xsmall()
                                                .primary()
                                                .label("Next →")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.go_tour_step(step_ix + 1, cx);
                                                })),
                                        )
                                    })
                                    .when(is_last, |bar| {
                                        bar.child(
                                            Button::new("tour-finish")
                                                .xsmall()
                                                .primary()
                                                .icon(IconName::Check)
                                                .label("Finish Tour")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.finish_tour(false, cx);
                                                })),
                                        )
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_guide(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let eff_vw = eff_viewport_w(vw, cx);
        let compact_tabs = eff_vw < 490.0;

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header_for(
                vw,
                "Interactive walkthrough, live Windows setup checks, visual screenshots & keyboard shortcuts",
                IconName::FileText,
                "Visual Guide & Docs",
                segmented_tabs(
                    "guide-sections",
                    self.guide_section as usize,
                    if compact_tabs {
                        SegSize::XSmall
                    } else {
                        SegSize::Small
                    },
                    [
                        if compact_tabs { "Setup" } else { "Quick Start" },
                        if compact_tabs { "Atlas" } else { "Feature Atlas" },
                        if compact_tabs { "Tips" } else { "Workflows" },
                        if compact_tabs { "Keys" } else { "Shortcuts & Units" },
                    ],
                    cx.listener(|this, ix: &usize, _, cx| {
                        let secs = [
                            GuideSection::Setup,
                            GuideSection::Atlas,
                            GuideSection::Workflows,
                            GuideSection::Shortcuts,
                        ];
                        if let Some(&sec) = secs.get(*ix) {
                            this.guide_section = sec;
                            cx.notify();
                        }
                    }),
                    cx,
                ),
                cx,
            ))
            .when(self.guide_section == GuideSection::Setup, |p| {
                p.child(self.render_guide_setup(vw, eff_vw, cx))
            })
            .when(self.guide_section == GuideSection::Atlas, |p| {
                p.child(self.render_guide_atlas(eff_vw, cx))
            })
            .when(self.guide_section == GuideSection::Workflows, |p| {
                p.child(self.render_guide_workflows(eff_vw, cx))
            })
            .when(self.guide_section == GuideSection::Shortcuts, |p| {
                p.child(self.render_guide_shortcuts(eff_vw, cx))
            })
    }

    fn render_guide_setup(&self, _vw: f32, eff_vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let hairline = cx.theme().border.opacity(0.65);
        let fresh = self.snap.is_fresh();
        let latest = self.snap.latest().unwrap_or_default();
        let thermal_ok = fresh && (latest.valid_mask & VALID_THERMAL) != 0;
        let hk_status = if fresh { latest.hotkey_status } else { 0 };
        let pal_conflict = self.cfg.palette_shortcut != PaletteShortcut::Off
            && (hk_status & HOTKEY_PALETTE_UNAVAILABLE) != 0;
        let osd_conflict =
            self.cfg.osd_shortcut != OsdShortcut::Off && (hk_status & HOTKEY_OSD_UNAVAILABLE) != 0;
        let two_col = eff_vw >= 820.0;

        let temp_diag_note = if thermal_ok {
            let src = match latest.cpu_temperature_source {
                1 => "AMD Driver",
                2 => "LibreHardwareMonitor",
                3 => "OpenHardwareMonitor",
                4 => "PawnIO Intel MSR",
                5 => "PawnIO AMD SMU",
                6 => "Intel Power Gadget",
                _ => "Native Windows thermal zone",
            };
            format!("CPU thermal telemetry is active via {src}. GPU & platform power metrics poll alongside it.")
        } else {
            match latest.cpu_temp_diag {
                2 => "PawnIO driver access was denied. Run the Telemetry Service as System or install signed PawnIO for package MSR/SMU readings.".into(),
                3 => "PawnIO module missing on this machine. Install PawnIO or rely on GPU/RAM/Power telemetry without MSR temps.".into(),
                _ => "Thermal driver not exposed on this kernel/VM yet. CPU clocks, RAM, GPU, and network speed still function normally.".into(),
            }
        };

        let notifications_off = !self.cfg.limits.notify
            && !self.cfg.alerts.enabled
            && !self.cfg.alerts.battery_charge_alerts
            && self.cfg.wellbeing.eye_rest_interval_mins == 0
            && !self.cfg.wellbeing.bedtime_enabled
            && self.cfg.wellbeing.daily_screen_limit_mins == 0;

        v_flex()
            .gap_4()
            // Hero welcome card
            .child(
                hairline_panel(cx)
                    .p_5()
                    .gap_4()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_start()
                            .flex_wrap()
                            .gap_3()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w(px(260.))
                                    .gap_1p5()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(crate::brand::brand_mark(24.0))
                                            .child(
                                                div()
                                                    .text_lg()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .child("How OmniMeter Works on Your PC"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("OmniMeter splits lightweight always-on collection from GPU-accelerated analytics so monitoring stays fast, private, and under a few megabytes of memory."),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(
                                        Button::new("guide-start-tour")
                                            .primary()
                                            .small()
                                            .icon(IconName::Play)
                                            .label("Start Interactive Tour")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.start_tour(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("guide-open-atlas")
                                            .outline()
                                            .small()
                                            .icon(IconName::LayoutGrid)
                                            .label("Browse Visual Atlas")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.guide_section = GuideSection::Atlas;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("guide-open-web-docs")
                                            .ghost()
                                            .small()
                                            .icon(IconName::ExternalLink)
                                            .label("Web Docs")
                                            .on_click(cx.listener(|_, _, _, _| {
                                                let url = format!("{}/docs", omnimeter_core::updater::DEFAULT_WEBSITE_URL);
                                                let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .map(|g| if eff_vw >= 760.0 { g.grid_cols(3) } else { g.grid_cols(1) })
                            .gap_3()
                            .child(
                                inset_well(cx)
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(accent_icon(IconName::Zap, cx.theme().chart_1, 24.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .truncate()
                                                    .child("1. Background Agent"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("omnimeter.exe samples 1 Hz telemetry, renders the Direct2D Taskbar Pill & Gaming OSD, hosts the tray menu, and writes SQLite history."),
                                    ),
                            )
                            .child(
                                inset_well(cx)
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(accent_icon(IconName::Monitor, cx.theme().primary, 24.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .truncate()
                                                    .child("2. Studio Dashboard"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("omnimeter-studio.exe displays live graphs, processes, heatmaps, PC Screen Time, Network diagnostics, Pill Designer & Command HUD."),
                                    ),
                            )
                            .child(
                                inset_well(cx)
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(accent_icon(IconName::Shield, cx.theme().chart_2, 24.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(cx.theme().foreground)
                                                    .truncate()
                                                    .child("3. Telemetry Service (Optional)"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("omnimeter-service.exe runs elevated once so kernel ETW separates external Internet vs. LAN bytes per app and enables Standby RAM trimming."),
                                    ),
                            ),
                    ),
            )
            // Live setup readiness checklist
            .child(
                v_flex()
                    .gap_2()
                    .child(section_heading(
                        Some(IconName::CircleCheck),
                        "Live Setup & Permission Readiness",
                        cx,
                    ))
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(self.guide_check_row(
                                "guide-chk-agent",
                                IconName::Activity,
                                "Background Telemetry Agent",
                                if fresh {
                                    "Publishing Live"
                                } else {
                                    "Standby / Offline"
                                },
                                if fresh { cx.theme().green } else { cx.theme().yellow },
                                if fresh {
                                    "1 Hz telemetry stream is live. Tray icon, taskbar pill, Screen Time, and SQLite recording stay active even when Studio is closed."
                                } else {
                                    "Start the background agent to stream live CPU, RAM, GPU, network, and Screen Time data (historical database views still work offline)."
                                },
                                true,
                                hairline,
                                if fresh {
                                    Button::new("guide-act-live")
                                        .xsmall()
                                        .outline()
                                        .label("Open Live Monitor")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate_to_page(StudioPage::Overview, cx);
                                            cx.notify();
                                        }))
                                        .into_any_element()
                                } else {
                                    Button::new("guide-act-start-agent")
                                        .xsmall()
                                        .primary()
                                        .label("Start Agent")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.launch_agent();
                                            cx.notify();
                                        }))
                                        .into_any_element()
                                },
                                cx,
                            ))
                            .child(self.guide_check_row(
                                "guide-chk-svc",
                                IconName::Server,
                                "Elevated Telemetry Service (ETW Internet & Working-Set Trim)",
                                if self.svc_running {
                                    let active_n = self
                                        .snap
                                        .apps
                                        .iter()
                                        .filter(|a| a.down_bps + a.up_bps > 1.0)
                                        .count();
                                    if active_n > 0 {
                                        "Running · Tracking"
                                    } else {
                                        "Running · Awaiting Traffic"
                                    }
                                } else if self.svc_installed {
                                    "Installed (Stopped)"
                                } else {
                                    "Not Installed"
                                },
                                if self.svc_running {
                                    cx.theme().green
                                } else if self.svc_installed {
                                    cx.theme().yellow
                                } else {
                                    cx.theme().muted_foreground
                                },
                                "Windows requires LocalService/ETW kernel session rights to attribute internet TCP/UDP packets to each app. Per-SSID quotas, custom LAN CIDRs, and working-set trimming run safely without ongoing UAC prompts.",
                                true,
                                hairline,
                                if self.svc_running {
                                    Button::new("guide-act-svc-prefs")
                                        .xsmall()
                                        .outline()
                                        .label("Maintenance")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_section = SettingsSection::Maintenance;
                                            this.navigate_to_page(StudioPage::Settings, cx);
                                            cx.notify();
                                        }))
                                        .into_any_element()
                                } else if self.svc_installed {
                                    Button::new("guide-act-svc-start")
                                        .xsmall()
                                        .primary()
                                        .label(if self.service_busy { "Starting…" } else { "Start Service" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_service_action("start", cx);
                                        }))
                                        .into_any_element()
                                } else {
                                    Button::new("guide-act-svc-inst")
                                        .xsmall()
                                        .primary()
                                        .label(if self.service_busy { "Installing…" } else { "Install Service" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_service_action("install", cx);
                                        }))
                                        .into_any_element()
                                },
                                cx,
                            ))
                            .child(self.guide_check_row(
                                "guide-chk-therm",
                                IconName::Cpu,
                                "Hardware Thermal & Power Sensors",
                                if thermal_ok {
                                    "Active"
                                } else if fresh {
                                    "Partial (Clocks/GPU Only)"
                                } else {
                                    "Waiting"
                                },
                                if thermal_ok { cx.theme().green } else { cx.theme().yellow },
                                &temp_diag_note,
                                true,
                                hairline,
                                Button::new("guide-act-hw")
                                    .xsmall()
                                    .outline()
                                    .label("System & Health")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.navigate_to_page(StudioPage::Hardware, cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                cx,
                            ))
                            .child(self.guide_check_row(
                                "guide-chk-pill",
                                IconName::Palette,
                                "Taskbar Pill Placement",
                                if fresh && latest.pill_dock_no_space != 0 {
                                    "Taskbar Tight (Auto Floating)"
                                } else {
                                    match self.cfg.placement {
                                        Placement::Floating => "Floating Capsule",
                                        Placement::TaskbarLeft => "Docked Left",
                                        Placement::TaskbarRight => "Docked Right",
                                    }
                                },
                                if fresh && latest.pill_dock_no_space != 0 {
                                    cx.theme().yellow
                                } else {
                                    cx.theme().green
                                },
                                "In Docked mode, OmniMeter probes free Windows taskbar space and lets you press, hold, and drag the pill horizontally across empty intervals without covering icons (auto-switching to Floating if crowded). Drag a floating pill anywhere.",
                                true,
                                hairline,
                                Button::new("guide-act-pill")
                                    .xsmall()
                                    .outline()
                                    .label("Pill Studio")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.navigate_to_page(StudioPage::Designer, cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                cx,
                            ))
                            .child(self.guide_check_row(
                                "guide-chk-hk",
                                IconName::SlidersHorizontal,
                                "Global Shortcuts (Command HUD & Gaming OSD)",
                                if pal_conflict || osd_conflict {
                                    "Shortcut Conflict"
                                } else {
                                    "Ready"
                                },
                                if pal_conflict || osd_conflict {
                                    cx.theme().yellow
                                } else {
                                    cx.theme().green
                                },
                                "Global hotkeys launch the Raycast Command HUD and toggle the corner Gaming OSD from any app or game. In-window Ctrl+K always works inside Studio even if a global shortcut is disabled or used by another app.",
                                true,
                                hairline,
                                Button::new("guide-act-hk")
                                    .xsmall()
                                    .outline()
                                    .label("Hotkeys & Units")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_section = SettingsSection::General;
                                        this.navigate_to_page(StudioPage::Settings, cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                cx,
                            ))
                            .child(self.guide_check_row(
                                "guide-chk-quiet",
                                IconName::Bell,
                                "Alerts, Wellbeing & Privacy Defaults",
                                if notifications_off {
                                    "Quiet (Off by Default)"
                                } else {
                                    "Custom Rules Active"
                                },
                                if notifications_off {
                                    cx.theme().green
                                } else {
                                    cx.theme().chart_2
                                },
                                "Fresh installs keep all background toast notifications off until you opt into data quotas, thermal/battery thresholds, Eye Rest, or screen limits. Everything saves locally in AppData.",
                                false,
                                hairline,
                                Button::new("guide-act-alerts")
                                    .xsmall()
                                    .outline()
                                    .label("Alerts & Limits")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_section = SettingsSection::Monitoring;
                                        this.navigate_to_page(StudioPage::Settings, cx);
                                        cx.notify();
                                    }))
                                    .into_any_element(),
                                cx,
                            )),
                    ),
            )
            // Storage & privacy quick summary
            .child(
                div()
                    .w_full()
                    .grid()
                    .map(|g| if two_col { g.grid_cols(2) } else { g.grid_cols(1) })
                    .gap_4()
                    .child(
                        hairline_panel(cx)
                            .p_4()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(accent_icon(IconName::Database, cx.theme().chart_2, 26.0))
                                    .child(div().text_sm().font_semibold().child("Local Storage & Retention")),
                            )
                            .child(bullet_list(
                                &[
                                    "Settings live in %LOCALAPPDATA%\\OmniMeter\\config.json using atomic temp-file writes.",
                                    "1-minute rollups, hourly traffic, and PC Screen Time contexts persist in SQLite (telemetry.db).",
                                    "Automatic SQLite backups and scheduled CSV/JSON exports can be configured under Preferences -> Maintenance.",
                                ],
                                cx.theme().chart_2,
                                cx,
                            )),
                    )
                    .child(
                        hairline_panel(cx)
                            .p_4()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(accent_icon(IconName::Shield, cx.theme().green, 26.0))
                                    .child(div().text_sm().font_semibold().child("Privacy & Window Context Control")),
                            )
                            .child(bullet_list(
                                &[
                                    "Zero telemetry is sent externally — only optional update checks query GitHub if Auto Update is enabled.",
                                    "Browser sites and IDE workspace names parse local window titles only; disable 'Track sites & workspaces' anytime to record app executables only.",
                                    "Toggle Pause Tracking in Screen Time or Command Palette whenever you want private unrecorded sessions.",
                                ],
                                cx.theme().green,
                                cx,
                            )),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn guide_check_row(
        &self,
        id: &'static str,
        icon: IconName,
        title: &str,
        status: &str,
        status_col: Hsla,
        desc: &str,
        divider: bool,
        hairline: Hsla,
        action: AnyElement,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .id(id)
            .w_full()
            .px_4()
            .py_3p5()
            .justify_between()
            .items_start()
            .flex_wrap()
            .gap_3()
            .when(divider, |row| row.border_b_1().border_color(hairline))
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(260.))
                    .gap_3()
                    .items_start()
                    .child(accent_icon(icon, status_col, 30.0))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .child(title.to_string()),
                                    )
                                    .child(status_badge(status, status_col, cx)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(rems(1.18))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(desc.to_string()),
                            ),
                    ),
            )
            .child(action)
    }

    fn render_guide_atlas(&self, eff_vw: f32, cx: &Context<Self>) -> impl IntoElement {
        struct AtlasSpec {
            id: &'static str,
            page: StudioPage,
            section: Option<&'static str>,
            icon: IconName,
            badge: &'static str,
            title: &'static str,
            subtitle: &'static str,
            img: AtlasImage,
            points: &'static [&'static str],
        }
        let specs = [
            AtlasSpec {
                id: "atlas-live",
                page: StudioPage::Overview,
                section: None,
                icon: IconName::Activity,
                badge: "Ctrl+1",
                title: "Live Monitor",
                subtitle: "1 Hz bandwidth + CPU/RAM/GPU telemetry",
                img: AtlasImage::LiveMonitor,
                points: &[
                    "Dual synchronized AreaCharts with 1m / 5m / 15m / 1h resolution switching.",
                    "Click or drag-scrub throughput spikes to inspect which apps generated them.",
                    "Per-core CPU grid + Pause/Resume and 1m–1h timeframe switcher in the header.",
                ],
            },
            AtlasSpec {
                id: "atlas-apps",
                page: StudioPage::Activity,
                section: None,
                icon: IconName::Layers,
                badge: "Ctrl+2",
                title: "Apps & Processes",
                subtitle: "Real app grouping, process I/O & startup control",
                img: AtlasImage::AppsProcesses,
                points: &[
                    "By App collapses multi-process browsers & editors under their real executable icon.",
                    "Shows cumulative today network + on-screen time alongside live CPU, RAM & Process I/O.",
                    "Audits Windows Services and Startup Apps; double-click any item to inspect.",
                ],
            },
            AtlasSpec {
                id: "atlas-hw",
                page: StudioPage::Hardware,
                section: None,
                icon: IconName::Cpu,
                badge: "Ctrl+3",
                title: "System & Health",
                subtitle: "Thermals, package power, memory & AC/battery health",
                img: AtlasImage::SystemHealth,
                points: &[
                    "Displays CPU/GPU/SoC/Board/NVMe temperatures and RAPL package watts.",
                    "Memory composition separates Active Working Set vs. Standby Cache vs. Commit.",
                    "Detects Desktop vs. Laptop chassis to show Direct AC metrics or Battery Longevity Advisor.",
                ],
            },
            AtlasSpec {
                id: "atlas-hist",
                page: StudioPage::History,
                section: None,
                icon: IconName::CalendarDays,
                badge: "Ctrl+4",
                title: "Usage History",
                subtitle: "SQLite TSDB traffic archive & month heatmap",
                img: AtlasImage::UsageHistory,
                points: &[
                    "Explore Day (hourly), Week, Month calendar heatmap, and 30-Day summaries.",
                    "Switch Download, Upload, or OS Process I/O metrics and filter by app Category.",
                    "Click any hour bar or calendar tile to view Top Apps active during that slot.",
                ],
            },
            AtlasSpec {
                id: "atlas-st",
                page: StudioPage::ScreenTime,
                section: None,
                icon: IconName::Monitor,
                badge: "Ctrl+8",
                title: "Screen Time & Wellbeing",
                subtitle: "Multi-window PC states, websites, focus & budgets",
                img: AtlasImage::ScreenTime,
                points: &[
                    "Captures Focused, Visible Split, Background Work, and Minimized windows simultaneously.",
                    "Groups browser sites (YouTube, GitHub) and IDE workspaces under Sites & Workspaces.",
                    "Includes Focus session timer plus custom App/Category limits and rules.",
                ],
            },
            AtlasSpec {
                id: "atlas-diag",
                page: StudioPage::Diagnostics,
                section: None,
                icon: IconName::Network,
                badge: "Ctrl+5",
                title: "Network & Ping",
                subtitle: "Gateway vs. Internet ping, Wi-Fi PHY & sockets",
                img: AtlasImage::NetworkPing,
                points: &[
                    "Measures Gateway and ISP ping independently to pinpoint local vs. upstream jitter.",
                    "Shows Wi-Fi SSID, band/channel, link PHY rates, and live adapter details.",
                    "Runs Traceroute hops & DNS timing plus searchable TCPv4/TCPv6/UDP socket filters.",
                ],
            },
            AtlasSpec {
                id: "atlas-pill",
                page: StudioPage::Designer,
                section: None,
                icon: IconName::Palette,
                badge: "Ctrl+6",
                title: "Pill Studio & Taskbar Widget",
                subtitle: "Live Direct2D desktop pill with customizable chips & themes",
                img: AtlasImage::PillStudio,
                points: &[
                    "Dock inside Windows 11 taskbar or float as an always-on-top capsule you can drag anywhere.",
                    "Reorder Net, CPU, RAM, GPU, Disk, Battery, and Focus chips with live preview zoom.",
                    "Supports heat thresholds, sparklines, transparency, and custom color swatches.",
                ],
            },
            AtlasSpec {
                id: "atlas-hud",
                page: StudioPage::Settings,
                section: Some("general"),
                icon: IconName::Search,
                badge: "Ctrl+K / Global Hotkey",
                title: "Command Palette & HUD",
                subtitle: "Instant Raycast-style keyboard command launcher",
                img: AtlasImage::CommandHud,
                points: &[
                    "Search any page, running process (`end <app>`), Windows Service, or quick action.",
                    "Start/stop Focus sessions, ping targets, switch Operating Modes, or trim idle process working sets.",
                    "Configure global summon hotkey and compact/classic dimensions in Preferences.",
                ],
            },
        ];

        let cols = if eff_vw >= 840.0 { 2 } else { 1 };
        let img_w = if cols == 2 { 480.0 } else { 680.0 };
        let open_btn_page =
            |pg: StudioPage, sec: Option<&'static str>, id: &'static str, cx: &Context<Self>| {
                Button::new(id)
                    .xsmall()
                    .outline()
                    .icon(IconName::ArrowUpRight)
                    .label("Open")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.push_nav_return("Visual Guide", cx);
                        if let Some(s) = sec {
                            this.apply_nav_section(&omnimeter_ipc::control::StudioNavRequest {
                                page: pg,
                                filter_pid: None,
                                section: Some(s.into()),
                            });
                        }
                        this.navigate_to_page(pg, cx);
                        cx.notify();
                    }))
            };

        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(section_heading(
                        Some(IconName::LayoutGrid),
                        "Pages, Visual Overlays & Components",
                        cx,
                    ))
                    .child(
                        Button::new("atlas-replay-tour")
                            .xsmall()
                            .primary()
                            .icon(IconName::Play)
                            .label("Walkthrough in Interactive Tour")
                            .on_click(cx.listener(|this, _, _, cx| this.start_tour(cx))),
                    ),
            )
            // Compact Taskbar Pill + Gaming OSD Spotlight Row
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(cols)
                    .gap_4()
                    .child(
                        hairline_panel(cx)
                            .p_4()
                            .gap_3()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(accent_icon(IconName::Palette, cx.theme().primary, 28.0))
                                            .child(
                                                v_flex()
                                                    .child(div().text_sm().font_semibold().child("Taskbar Pill Modes"))
                                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Stacked Dual-Line vs. Inline Capsule")),
                                            ),
                                    )
                                    .child(open_btn_page(StudioPage::Designer, None, "atlas-open-pill-styles", cx)),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_3()
                                    .flex_wrap()
                                    .child(div().flex_1().min_w(px(180.)).child(preview_frame(AtlasImage::PillStacked, 240.0, 96.0, cx)))
                                    .child(div().flex_1().min_w(px(180.)).child(preview_frame(AtlasImage::PillCapsuleInline, 240.0, 96.0, cx))),
                            )
                            .child(bullet_list(
                                &[
                                    "Click opens Studio, Double-Click switches to Network/Live page, Right-Click opens quick preset/mute menu.",
                                    "Supports per-chip layout or single unified capsule with optional live download sparkline.",
                                ],
                                cx.theme().primary,
                                cx,
                            )),
                    )
                    .child(
                        hairline_panel(cx)
                            .p_4()
                            .gap_3()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(accent_icon(IconName::Flame, cx.theme().chart_1, 28.0))
                                            .child(
                                                v_flex()
                                                    .child(div().text_sm().font_semibold().child("Gaming Performance OSD v2"))
                                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Click-through corner overlay with DXGI Present/s")),
                                            ),
                                    )
                                    .child(open_btn_page(StudioPage::Settings, Some("monitoring"), "atlas-open-osd", cx)),
                            )
                            .child(preview_frame(AtlasImage::GamingOsd, 380.0, 96.0, cx))
                            .child(bullet_list(
                                &[
                                    "Pinned to any screen corner using WS_EX_TRANSPARENT so game mouse clicks pass straight through.",
                                    "Configure corner, opacity, metrics (CPU, GPU, RAM, Temps, Present/s FPS), and toggle hotkey in Preferences.",
                                ],
                                cx.theme().chart_1,
                                cx,
                            )),
                    ),
            )
            // Main 8 visual studio cards
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(cols)
                    .gap_4()
                    .children(specs.into_iter().map(|s| {
                        hairline_panel(cx)
                            .p_4()
                            .gap_3()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_start()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_2p5()
                                            .items_center()
                                            .child(accent_icon(s.icon, cx.theme().primary, 30.0))
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap_0p5()
                                                    .child(
                                                        h_flex()
                                                            .gap_2()
                                                            .items_center()
                                                            .flex_wrap()
                                                            .child(div().text_sm().font_semibold().child(s.title))
                                                            .child(meta_chip(s.badge, None, cx)),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .truncate()
                                                            .child(s.subtitle),
                                                    ),
                                            ),
                                    )
                                    .child(open_btn_page(s.page, s.section, s.id, cx)),
                            )
                            .child(preview_frame(s.img, img_w, 230.0, cx))
                            .child(bullet_list(s.points, cx.theme().primary, cx))
                    })),
            )
    }

    fn render_guide_workflows(&self, eff_vw: f32, cx: &Context<Self>) -> impl IntoElement {
        struct Recipe {
            id: &'static str,
            icon: IconName,
            accent_kind: u8,
            title: &'static str,
            goal: &'static str,
            steps: &'static [&'static str],
            target_page: StudioPage,
            target_sec: Option<&'static str>,
            btn_label: &'static str,
        }
        let recipes = [
            Recipe {
                id: "rec-spike",
                icon: IconName::Activity,
                accent_kind: 0,
                title: "Find what caused a speed drop or data spike",
                goal: "Pinpoint the exact app and remote connection behind sudden bandwidth load.",
                steps: &[
                    "Open Live Monitor (Ctrl+1) and click or drag across the spike peak on the throughput graph (or use Left/Right + Enter).",
                    "If it happened earlier today, open Usage History (Ctrl+4) and click that hour bar or calendar day to load Hour Top Apps.",
                    "Open Network & Ping (Ctrl+5) to compare Gateway vs. Internet ping and filter active TCP sockets.",
                ],
                target_page: StudioPage::History,
                target_sec: None,
                btn_label: "Open Usage History",
            },
            Recipe {
                id: "rec-lan",
                icon: IconName::Network,
                accent_kind: 1,
                title: "Measure Internet-only traffic without LAN/NAS noise",
                goal: "Stop local file transfers or localhost development servers from inflating ISP quotas.",
                steps: &[
                    "Install & start the Telemetry Service once (Quick Start tab or Preferences -> Maintenance) for L4 ETW filtering.",
                    "Open Preferences -> Monitoring and toggle 'Exclude LAN from live speeds' and 'Exclude LAN from app history'.",
                    "Set your monthly billing reset day and ISP cap under Preferences -> Data limits.",
                ],
                target_page: StudioPage::Settings,
                target_sec: Some("monitoring"),
                btn_label: "Monitoring Settings",
            },
            Recipe {
                id: "rec-st",
                icon: IconName::Monitor,
                accent_kind: 2,
                title: "Run Focus blocks & customize Screen Time categories",
                goal: "Track coding, browsing, and background jobs cleanly with custom limits.",
                steps: &[
                    "On Screen Time (Ctrl+8), start a Focus session timer directly from the top bar or Command Palette (Ctrl+K).",
                    "Switch between Top Apps and Sites & Workspaces to see breakdown by website or editor project.",
                    "Click Rules & Budgets to reclassify an app/domain or set per-category daily time budgets.",
                ],
                target_page: StudioPage::ScreenTime,
                target_sec: Some("rules"),
                btn_label: "Open Screen Time",
            },
            Recipe {
                id: "rec-pill",
                icon: IconName::Palette,
                accent_kind: 0,
                title: "Design and position your desktop Pill",
                goal: "Keep only the metrics you care about docked neatly or floating on your screen.",
                steps: &[
                    "Open Pill Studio (Ctrl+6) -> Appearance to choose a preset or customize radius, opacity, and sparkline.",
                    "Under Metrics, reorder chips (Download/Upload, CPU, RAM, GPU, Disk, Battery, Focus) and set click behavior.",
                    "Choose Docked (auto-measures taskbar room) or Floating (drag anywhere) and preview both dark & light backdrops.",
                ],
                target_page: StudioPage::Designer,
                target_sec: None,
                btn_label: "Open Pill Studio",
            },
            Recipe {
                id: "rec-ram",
                icon: IconName::MemoryStick,
                accent_kind: 1,
                title: "Inspect memory pressure & trim process working sets",
                goal: "Inspect memory composition without terminating open applications.",
                steps: &[
                    "Check System & Health (Ctrl+3) -> Deterministic Bottleneck Advisor and Memory Composition for commit pressure.",
                    "Open Apps & Processes (Ctrl+2) sorted by Memory or Process I/O to inspect heavy apps.",
                    "Press Ctrl+K (or Ctrl+Alt+Space globally) and run 'Trim process working sets' via EmptyWorkingSet.",
                ],
                target_page: StudioPage::Hardware,
                target_sec: None,
                btn_label: "System & Health",
            },
            Recipe {
                id: "rec-bak",
                icon: IconName::HardDrive,
                accent_kind: 2,
                title: "Automate SQLite backups & CSV/JSON reports",
                goal: "Keep portable archives before OS reinstalls or analyze history in spreadsheets.",
                steps: &[
                    "Go to Preferences -> Maintenance to trigger an instant SQLite backup or restore from a previous .db file.",
                    "Enable Scheduled Backups or Auto Export (Daily / Weekly CSV or JSON) to write reports automatically.",
                    "Configure history retention days under Preferences -> General (default 90 days).",
                ],
                target_page: StudioPage::Settings,
                target_sec: Some("maintenance"),
                btn_label: "Maintenance",
            },
        ];

        let state_cards = [
            (
                "Focused",
                cx.theme().red,
                "Active foreground window receiving your keyboard & mouse input (at most 1 app per second).",
            ),
            (
                "Visible Split",
                cx.theme().blue,
                "Unminimized window clearly visible side-by-side next to your focused app (docs, terminal, call).",
            ),
            (
                "Background Work",
                cx.theme().yellow,
                "Minimized or covered window doing active CPU, disk, or network work (builds, renders, audio, sync).",
            ),
            (
                "Minimized / Idle",
                cx.theme().muted_foreground,
                "Open window parked quietly without active user focus or meaningful background CPU/I/O load.",
            ),
        ];

        let accent_for = |kind: u8| -> Hsla {
            match kind {
                0 => cx.theme().primary,
                1 => cx.theme().chart_2,
                _ => cx.theme().chart_1,
            }
        };

        v_flex()
            .gap_4()
            // Native visual explanation of PC Screen Time states
            .child(
                hairline_panel(cx)
                    .p_4()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(accent_icon(IconName::Monitor, cx.theme().primary, 28.0))
                                    .child(
                                        v_flex()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_semibold()
                                                    .child("Understanding PC Multitasking States in Screen Time"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child("Desktop workflows run multiple visible and background apps at once. OmniMeter separates attention states instead of blending everything together."),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("wf-open-st")
                                    .xsmall()
                                    .outline()
                                    .label("Open Screen Time")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.navigate_to_page(StudioPage::ScreenTime, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .map(|g| {
                                if eff_vw >= 920.0 {
                                    g.grid_cols(4)
                                } else if eff_vw >= 560.0 {
                                    g.grid_cols(2)
                                } else {
                                    g.grid_cols(1)
                                }
                            })
                            .gap_3()
                            .children(state_cards.into_iter().map(|(name, col, desc)| {
                                inset_well(cx)
                                    .border_color(col.opacity(0.32))
                                    .child(status_badge(name, col, cx))
                                    .child(
                                        div()
                                            .text_xs()
                                            .line_height(rems(1.15))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(desc),
                                    )
                            })),
                    ),
            )
            // Workflow recipe cards
            .child(section_heading(
                Some(IconName::Zap),
                "Step-by-Step Workflows",
                cx,
            ))
            .child(
                div()
                    .w_full()
                    .grid()
                    .map(|g| if eff_vw >= 820.0 { g.grid_cols(2) } else { g.grid_cols(1) })
                    .gap_4()
                    .children(recipes.into_iter().map(|r| {
                        let col = accent_for(r.accent_kind);
                        hairline_panel(cx)
                            .p_4()
                            .gap_3()
                            .justify_between()
                            .child(
                                v_flex()
                                    .gap_2p5()
                                    .child(
                                        h_flex()
                                            .gap_2p5()
                                            .items_start()
                                            .child(accent_icon(r.icon, col, 28.0))
                                            .child(
                                                v_flex()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .gap_0p5()
                                                    .child(div().text_sm().font_semibold().child(r.title))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(r.goal),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        inset_well(cx).children(r.steps.iter().enumerate().map(|(ix, step)| {
                                            h_flex()
                                                .gap_2()
                                                .items_start()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_features(tabular_nums())
                                                        .font_semibold()
                                                        .text_color(col)
                                                        .flex_shrink_0()
                                                        .child(format!("{}.", ix + 1)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .line_height(rems(1.15))
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child((*step).to_string()),
                                                )
                                        })),
                                    ),
                            )
                            .child(
                                h_flex().justify_end().child(
                                    Button::new(r.id)
                                        .xsmall()
                                        .outline()
                                        .icon(IconName::ArrowUpRight)
                                        .label(r.btn_label)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.push_nav_return("Visual Guide", cx);
                                            if let Some(sec) = r.target_sec {
                                                this.apply_nav_section(&omnimeter_ipc::control::StudioNavRequest {
                                                    page: r.target_page,
                                                    filter_pid: None,
                                                    section: Some(sec.into()),
                                                });
                                            }
                                            this.navigate_to_page(r.target_page, cx);
                                            cx.notify();
                                        })),
                                ),
                            )
                    })),
            )
    }

    fn render_guide_shortcuts(&self, eff_vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let hairline = cx.theme().border.opacity(0.65);
        let shortcuts = [
            ("F1 / Ctrl+9", "Open Visual Guide & Docs (quick reference)"),
            (
                "Ctrl+K",
                "Open Command Palette (search pages, processes, services & actions)",
            ),
            (
                "Ctrl+Alt+Space",
                "Global Raycast Command HUD hotkey from anywhere in Windows (configurable)",
            ),
            (
                "Ctrl+1 .. Ctrl+8",
                "Jump directly across Live Monitor through Screen Time",
            ),
            (
                "Ctrl+F",
                "Focus search box on Apps & Processes or Network & Ping sockets",
            ),
            (
                "Space",
                "Pause or resume live feed (on Live Monitor / Apps & Processes)",
            ),
            (
                "Left / Right + Enter",
                "Scrub throughput or hourly usage bars & pin breakdown",
            ),
            (
                "Esc",
                "Close active modal/tour, clear search filter, or unpin selected bar/process",
            ),
        ];
        let mouse_tips = [
            ("Tray / Pill Left Click", "Opens or focuses OmniMeter Studio directly."),
            ("Pill Double-Click", "Jumps to the matching page for the clicked chip (Live, Hardware, Network, Screen Time)."),
            ("Pill Right-Click", "Opens quick context menu: toggle Floating/Docked, presets, or open Studio."),
            ("Taskbar & Floating Drag", "Press and drag a docked pill horizontally across empty taskbar space, or drag a floating pill anywhere on screen."),
            ("Hour Bar / Calendar Click", "Click any day tile or hour bar in History / Screen Time to inspect apps active then."),
            ("Table Double-Click", "On Apps & Processes, filters into an app group's PIDs or opens Process Inspector."),
        ];
        let glossary = [
            (
                "Interface vs. Internet (ETW WAN)",
                "Interface counts all adapter traffic (including LAN/NAS/SMB). Enabling Telemetry Service ETW filters to external internet bytes per process.",
            ),
            (
                "Process I/O",
                "Total Windows OS file, pipe, and IPC read+write bytes performed by a process — helpful for spotting disk/cache spikes distinct from internet downloads.",
            ),
            (
                "Working Set vs. Standby Cache",
                "In-Use Working Set is actively mapped app memory (reducible per-process via EmptyWorkingSet). Standby holds clean cached pages managed automatically by Windows.",
            ),
            (
                "Units (MB/GB vs. MiB/GiB & Bits/s)",
                "Decimal MB/GB uses base-1000 (ISP/disk standard); Binary MiB/GiB uses base-1024; Bits/s (Mbps) converts byte rates x8. All configurable in Preferences -> General.",
            ),
            (
                "12-hour vs. 24-hour Clock",
                "Applies uniformly across Usage History, Screen Time hourly timelines, chart tooltips, and alert timestamps (System, 12-hour, or 24-hour).",
            ),
        ];

        v_flex()
            .gap_4()
            .child(
                div()
                    .w_full()
                    .grid()
                    .map(|g| {
                        if eff_vw >= 840.0 {
                            g.grid_cols(2)
                        } else {
                            g.grid_cols(1)
                        }
                    })
                    .gap_4()
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(hairline)
                                    .gap_2()
                                    .items_center()
                                    .child(accent_icon(
                                        IconName::SlidersHorizontal,
                                        cx.theme().primary,
                                        26.0,
                                    ))
                                    .child(
                                        div().text_sm().font_semibold().child("Keyboard Shortcuts"),
                                    ),
                            )
                            .children(shortcuts.into_iter().enumerate().map(
                                |(i, (keys, desc))| {
                                    h_flex()
                                        .px_4()
                                        .py_2p5()
                                        .justify_between()
                                        .items_center()
                                        .gap_3()
                                        .when(i < 7, |r| r.border_b_1().border_color(hairline))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(desc),
                                        )
                                        .child(guide_kbd(keys, cx))
                                },
                            )),
                    )
                    .child(
                        hairline_panel(cx)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(hairline)
                                    .gap_2()
                                    .items_center()
                                    .child(accent_icon(
                                        IconName::Crosshair,
                                        cx.theme().chart_2,
                                        26.0,
                                    ))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .child("Mouse, Pill & Chart Interactions"),
                                    ),
                            )
                            .children(mouse_tips.into_iter().enumerate().map(
                                |(i, (act, desc))| {
                                    v_flex()
                                        .px_4()
                                        .py_2p5()
                                        .gap_0p5()
                                        .when(i < 5, |r| r.border_b_1().border_color(hairline))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child(act),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(desc),
                                        )
                                },
                            )),
                    ),
            )
            .child(
                hairline_panel(cx)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .px_4()
                            .py_3()
                            .border_b_1()
                            .border_color(hairline)
                            .gap_2()
                            .items_center()
                            .child(accent_icon(IconName::Info, cx.theme().chart_1, 26.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .child("Telemetry & Metric Glossary"),
                            ),
                    )
                    .children(glossary.into_iter().enumerate().map(|(i, (term, def))| {
                        h_flex()
                            .px_4()
                            .py_3()
                            .gap_4()
                            .items_start()
                            .flex_wrap()
                            .when(i < 4, |r| r.border_b_1().border_color(hairline))
                            .child(
                                div()
                                    .w(px(210.))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(term),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(240.))
                                    .text_xs()
                                    .line_height(rems(1.18))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(def),
                            )
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::TOUR_STEPS;
    use omnimeter_core::config::Config;
    use omnimeter_ipc::shm::StudioPage;

    #[test]
    fn tour_steps_and_guide_route_are_well_formed() {
        assert_eq!(TOUR_STEPS.len(), 9);
        for step in &TOUR_STEPS {
            assert!(!step.title.trim().is_empty());
            assert!(!step.summary.trim().is_empty());
            assert!(!step.bullets.is_empty());
            assert!(!step.tip.trim().is_empty());
        }
        assert_eq!(StudioPage::from_name("guide"), StudioPage::Guide);
        assert_eq!(StudioPage::from_name("docs"), StudioPage::Guide);
        assert_eq!(StudioPage::from_name("tour"), StudioPage::Guide);
        assert_eq!(StudioPage::Guide.as_str(), "guide");
        assert!(!Config::default().tour_completed);
    }
}
