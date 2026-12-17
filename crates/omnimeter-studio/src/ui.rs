use crate::brand::tabular_nums;
use crate::{pages, theme_engine, OmniStudio};
use gpui_kit::assets::IconName;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, rems, App, Context, Div, ElementId, Hsla, ParentElement, Pixels, Role, Stateful,
    Styled,
};

pub(crate) const STUDIO_CONTENT_MAX: f32 = 1100.0;

pub(crate) fn page_spacing(width: f32) -> (Pixels, Pixels) {
    let scale = ((width - 560.0) / 580.0).clamp(0.0, 1.0);
    (
        px((16.0 + 16.0 * scale).round()),
        px((14.0 + 10.0 * scale).round()),
    )
}

pub(crate) struct SidebarRailLayout {
    pub(crate) item_h: f32,
    pub(crate) hdr_h: f32,
    pub(crate) gap: f32,
    pub(crate) py: f32,
    pub(crate) div_py: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) footer_reserve_h: f32,
}

/// Computes fixed-rhythm sidebar row geometry and bottom dock scroll clearance.
pub(crate) fn sidebar_rail_layout(
    text_scale: f32,
    expansion: f32,
    show_bandwidth: bool,
) -> SidebarRailLayout {
    let row_scale = text_scale.clamp(1.0, 1.38);
    let hdr_scale = text_scale.clamp(1.0, 1.25);
    let footer_reserve_h = if expansion < 0.72 {
        64.0
    } else if show_bandwidth {
        152.0 * hdr_scale
    } else {
        114.0 * hdr_scale
    };
    SidebarRailLayout {
        item_h: 38.0 * row_scale,
        hdr_h: 22.0 * hdr_scale,
        gap: 4.0,
        py: 10.0,
        div_py: 6.0,
        footer_reserve_h,
    }
}

pub(crate) fn studio_sidebar_width(expansion: f32, text_scale: f32) -> f32 {
    let expanded_w = 216.0 * text_scale.clamp(1.0, 1.48);
    64.0 + (expanded_w - 64.0) * expansion
}

pub(crate) fn accent_icon(icon: IconName, accent: Hsla, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_lg()
        .bg(accent.opacity(0.13))
        .child(Icon::new(icon).size(px(size * 0.53)).text_color(accent))
}

/// Sleek hairline-bordered obsidian band (no stacked box-in-box borders inside).
pub(crate) fn hairline_panel(cx: &App) -> Div {
    v_flex()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().secondary)
}

/// Responsive page header strip: uses `22 / 28` compact title below 620 px and `26 / 32` wide.
pub(crate) fn page_header_for(
    vw: f32,
    description: &str,
    icon: IconName,
    title: impl Into<String>,
    right: gpui_kit::AnyElement,
    cx: &App,
) -> Div {
    let compact = pages::eff_viewport_w(vw, cx) < pages::COMPACT_PAGE_MAX_WIDTH;
    let title_sz = if compact { rems(1.375) } else { rems(1.625) };
    let title_lh = if compact { rems(1.75) } else { rems(2.0) };
    let icon_sz = if compact { 36.0 } else { 44.0 };
    h_flex()
        .w_full()
        .pb_4()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .min_w_0()
                .child(accent_icon(icon, cx.theme().primary, icon_sz))
                .child(
                    v_flex()
                        .gap_0p5()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(title_sz)
                                .line_height(title_lh)
                                .font_semibold()
                                .text_color(cx.theme().foreground)
                                .child(title.into()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(description.to_string()),
                        ),
                ),
        )
        .child(right)
}

/// Recessed inset well inside panels for secondary containers.
pub(crate) fn inset_well(cx: &App) -> Div {
    v_flex()
        .p_3()
        .gap_2()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border.opacity(0.65))
        .bg(cx.theme().muted)
}

/// Clickable tile/swatch with crisp tactile button cap lift, pointer cursor, keyboard focus ring, and hover border brightening.
pub(crate) fn interactive_card(id: impl Into<ElementId>, active: bool, cx: &App) -> Stateful<Div> {
    let hover_bg = cx.theme().button_hover;
    let hover_border = cx.theme().foreground.opacity(0.28);
    let focus_ring = cx.theme().ring;
    div()
        .id(id)
        .role(Role::Button)
        .focusable()
        .tab_stop(true)
        .focus_visible(move |s| s.border_2().border_color(focus_ring))
        .cursor_pointer()
        .p_3p5()
        .rounded_xl()
        .border_1()
        .border_color(if active {
            cx.theme().primary
        } else {
            cx.theme().border
        })
        .bg(if active {
            cx.theme().primary.opacity(0.11)
        } else {
            cx.theme().button
        })
        .shadow(theme_engine::control_shadow(cx.theme().is_dark()))
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
}

/// Passive read-only metadata label — flat/borderless so it NEVER mimics clickable buttons.
pub(crate) fn meta_chip(label: &str, dot_color: Option<Hsla>, cx: &App) -> Div {
    h_flex()
        .gap_1p5()
        .items_center()
        .px_2()
        .py_0p5()
        .rounded_md()
        .bg(cx.theme().background.opacity(0.55))
        .when_some(dot_color, |row, col| {
            row.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(col))
        })
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string()),
        )
}

impl OmniStudio {
    pub(crate) fn kpi_cell(
        &self,
        title: &str,
        primary: String,
        sub: String,
        accent: Hsla,
        icon: IconName,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .flex_1()
            .min_w_0()
            .px_4()
            .py_4()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_medium()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(title.to_string()),
                    )
                    .child(accent_icon(icon, accent, 27.0)),
            )
            .child(
                div()
                    .text_size(rems(1.625))
                    .line_height(rems(2.0))
                    .font_features(tabular_nums())
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .child(primary),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(sub),
            )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn radial_cell(
        &self,
        id: &str,
        title: &str,
        pct: f32,
        headline: String,
        sub1: String,
        sub2: String,
        accent: Hsla,
        icon: IconName,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .flex_1()
            .min_w_0()
            .px_4()
            .py_4()
            .gap_3p5()
            .items_center()
            .child(
                ProgressCircle::new(id.to_string())
                    .value(if pct.is_finite() {
                        pct.clamp(0.0, 100.0)
                    } else {
                        0.0
                    })
                    .color(accent)
                    .w(px(54.))
                    .h(px(54.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_xs()
                            .font_features(tabular_nums())
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(if pct.is_finite() {
                                format!("{:.0}%", pct)
                            } else {
                                "—".into()
                            }),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(Icon::new(icon).xsmall().text_color(accent))
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(title.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .truncate()
                            .child(headline),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(sub1),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(sub2),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::sidebar_rail_layout;

    #[test]
    fn sidebar_rail_keeps_fixed_row_size_and_clears_floating_footer() {
        let collapsed = sidebar_rail_layout(1.0, 0.0, true);
        let overview = sidebar_rail_layout(1.0, 1.0, false);
        let full = sidebar_rail_layout(1.0, 1.0, true);

        assert_eq!(collapsed.item_h, 38.0);
        assert_eq!(overview.item_h, 38.0);
        assert_eq!(full.item_h, 38.0);
        assert!(collapsed.footer_reserve_h < overview.footer_reserve_h);
        assert!(overview.footer_reserve_h < full.footer_reserve_h);
    }
}
