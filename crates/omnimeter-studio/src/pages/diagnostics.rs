use crate::brand::{rssi_accent, tabular_nums};
use crate::charts::{smooth_sparkline, ChartSeries, TelemetryAreaChart};
use crate::pages::{
    chart_readout_slot, eff_viewport_w, info_popover, section_heading, step_chart_focus,
    truncate_middle,
};
use crate::{
    hairline_panel, inset_well, meta_chip, page_header_for, page_spacing, OmniStudio, SocketFilter,
    STUDIO_CONTENT_MAX,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme, Disableable, Icon, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, ClipboardItem, Context, IntoElement, KeyDownEvent, ParentElement, Role, Styled,
};
use omnimeter_core::config::Connection;
use omnimeter_core::format;
use omnimeter_sensors::network::AdapterKind;

fn socket_endpoint(address: &str, port: u16) -> String {
    if address.contains(':') {
        format!("[{address}]:{port}")
    } else {
        format!("{address}:{port}")
    }
}

impl OmniStudio {
    pub(crate) fn render_diagnostics(&self, vw: f32, cx: &Context<Self>) -> impl IntoElement {
        let (pad, gap) = page_spacing(vw);
        let hairline = cx.theme().border.opacity(0.70);
        let latest = self.snap.latest().unwrap_or_default();
        let ping_targets = ["1.1.1.1", "8.8.8.8", "9.9.9.9"];
        let rssi_bars = if !self.snap.is_fresh() || self.snap.wifi_ssid.is_empty() {
            0
        } else if self.snap.wifi_rssi_dbm >= -55 {
            4
        } else if self.snap.wifi_rssi_dbm >= -67 {
            3
        } else if self.snap.wifi_rssi_dbm >= -78 {
            2
        } else {
            1
        };

        let sock_q_raw = self
            .socket_search
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        let sock_tokens: Vec<&str> = sock_q_raw.split_whitespace().collect();
        let sock_filter = self.socket_filter;
        let mut filtered_sockets: Vec<_> = self
            .sockets
            .iter()
            .filter(|s| match sock_filter {
                SocketFilter::All => true,
                SocketFilter::TcpV4 => s.proto == "TCPv4",
                SocketFilter::TcpV6 => s.proto == "TCPv6",
                SocketFilter::Udp => s.proto == "UDPv4" || s.proto == "UDPv6",
                SocketFilter::Established => s.state == "ESTABLISHED",
                SocketFilter::Listening => s.state == "LISTEN",
            })
            .filter(|s| {
                if sock_tokens.is_empty() {
                    return true;
                }
                let pname = self.pid_names.get(&s.pid).map(|n| n.as_str()).unwrap_or("");
                let hay = format!(
                    "{} {} {} {}:{} {}:{} {}",
                    s.pid,
                    pname,
                    s.proto,
                    s.local_addr,
                    s.local_port,
                    s.remote_addr,
                    s.remote_port,
                    s.state
                )
                .to_ascii_lowercase();
                sock_tokens.iter().all(|tok| hay.contains(tok))
            })
            .collect();
        let sock_q = sock_q_raw;
        let matched_sockets = filtered_sockets.len();
        filtered_sockets.truncate(self.socket_limit);

        let fresh = self.snap.is_fresh();
        let (ping_headline, ping_missed) = self.recent_ping_headline();
        let recent_rtt = omnimeter_ipc::shm::TelemetrySample::recent_ping_for_target(
            &self.snap.samples,
            &self.cfg.ping_target,
            2,
        );
        let reply = fresh && recent_rtt.is_some();
        let ping_history =
            omnimeter_ipc::shm::probe_readings(&self.snap.samples, &self.cfg.ping_target, 60);
        let measured: Vec<_> = ping_history
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .collect();
        let ping_quality = if ping_history.is_empty() {
            "Waiting for probes".to_string()
        } else {
            let unanswered = ping_history.len() - measured.len();
            let loss = unanswered as f32 * 100.0 / ping_history.len() as f32;
            let jitter = omnimeter_sensors::probe::reply_jitter(&ping_history)
                .map(|ms| format!("Jitter {ms:.1} ms · "))
                .unwrap_or_default();
            format!(
                "{jitter}Loss {loss:.1}% · {unanswered}/{} unanswered",
                ping_history.len()
            )
        };
        let ping_max = measured.iter().copied().fold(0.0_f32, f32::max);
        let stats = if measured.is_empty() {
            "No replies in this window".to_string()
        } else {
            let min = measured.iter().copied().fold(f32::MAX, f32::min);
            let avg = measured.iter().sum::<f32>() / measured.len() as f32;
            format!(
                "Min {} · Avg {} · Max {}",
                format::latency(min),
                format::latency(avg),
                format::latency(ping_max)
            )
        };
        let ping_y_hi = (ping_max * 1.25).max(55.0);
        let rtt_for_col = recent_rtt.map(|(ms, _)| ms).unwrap_or(latest.ping_ms);
        let ping_line_col = if !reply {
            cx.theme().muted_foreground
        } else if rtt_for_col >= self.cfg.alerts.high_ping_ms {
            cx.theme().red
        } else if ping_missed || rtt_for_col >= 50.0 {
            cx.theme().yellow
        } else {
            cx.theme().green
        };

        let ping_cell = v_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::Activity).small().text_color(ping_line_col))
                            .child(div().text_xs().font_medium().text_color(cx.theme().muted_foreground).child("ICMP LATENCY & JITTER")),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .when(self.cfg.ping_gateway && self.snap.gateway_ip.is_empty(), |row| {
                                row.child(meta_chip("Gateway unavailable", None, cx))
                            })
                            .when(self.cfg.ping_gateway && !self.snap.gateway_ip.is_empty(), |row| {
                                let gw_ok = latest.valid_mask & omnimeter_ipc::shm::VALID_GATEWAY_PING != 0 && latest.gateway_ping_ms.is_finite();
                                let gw_txt = if gw_ok {
                                    format!("GW {}: {:.0} ms", self.snap.gateway_ip, latest.gateway_ping_ms)
                                } else {
                                    format!("GW {}: unreachable", self.snap.gateway_ip)
                                };
                                let gw_col = if gw_ok && latest.gateway_ping_ms < 25.0 {
                                    Some(cx.theme().green)
                                } else {
                                    Some(cx.theme().yellow)
                                };
                                row.child(meta_chip(&gw_txt, gw_col, cx))
                            })
                            .when(fresh && (latest.valid_mask & omnimeter_ipc::shm::VALID_DNS_PING) != 0 && latest.dns_rtt_ms.is_finite(), |row| {
                                let dcol = if latest.dns_rtt_ms < 40.0 { cx.theme().green } else { cx.theme().yellow };
                                row.child(meta_chip(&format!("DNS {:.0} ms", latest.dns_rtt_ms), Some(dcol), cx))
                            })
                            .child(meta_chip(
                                &self.cfg.ping_target,
                                Some(ping_line_col),
                                cx,
                            )),
                    ),
            )
            .child(
                h_flex()
                    .items_baseline()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .min_w_0()
                            .items_baseline()
                            .gap_2p5()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_2xl()
                                    .font_features(tabular_nums())
                                    .font_semibold()
                                    .text_color(cx.theme().foreground)
                                    .child(ping_headline),
                            )
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_xs()
                                            .font_features(tabular_nums())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(ping_quality),
                                    )
                                    .child(info_popover(
                                        "diag-ping-quality-info",
                                        "Jitter & Loss",
                                        "Explain ICMP jitter and packet loss calculation",
                                        "Jitter measures RFC-style consecutive ICMP delta variation; Loss counts timed-out probes out of the last 60 attempts.".into(),
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_xs()
                            .font_features(tabular_nums())
                            .text_color(cx.theme().muted_foreground)
                            .child(meta_chip(&stats, None, cx)),
                    ),
            )
            .child(
                inset_well(cx)
                    .h(px((62.0 * crate::pages::text_scale(cx).clamp(1.0, 1.35)).round()))
                    .p_2()
                    .child(smooth_sparkline(
                        ping_history,
                        ping_line_col,
                        1.85,
                        0.22,
                        Some((0.0, ping_y_hi)),
                        vec![
                            (20.0, cx.theme().green.opacity(0.26)),
                            (50.0, cx.theme().yellow.opacity(0.32)),
                        ],
                        true,
                    )),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .children(ping_targets.into_iter().map(|t| {
                        let active = self.cfg.ping_target == t;
                        Button::new(format!("ping-t-{t}"))
                            .small()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.outline())
                            .label(t)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_ping_target(t, window, cx);
                            }))
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(185.))
                            .gap_1p5()
                            .items_center()
                            .child(div().flex_1().min_w(px(110.)).child(Input::new(&self.ping_input).small().aria_label("Ping target hostname or IP address")))
                            .child(
                                Button::new("ping-apply")
                                    .small()
                                    .outline()
                                    .label("Apply")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let t = this.ping_input.read(cx).value().to_string();
                                        this.apply_ping_target(&t, window, cx);
                                    })),
                            ),
                    ),
            )
            .when_some(self.ping_error.clone(), |col, err| {
                col.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().red)
                        .child(err),
                )
            });

        let wifi_col = rssi_accent(self.snap.wifi_rssi_dbm, cx);
        let wifi_cell = v_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::Wifi).small().text_color(
                                if rssi_bars == 0 {
                                    cx.theme().muted_foreground
                                } else {
                                    wifi_col
                                },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("WI-FI PHY & SIGNAL"),
                            ),
                    )
                    .child(h_flex().gap_1().items_end().children((1..=4).map(|b| {
                        div().w(px(4.)).h(px(4. + b as f32 * 3.5)).rounded_sm().bg(
                            if b <= rssi_bars {
                                wifi_col
                            } else {
                                cx.theme().muted
                            },
                        )
                    }))),
            )
            .child(
                div()
                    .text_2xl()
                    .font_semibold()
                    .text_color(cx.theme().foreground)
                    .truncate()
                    .child(if rssi_bars == 0 {
                        "Wi-Fi unavailable".into()
                    } else {
                        self.snap.wifi_ssid.clone()
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .font_features(tabular_nums())
                    .text_color(cx.theme().muted_foreground)
                    .child(if rssi_bars == 0 {
                        "No current Wi-Fi reading from Windows.".to_string()
                    } else {
                        let rx = if self.snap.wifi_link_mbps > 0 {
                            format!("RX {} Mbps", self.snap.wifi_link_mbps)
                        } else {
                            "RX —".into()
                        };
                        let tx = if self.snap.wifi_tx_mbps > 0 {
                            format!(" · TX {} Mbps", self.snap.wifi_tx_mbps)
                        } else {
                            String::new()
                        };
                        format!("{} dBm · {rx}{tx}", self.snap.wifi_rssi_dbm)
                    }),
            )
            .when(
                rssi_bars > 0
                    && (!self.snap.wifi_phy.is_empty()
                        || self.snap.wifi_channel > 0
                        || self.snap.wifi_band_ghz > 0),
                |col| {
                    col.child(
                        h_flex()
                            .flex_wrap()
                            .gap_1p5()
                            .items_center()
                            .when(!self.snap.wifi_phy.is_empty(), |r| {
                                r.child(meta_chip(&self.snap.wifi_phy, Some(wifi_col), cx))
                            })
                            .when(self.snap.wifi_band_ghz > 0, |r| {
                                let band = match self.snap.wifi_band_ghz {
                                    2 => "2.4 GHz",
                                    5 => "5 GHz",
                                    6 => "6 GHz",
                                    b => return r.child(meta_chip(&format!("{b} GHz"), None, cx)),
                                };
                                r.child(meta_chip(band, None, cx))
                            })
                            .when(self.snap.wifi_channel > 0, |r| {
                                r.child(meta_chip(
                                    &format!("Ch {}", self.snap.wifi_channel),
                                    None,
                                    cx,
                                ))
                            }),
                    )
                },
            );

        let is_auto_conn = self.cfg.connection == Connection::Auto;
        let is_all_conn = self.cfg.connection == Connection::All;

        v_flex()
            .w_full()
            .max_w(px(STUDIO_CONTENT_MAX))
            .mx_auto()
            .p(pad)
            .gap(gap)
            .child(page_header_for(
                vw,
                "Inspect adapters, response times and connections",
                IconName::Network,
                "Network & Ping",
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .flex_wrap()
                    .when(!self.snap.network_key.is_empty(), |row| {
                        row.child(meta_chip(&self.snap.network_key, None, cx))
                    })
                    .when(
                        (latest.net_flags & (omnimeter_ipc::shm::NET_FLAG_METERED_OS | omnimeter_ipc::shm::NET_FLAG_METERED_RULE)) != 0
                            || self.snap.network_metered,
                        |row| {
                            let label = if (latest.net_flags & omnimeter_ipc::shm::NET_FLAG_METERED_OS) != 0 {
                                "Metered (OS) · Probes Throttled"
                            } else {
                                "Metered (Rule) · Probes Throttled"
                            };
                            row.child(meta_chip(label, Some(cx.theme().yellow), cx))
                        },
                    )
                    .when_some(self.cfg.limits.active_network_quota(&self.snap.wifi_ssid, &self.snap.iface_name), |row, nq| {
                        row.child(meta_chip(
                            &format!("Net Cap: {:.1} {}/day", nq.daily_gb, format::gigabytes_unit(self.cfg.limits.decimal_gb)),
                            Some(cx.theme().primary),
                            cx,
                        ))
                    })
                    .child(
                        Button::new("diag-refresh")
                            .small()
                            .outline()
                            .disabled(self.diagnostics_busy)
                            .icon(IconName::RefreshCw)
                            .label(if self.diagnostics_busy { "Refreshing..." } else { "Refresh" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_diagnostics(cx);
                            })),
                    )
                    .child(
                        Button::new("conn-auto-wan")
                            .small()
                            .when(is_auto_conn, |b| b.primary().label("Auto Primary"))
                            .when(!is_auto_conn, |b| b.outline().label("Auto Primary"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.connection = Connection::Auto;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .child(
                        Button::new("conn-all-ifaces")
                            .small()
                            .when(is_all_conn, |b| b.primary().label("All Interfaces"))
                            .when(!is_all_conn, |b| b.outline().label("All Interfaces"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cfg.connection = Connection::All;
                                this.save_and_apply(window, cx);
                            })),
                    )
                    .into_any_element(),
                cx,
            ))
            // Unified Latency + Wi-Fi Hairline Band
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child(if eff_viewport_w(vw, cx) >= 860.0 {
                        h_flex()
                            .w_full()
                            .items_stretch()
                            .child(ping_cell.border_r_1().border_color(hairline))
                            .child(wifi_cell)
                            .into_any_element()
                    } else {
                        v_flex()
                            .w_full()
                            .child(ping_cell.border_b_1().border_color(hairline))
                            .child(wifi_cell)
                            .into_any_element()
                    }),
            )
            // Historical Packet Loss % & DNS Latency (Minute TSDB)
            .when(self.db_minute_cache.len() >= 2, |page| {
                #[derive(Clone)]
                struct LossDnsPt {
                    label: String,
                    loss_pct: f64,
                    dns_ms: f64,
                }
                let use_24h = self.cfg.use_24h_clock();
                let mut mins = self.db_minute_cache.clone();
                mins.sort_by_key(|m| m.ts);
                let mut any_loss = false;
                let mut any_dns = false;
                let mut max_val = 10.0_f64;
                let pts: Vec<LossDnsPt> = mins
                    .into_iter()
                    .filter(|m| m.ping_sample_count > 0 || m.loss_pct > 0.0 || m.dns_avg_ms > 0.0)
                    .filter_map(|m| {
                        let dt = chrono::DateTime::from_timestamp(m.ts, 0)?
                            .with_timezone(&chrono::Local);
                        let loss = if (m.ping_sample_count > 0 || m.loss_pct > 0.0)
                            && m.loss_pct.is_finite()
                        {
                            f64::from(m.loss_pct).clamp(0.0, 100.0)
                        } else {
                            f64::NAN
                        };
                        let dns = if m.dns_avg_ms.is_finite() && m.dns_avg_ms > 0.0 {
                            f64::from(m.dns_avg_ms)
                        } else {
                            f64::NAN
                        };
                        if loss.is_finite() && loss > 0.0 {
                            any_loss = true;
                        }
                        if dns.is_finite() && dns > 0.0 {
                            any_dns = true;
                        }
                        if loss.is_finite() {
                            max_val = max_val.max(loss);
                        }
                        if dns.is_finite() {
                            max_val = max_val.max(dns);
                        }
                        Some(LossDnsPt {
                            label: format::clock_hm(dt, use_24h),
                            loss_pct: loss,
                            dns_ms: dns,
                        })
                    })
                    .collect();
                if pts.len() < 2 {
                    return page;
                }
                let y_hi = (max_val * 1.2).max(20.0);
                let loss_samples: Vec<f64> =
                    pts.iter().map(|p| p.loss_pct).filter(|v| v.is_finite()).collect();
                let avg_loss = if loss_samples.is_empty() {
                    0.0
                } else {
                    loss_samples.iter().sum::<f64>() / loss_samples.len() as f64
                };
                let dns_samples: Vec<f64> =
                    pts.iter().map(|p| p.dns_ms).filter(|v| v.is_finite() && *v > 0.0).collect();
                let dns_summary = if dns_samples.is_empty() {
                    "DNS unmeasured".to_string()
                } else {
                    let avg_dns =
                        dns_samples.iter().sum::<f64>() / dns_samples.len() as f64;
                    format!("DNS Avg {avg_dns:.1} ms")
                };
                let red = cx.theme().red;
                let blue = cx.theme().chart_2;
                let focus_ring = cx.theme().ring;
                let pt_count = pts.len();
                let focus_ix = self.diag_focus_ix.filter(|&i| i < pt_count);
                let readout = if let Some(pt) = focus_ix.and_then(|i| pts.get(i)) {
                    let loss_txt = if pt.loss_pct.is_finite() {
                        format!("{:.1}%", pt.loss_pct)
                    } else {
                        "—".into()
                    };
                    let dns_txt = if pt.dns_ms.is_finite() {
                        format!("{:.1} ms", pt.dns_ms)
                    } else {
                        "—".into()
                    };
                    format!("Focused {} · Loss {loss_txt} · DNS {dns_txt}", pt.label)
                } else {
                    "Tab to focus chart · ←/→ inspect minute · Esc clear".to_string()
                };
                page.child(
                    hairline_panel(cx)
                        .w_full()
                        .p_4()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .flex_wrap()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(section_heading(
                                            Some(IconName::Activity),
                                            "Packet Loss % & DNS Latency History",
                                            cx,
                                        ))
                                        .child(meta_chip(
                                            &format!("Avg Loss {avg_loss:.1}%"),
                                            Some(if avg_loss > 2.0 {
                                                red
                                            } else {
                                                cx.theme().green
                                            }),
                                            cx,
                                        ))
                                        .child(meta_chip(&dns_summary, None, cx)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(if any_dns {
                                            format!("{pt_count}m window · Loss (%) & DNS (ms)")
                                        } else {
                                            format!(
                                                "{pt_count}m window · Run DNS Lookup below to record resolver timing"
                                            )
                                        }),
                                ),
                        )
                        .when(!any_loss && !any_dns, |p| {
                            p.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("0.0% packet loss recorded across this minute window."),
                            )
                        })
                        .child(
                            div()
                                .id("diag-loss-dns-hit")
                                .role(Role::Image)
                                .aria_label("Packet loss and DNS latency history chart. Use Left and Right arrow keys to inspect minutes, Escape to clear.")
                                .focusable()
                                .tab_stop(true)
                                .rounded_md()
                                .border_1()
                                .border_color(gpui_kit::transparent_black())
                                .focus_visible(move |s| s.border_color(focus_ring))
                                .w_full()
                                .h(px(120.))
                                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                                    let cur = this.diag_focus_ix.filter(|&i| i < pt_count);
                                    if let Some(next_ix) =
                                        step_chart_focus(cur, ev.keystroke.key.as_str(), pt_count)
                                    {
                                        this.diag_focus_ix = next_ix;
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    TelemetryAreaChart::new(
                                        "diag-loss-dns-chart",
                                        pts,
                                        |p: &LossDnsPt| p.label.clone().into(),
                                    )
                                    .interactive(!self.palette_open && self.palette_t <= 0.01)
                                    .focused_index(focus_ix)
                                    .series(
                                        ChartSeries::new("Loss %", red, 2.0, |p: &LossDnsPt| {
                                            p.loss_pct
                                        })
                                        .fill_alpha(0.24, 0.02),
                                    )
                                    .series(
                                        ChartSeries::new("DNS ms", blue, 1.8, |p: &LossDnsPt| {
                                            p.dns_ms
                                        })
                                        .fill_alpha(0.14, 0.01),
                                    )
                                    .y_domain(0.0, y_hi)
                                    .y_tick_count(4)
                                    .x_tick_count(if pt_count >= 10 { 5 } else { pt_count })
                                    .y_tick_format(|v| format!("{v:.0}"))
                                    .tooltip_value(
                                        |p: &LossDnsPt, _, _| -> gpui_kit::SharedString {
                                            let loss_txt = if p.loss_pct.is_finite() {
                                                format!("{:.1}%", p.loss_pct)
                                            } else {
                                                "—".into()
                                            };
                                            let dns_txt = if p.dns_ms.is_finite() {
                                                format!("{:.1} ms", p.dns_ms)
                                            } else {
                                                "—".into()
                                            };
                                            format!("Loss {loss_txt} · DNS {dns_txt}").into()
                                        },
                                    ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(chart_readout_slot(
                                    readout.clone(),
                                    focus_ix.is_some(),
                                    cx,
                                ))
                                .when(focus_ix.is_some(), |r| {
                                    r.child(
                                        div()
                                            .w(px(1.))
                                            .h(px(1.))
                                            .overflow_hidden()
                                            .child(LiveRegion::new("diag-loss-dns-aria", readout)),
                                    )
                                }),
                        ),
                )
            })
            // Network Diagnostic Tools (Traceroute + Timed DNS Resolution)
            .child(
                hairline_panel(cx)
                    .w_full()
                    .p_4()
                    .gap_3()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(section_heading(Some(IconName::Crosshair), "Path Traceroute, DNS & Bandwidth", cx)),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(div().w(px(210.)).child(Input::new(&self.trace_input).small().aria_label("Traceroute and DNS lookup target host")))
                                    .child(
                                        Button::new("diag-run-trace")
                                            .small()
                                            .primary()
                                            .disabled(self.trace_busy)
                                            .label(if self.trace_busy { "Tracing..." } else { "Traceroute" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let host = this.trace_input.read(cx).value().to_string();
                                                this.run_traceroute_async(host, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("diag-run-dns")
                                            .small()
                                            .outline()
                                            .disabled(self.dns_busy)
                                            .label(if self.dns_busy { "Resolving..." } else { "DNS Lookup" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let host = this.trace_input.read(cx).value().to_string();
                                                this.run_dns_lookup_async(host, cx);
                                            })),
                                    )
                                    .child(if self.speedtest_busy {
                                        Button::new("diag-stop-speed")
                                            .small()
                                            .danger()
                                            .label("Stop Download")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cancel_speedtest(cx);
                                            }))
                                    } else {
                                        Button::new("diag-run-speed")
                                            .small()
                                            .outline()
                                            .disabled(self.upload_speedtest_busy)
                                            .tooltip("Explicit opt-in check: downloads up to 10 MB over HTTPS from Cloudflare Speed CDN to measure actual throughput. Never runs automatically.")
                                            .label("Download Check (10 MB)")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.run_speedtest_opt_in_async(cx);
                                            }))
                                    })
                                    .child(if self.upload_speedtest_busy {
                                        Button::new("diag-stop-upload-speed")
                                            .small()
                                            .danger()
                                            .label("Stop Upload")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cancel_speedtest(cx);
                                            }))
                                    } else {
                                        Button::new("diag-run-upload-speed")
                                            .small()
                                            .outline()
                                            .disabled(self.speedtest_busy)
                                            .tooltip("Explicit opt-in check: uploads 4 MB over HTTPS to Cloudflare Speed CDN to measure actual upload throughput. Never runs automatically.")
                                            .label("Upload Check (4 MB)")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.run_upload_speedtest_opt_in_async(cx);
                                            }))
                                    }),
                            ),
                    )
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Throughput checks are 100% manual & opt-in (Download ~10 MB / Upload ~4 MB over TLS); background monitoring never runs speed tests."))
                    .when_some(self.speedtest_error.clone(), |col, err| {
                        col.child(div().text_xs().text_color(cx.theme().red).child(format!("Download check: {err}")))
                    })
                    .when_some(self.upload_speedtest_error.clone(), |col, err| {
                        col.child(div().text_xs().text_color(cx.theme().red).child(format!("Upload check: {err}")))
                    })
                    .when_some(self.speedtest_result, |col, (bytes, secs, bps)| {
                        let mbps = (bps * 8.0) / 1_000_000.0;
                        let disp = format::speed_with_base(bps, self.cfg.unit, self.cfg.decimals, self.cfg.limits.decimal_gb);
                        let xfer = format::bytes_with_unit(bytes, self.cfg.limits.decimal_gb);
                        col.child(
                            inset_well(cx).child(
                                h_flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .flex_wrap()
                                            .child(meta_chip(&format!("Down {mbps:.1} Mbps ({disp})"), Some(cx.theme().green), cx))
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format!("{xfer} transferred in {secs:.2}s"))),
                                    )
                                    .child(
                                        Button::new("diag-clear-speed")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::X)
                                            .accessibility_label("Clear speed check result")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.speedtest_result = None;
                                                this.speedtest_error = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                        )
                    })
                    .when_some(self.upload_speedtest_result, |col, (bytes, secs, bps)| {
                        let mbps = (bps * 8.0) / 1_000_000.0;
                        let disp = format::speed_with_base(bps, self.cfg.unit, self.cfg.decimals, self.cfg.limits.decimal_gb);
                        let xfer = format::bytes_with_unit(bytes, self.cfg.limits.decimal_gb);
                        col.child(
                            inset_well(cx).child(
                                h_flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .flex_wrap()
                                            .child(meta_chip(&format!("Up {mbps:.1} Mbps ({disp})"), Some(cx.theme().chart_2), cx))
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format!("{xfer} uploaded in {secs:.2}s"))),
                                    )
                                    .child(
                                        Button::new("diag-clear-upload-speed")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::X)
                                            .accessibility_label("Clear upload speed check result")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.upload_speedtest_result = None;
                                                this.upload_speedtest_error = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                        )
                    })
                    .when_some(self.dns_error.clone(), |col, err| {
                        col.child(div().text_xs().text_color(cx.theme().red).child(err))
                    })
                    .when_some(self.dns_result.clone(), |col, (host, ips, ms)| {
                        let ips_joined = ips.join(", ");
                        let ips_copy = ips_joined.clone();
                        col.child(
                            inset_well(cx)
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .flex_wrap()
                                                .child(meta_chip(&format!("DNS {ms:.1} ms"), Some(if ms < 35.0 { cx.theme().green } else { cx.theme().yellow }), cx))
                                                .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(host))
                                                .child(div().text_xs().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).child(ips_joined)),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .child(
                                                    Button::new("dns-copy-ips")
                                                        .xsmall()
                                                        .outline()
                                                        .icon(IconName::Copy)
                                                        .label("Copy IPs")
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            cx.write_to_clipboard(ClipboardItem::new_string(ips_copy.clone()));
                                                            this.status_is_err = false;
                                                            this.status_toast = Some(format!("Copied resolved IPs: {ips_copy}"));
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(
                                                    Button::new("dns-clear-res")
                                                        .xsmall()
                                                        .ghost()
                                                        .icon(IconName::X)
                                                        .accessibility_label("Clear DNS lookup result")
                                                        .tooltip("Clear DNS lookup result")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.dns_result = None;
                                                            this.dns_error = None;
                                                            cx.notify();
                                                        })),
                                                ),
                                        ),
                                ),
                        )
                    })
                    .when_some(self.trace_error.clone(), |col, err| {
                        col.child(div().text_xs().text_color(cx.theme().red).child(err))
                    })
                    .when(!self.trace_hops.is_empty(), |col| {
                        let hops = self.trace_hops.clone();
                        let trace_host = if self.trace_target_ran.is_empty() {
                            self.trace_input.read(cx).value().to_string()
                        } else {
                            self.trace_target_ran.clone()
                        };
                        col.child(
                            inset_well(cx)
                                .gap_1p5()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .pb_1()
                                        .border_b_1()
                                        .border_color(hairline.opacity(0.6))
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .child(meta_chip(&format!("Traceroute · {trace_host}"), Some(cx.theme().primary), cx))
                                                .child(meta_chip(&format!("{} hops", hops.len()), None, cx)),
                                        )
                                        .child(
                                            Button::new("trace-clear-res")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::X)
                                                .accessibility_label("Clear traceroute hops")
                                                .tooltip("Clear traceroute hops")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.trace_hops.clear();
                                                    this.trace_error = None;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .children(hops.into_iter().map(|hop| {
                                    let rtt_lbl = if hop.timed_out { "*".into() } else { format!("{:.1} ms", hop.rtt_ms) };
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .text_xs()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .min_w_0()
                                                .child(div().w(px(26.)).font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format!("{:02}", hop.ttl)))
                                                .child(div().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().foreground).truncate().child(if hop.addr.is_empty() { "Request timed out".into() } else { hop.addr })),
                                        )
                                        .child(meta_chip(&rtt_lbl, (!hop.timed_out).then_some(if hop.rtt_ms < 50.0 { cx.theme().green } else { cx.theme().yellow }), cx))
                                })),
                        )
                    }),
            )
            // Adapters hairline ledger (Active & physical/VPN interfaces first, disconnected virtual toggleable)
            .child({
                let mut sorted: Vec<_> = self.adapters.iter().collect();
                sorted.sort_by_key(|a| (
                    !a.up,
                    matches!(a.kind, AdapterKind::Virtual),
                    a.ipv4.as_deref().is_none_or(|ip| ip.starts_with("169.254.")),
                    a.name.to_lowercase(),
                ));
                let hidden_virtual = sorted
                    .iter()
                    .filter(|a| !a.up && matches!(a.kind, AdapterKind::Virtual))
                    .count();
                let visible_adapters: Vec<_> = if self.show_all_adapters || hidden_virtual == sorted.len() {
                    sorted
                } else {
                    sorted
                        .into_iter()
                        .filter(|a| a.up || !matches!(a.kind, AdapterKind::Virtual))
                        .collect()
                };
                let count = visible_adapters.len();
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .flex_wrap()
                            .child(section_heading(None, "Network Adapters & VPN Tunnels", cx))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .when(matches!(self.cfg.connection, Connection::Adapter { .. }), |row| {
                                        row.child(
                                            Button::new("diag-adapter-auto")
                                                .xsmall()
                                                .outline()
                                                .label("Auto Primary")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.cfg.connection = Connection::Auto;
                                                    this.status_is_err = false;
                                                    this.status_toast = Some("Primary adapter set to Automatic".into());
                                                    this.save_and_apply(window, cx);
                                                })),
                                        )
                                    })
                                    .when(hidden_virtual > 0, |row| {
                                        row.child(
                                            Button::new("toggle-virtual-adapters")
                                                .xsmall()
                                                .outline()
                                                .label(if self.show_all_adapters {
                                                    "Hide inactive virtual".to_string()
                                                } else {
                                                    format!("Show inactive virtual ({hidden_virtual})")
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.show_all_adapters = !this.show_all_adapters;
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            ),
                    )
                    .child(hairline_panel(cx).overflow_hidden().children(
                        visible_adapters.into_iter().enumerate().map(move |(i, a)| {
                            let is_selected = matches!(&self.cfg.connection, Connection::Adapter { id, .. } if id == &a.id);
                            let id = a.id.clone();
                            let name = a.name.clone();
                            let kind_tag = match a.kind {
                                AdapterKind::WiFi => "Wi-Fi",
                                AdapterKind::Ethernet => "Ethernet",
                                AdapterKind::VpnTunnel => "Tunnel / VPN",
                                AdapterKind::Virtual => "Virtual",
                            };
                            let speed_lbl = if a.link_speed > 0 && a.link_speed < 1_000_000_000_000_000 {
                                if a.link_speed >= 1_000_000_000 {
                                    Some(format!("{:.1} Gbps", a.link_speed as f64 / 1_000_000_000.0))
                                } else if a.link_speed >= 1_000_000 {
                                    Some(format!("{} Mbps", a.link_speed / 1_000_000))
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            let ip_copy = a.ipv4.clone();
                            let compact_list = |items: &[String]| -> Option<(String, String)> {
                                if items.is_empty() {
                                    return None;
                                }
                                let mut ordered: Vec<&str> = items.iter().filter(|s| !s.contains(':')).map(String::as_str).collect();
                                if ordered.is_empty() {
                                    ordered = items.iter().map(String::as_str).collect();
                                }
                                let shown = ordered.first().copied().unwrap_or("");
                                let extra = if items.len() > 1 {
                                    format!(" (+{})", items.len() - 1)
                                } else {
                                    String::new()
                                };
                                Some((format!("{shown}{extra}"), items.join(", ")))
                            };
                            let gw_info = compact_list(&a.gateways);
                            let dns_info = compact_list(&a.dns_servers);
                            let full_tip = {
                                let mut t = vec![a.description.clone()];
                                t.push(format!("IPv4: {}", a.ipv4.as_deref().unwrap_or("offline")));
                                if let Some((_, all_gw)) = &gw_info { t.push(format!("GW: {all_gw}")); }
                                if let Some((_, all_dns)) = &dns_info { t.push(format!("DNS: {all_dns}")); }
                                t.join(" · ")
                            };
                            let mut sub_parts = vec![a.description.clone()];
                            sub_parts.push(a.ipv4.as_deref().unwrap_or("offline").to_string());
                            if let Some((gw_short, _)) = &gw_info {
                                sub_parts.push(format!("GW {gw_short}"));
                            }
                            if let Some((dns_short, _)) = &dns_info {
                                sub_parts.push(format!("DNS {dns_short}"));
                            }
                            let sub_line = sub_parts.join("  ·  ");
                            let hover_bg = cx.theme().secondary_hover;
                            v_flex()
                                .id(format!("ad-row-{i}"))
                                .gap_1p5()
                                .px_4()
                                .py_3()
                                .when(is_selected, |r| r.bg(cx.theme().primary.opacity(0.08)))
                                .when(i + 1 < count, |r| r.border_b_1().border_color(hairline.opacity(0.65)))
                                .hover(move |s| s.bg(hover_bg))
                                .tooltip(move |window, cx| Tooltip::new(full_tip.clone()).build(window, cx))
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_center()
                                                .min_w_0()
                                                .flex_1()
                                                .child(div().w(px(6.)).h(px(6.)).rounded_full().flex_shrink_0().bg(if a.up { cx.theme().green } else { cx.theme().muted_foreground }))
                                                .child(div().text_sm().font_medium().text_color(cx.theme().foreground).truncate().child(a.name.clone()))
                                                .child(meta_chip(kind_tag, None, cx))
                                                .when_some(speed_lbl, |row, spd| row.child(meta_chip(&spd, None, cx))),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .flex_shrink_0()
                                                .when_some(ip_copy, |row, ip| {
                                                    row.child(
                                                        Button::new(format!("copy-ad-ip-{i}"))
                                                            .xsmall()
                                                            .outline()
                                                            .icon(IconName::Copy)
                                                            .label("Copy IP")
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                cx.write_to_clipboard(ClipboardItem::new_string(ip.clone()));
                                                                this.status_is_err = false;
                                                                this.status_toast = Some(format!("Copied IPv4 address {ip}"));
                                                                cx.notify();
                                                            })),
                                                    )
                                                })
                                                .child(
                                                    Button::new(format!("bind-ad-{i}"))
                                                        .small()
                                                        .when(is_selected, |b| b.primary().label("Active"))
                                                        .when(!is_selected, |b| b.outline().label("Bind"))
                                                        .on_click(cx.listener(move |this, _, window, cx| {
                                                            this.cfg.connection = Connection::Adapter { id: id.clone(), name: name.clone() };
                                                            this.save_and_apply(window, cx);
                                                        })),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .pl(px(14.))
                                        .text_xs()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(sub_line),
                                )
                        }),
                    ))
            })
            // Per-Network Usage Breakdown (30d) + Outage Timeline
            .child(
                hairline_panel(cx)
                    .w_full()
                    .overflow_hidden()
                    .child({
                        let net_max = self
                            .net_breakdown
                            .iter()
                            .map(|n| n.rx.saturating_add(n.tx))
                            .max()
                            .unwrap_or(1)
                            .max(1);
                        let net_col_panel = v_flex()
                            .flex_1()
                            .min_w_0()
                            .p_4()
                            .gap_2p5()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(section_heading(Some(IconName::Wifi), "Per-Network Usage (30d)", cx))
                                    .child(meta_chip(&format!("{} networks", self.net_breakdown.len()), None, cx)),
                            )
                            .when(self.net_breakdown.is_empty(), |col| {
                                col.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Per-SSID & adapter buckets appear here as minutes flush."))
                            })
                            .children(self.net_breakdown.iter().take(6).enumerate().map(|(ni, row)| {
                                let tot = row.rx.saturating_add(row.tx);
                                let share = (tot as f32 / net_max as f32 * 100.0).clamp(4.0, 100.0);
                                let dec = self.cfg.limits.decimal_gb;
                                v_flex()
                                    .py_1()
                                    .gap_1()
                                    .when(ni > 0, |r| r.border_t_1().border_color(hairline.opacity(0.45)))
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .gap_2()
                                            .flex_wrap()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .min_w_0()
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).truncate().child(row.network_key.clone()))
                                                    .child(meta_chip(if row.is_wifi { "Wi-Fi" } else { "Wired / Tunnel" }, None, cx))
                                                    .when(row.metered_secs > 0, |r| {
                                                        r.child(meta_chip(&format!("Metered {}", format::duration_compact(row.metered_secs)), Some(cx.theme().yellow), cx))
                                                    }),
                                            )
                                            .child(div().text_xs().font_features(tabular_nums()).text_color(cx.theme().muted_foreground).child(format!(
                                                "{} (↓{} ↑{})",
                                                format::bytes_with_unit(tot, dec),
                                                format::bytes_with_unit(row.rx, dec),
                                                format::bytes_with_unit(row.tx, dec),
                                            ))),
                                    )
                                    .child(div().w_full().h(px(3.5)).rounded_full().bg(cx.theme().muted).child(div().h_full().rounded_full().w(gpui_kit::relative(share / 100.0)).bg(cx.theme().primary)))
                            }));

                        let use_24h = self.cfg.use_24h_clock();
                        let outage_col_panel = v_flex()
                            .flex_1()
                            .min_w_0()
                            .p_4()
                            .gap_2p5()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(section_heading(Some(IconName::Activity), "Connectivity & Outage Timeline", cx))
                                    .child(meta_chip(
                                        if self.recent_outages.is_empty() { "0 outages" } else { "Recorded events" },
                                        if self.recent_outages.is_empty() { Some(cx.theme().green) } else { Some(cx.theme().yellow) },
                                        cx,
                                    )),
                            )
                            .when(self.recent_outages.is_empty(), |col| {
                                col.child(div().text_xs().text_color(cx.theme().muted_foreground).child("No recent outages logged (>= 3 consecutive probe timeouts while adapter was online)."))
                            })
                            .children(self.recent_outages.iter().take(6).enumerate().map(|(oi, ev)| {
                                let start_str = chrono::DateTime::from_timestamp(ev.start_ts, 0)
                                    .map(|dt| {
                                        let loc = dt.with_timezone(&chrono::Local);
                                        format!("{} {}", loc.format("%b %d"), format::clock_hm(loc, use_24h))
                                    })
                                    .unwrap_or_else(|| "Recent".into());
                                let dur = (ev.end_ts - ev.start_ts).max(1) as u64;
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .py_1()
                                    .when(oi > 0, |r| r.border_t_1().border_color(hairline.opacity(0.45)))
                                    .child(
                                        v_flex()
                                            .gap_0p5()
                                            .min_w_0()
                                            .child(
                                                h_flex()
                                                    .gap_1p5()
                                                    .items_center()
                                                    .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(start_str))
                                                    .child(meta_chip(&ev.target, Some(cx.theme().yellow), cx)),
                                            )
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(ev.detail.clone())),
                                    )
                                    .child(meta_chip(&format::duration_compact(dur), Some(cx.theme().red), cx))
                            }));

                        if eff_viewport_w(vw, cx) >= 900.0 {
                            h_flex()
                                .w_full()
                                .items_stretch()
                                .child(net_col_panel.border_r_1().border_color(hairline))
                                .child(outage_col_panel)
                                .into_any_element()
                        } else {
                            v_flex()
                                .w_full()
                                .child(net_col_panel.border_b_1().border_color(hairline))
                                .child(outage_col_panel)
                                .into_any_element()
                        }
                    }),
            )
            // Sockets table (Protocol/State filters + Process Name + PID + Selected Inspector + Jump-to-PID)
            .child(
                v_flex()
                    .gap_2()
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
                                    .flex_wrap()
                                    .child(section_heading(None, "Active Network Connections", cx))
                                    .child(meta_chip(&format!("{} of {} matches", filtered_sockets.len(), matched_sockets), None, cx))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Click any row for Host Lookup, Copy, or Jump to PID")),
                            )
                            .child(
                                div().flex_1().min_w(px(180.)).max_w(px(260.)).child(
                                    Input::new(&self.socket_search)
                                        .small()
                                        .aria_label("Filter active network connections")
                                        .cleanable(!sock_q.is_empty())
                                        .prefix(Icon::new(IconName::Search).small().text_color(cx.theme().muted_foreground)),
                                ),
                            ),
                    )
                    .child(
                        crate::pages::segmented_tabs(
                            "sock-filter",
                            match self.socket_filter {
                                SocketFilter::All => 0,
                                SocketFilter::TcpV4 => 1,
                                SocketFilter::TcpV6 => 2,
                                SocketFilter::Udp => 3,
                                SocketFilter::Established => 4,
                                SocketFilter::Listening => 5,
                            },
                            crate::pages::SegSize::XSmall,
                            ["All", "TCPv4", "TCPv6", "UDP", "Established", "Listening"],
                            cx.listener(|this, ix: &usize, _, cx| {
                                this.socket_filter = match *ix {
                                    1 => SocketFilter::TcpV4,
                                    2 => SocketFilter::TcpV6,
                                    3 => SocketFilter::Udp,
                                    4 => SocketFilter::Established,
                                    5 => SocketFilter::Listening,
                                    _ => SocketFilter::All,
                                };
                                this.socket_limit = 64;
                                cx.notify();
                            }),
                            cx,
                        ),
                    )
                    .when_some(self.selected_socket.clone(), |col, sel| {
                        let pid_live = self.pid_names.contains_key(&sel.pid);
                        let proc_label = self
                            .pid_names
                            .get(&sel.pid)
                            .cloned()
                            .unwrap_or_else(|| "Exited / short-lived process".into());
                        let has_remote = sel.remote_addr != "*"
                            && sel.remote_addr != "0.0.0.0"
                            && sel.remote_addr != "::";
                        let remote_disp = if !has_remote && sel.remote_port == 0 {
                            "Unbound / Any".to_string()
                        } else {
                            socket_endpoint(&sel.remote_addr, sel.remote_port)
                        };
                        let rdns = self.rdns_cache.get(&sel.remote_addr).cloned();
                        let remote_ip = sel.remote_addr.clone();
                        let pid_jump = sel.pid;
                        let local_disp = socket_endpoint(&sel.local_addr, sel.local_port);
                        let copy_txt = format!(
                            "{} (PID {}) · {} · Local {} -> Remote {}",
                            proc_label, sel.pid, sel.proto, local_disp, remote_disp
                        );
                        let endpoint_summary = truncate_middle(&format!("{local_disp} → {remote_disp}"), 58);
                        col.child(
                            h_flex()
                                .px_3()
                                .py_2()
                                .gap_2p5()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .rounded_lg()
                                .bg(cx.theme().primary.opacity(0.08))
                                .border_1()
                                .border_color(cx.theme().primary.opacity(0.35))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .text_xs()
                                        .child(meta_chip(sel.proto, Some(cx.theme().primary), cx))
                                        .child(div().font_semibold().text_color(cx.theme().foreground).child(format!("{proc_label} · PID {}", sel.pid)))
                                        .child(div().font_family(cx.theme().mono_font_family.clone()).text_color(cx.theme().muted_foreground).child(endpoint_summary))
                                        .when(!pid_live && pid_jump > 0, |r| r.child(meta_chip("PID exited", Some(cx.theme().yellow), cx)))
                                        .when_some(rdns, |r, host| r.child(meta_chip(&host, Some(cx.theme().chart_2), cx))),
                                )
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .when(has_remote && !self.rdns_cache.contains_key(&remote_ip), |r| {
                                            let ip = remote_ip.clone();
                                            let ip_pending = self.rdns_pending.contains(&remote_ip);
                                            r.child(
                                                Button::new("sock-rdns")
                                                    .xsmall()
                                                    .outline()
                                                    .disabled(ip_pending)
                                                    .label(if ip_pending { "Resolving…" } else { "Resolve Host" })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.resolve_socket_host(ip.clone(), cx);
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sock-copy")
                                                .xsmall()
                                                .outline()
                                                .icon(IconName::Copy)
                                                .label("Copy")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(copy_txt.clone()));
                                                    this.status_is_err = false;
                                                    this.status_toast = Some("Copied socket endpoint details".into());
                                                    cx.notify();
                                                })),
                                        )
                                        .when(pid_jump > 0, |r| {
                                            r.child(
                                                Button::new("sock-jump-pid")
                                                    .xsmall()
                                                    .primary()
                                                    .icon(IconName::Layers)
                                                    .label("Inspect in Apps")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.jump_to_pid(pid_jump, window, cx);
                                                    })),
                                            )
                                        })
                                        .child(
                                            Button::new("sock-deselect")
                                                .xsmall()
                                                .ghost()
                                                .label("Close")
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.selected_socket = None;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                    })
                    .child({
                        let compact_sockets = eff_viewport_w(vw, cx) < 680.0;
                        let no_sockets = filtered_sockets.is_empty();
                        let has_socket_filter = !sock_q.is_empty() || self.socket_filter != SocketFilter::All;
                        hairline_panel(cx)
                            .overflow_hidden()
                            .when(!compact_sockets, |panel| {
                                panel.child(
                                    h_flex()
                                        .py_2()
                                        .px_4()
                                        .gap_2()
                                        .bg(cx.theme().muted)
                                        .border_b_1()
                                        .border_color(hairline)
                                        .text_xs()
                                        .font_medium()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(div().w(px(168.)).flex_shrink_0().whitespace_nowrap().child("PROCESS · PID"))
                                        .child(div().w(px(62.)).flex_shrink_0().whitespace_nowrap().child("PROTO"))
                                        .child(div().flex_1().min_w(px(96.)).whitespace_nowrap().truncate().child("LOCAL ENDPOINT"))
                                        .child(div().flex_1().min_w(px(96.)).whitespace_nowrap().truncate().child("REMOTE ENDPOINT"))
                                        .child(div().w(px(108.)).flex_shrink_0().whitespace_nowrap().text_right().child("STATE")),
                                )
                            })
                            .when(no_sockets, |panel| {
                                panel.child(
                                    h_flex()
                                        .w_full()
                                        .p_4()
                                        .gap_3()
                                        .justify_between()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            v_flex()
                                                .gap_0p5()
                                                .child(div().text_xs().font_semibold().text_color(cx.theme().foreground).child(
                                                    if has_socket_filter {
                                                        "No active sockets match the current filter"
                                                    } else {
                                                        "No active TCP or UDP sockets reported"
                                                    },
                                                ))
                                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                                                    if has_socket_filter {
                                                        "Short-lived connections close quickly, or this process has no open sockets right now."
                                                    } else {
                                                        "Refresh diagnostics to re-scan system socket tables."
                                                    },
                                                )),
                                        )
                                        .when(has_socket_filter, |row| {
                                            row.child(
                                                Button::new("sock-empty-clear")
                                                    .xsmall()
                                                    .outline()
                                                    .label("Show All Sockets")
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.socket_filter = SocketFilter::All;
                                                        this.socket_search.update(cx, |inp, cx| inp.set_value("", window, cx));
                                                        cx.notify();
                                                    })),
                                            )
                                        }),
                                )
                            })
                            .children(filtered_sockets.into_iter().enumerate().map(|(i, s)| {
                                let proc_name = self
                                    .pid_names
                                    .get(&s.pid)
                                    .cloned()
                                    .unwrap_or_else(|| "Exited / short-lived".into());
                                let st_dot = match s.state {
                                    "ESTABLISHED" => Some(cx.theme().green),
                                    "LISTEN" => Some(cx.theme().blue),
                                    "UDP" => Some(cx.theme().chart_2),
                                    _ => Some(cx.theme().yellow),
                                };
                                let local_disp = socket_endpoint(&s.local_addr, s.local_port);
                                let remote = if (s.remote_addr == "0.0.0.0" || s.remote_addr == "*" || s.remote_addr == "::") && s.remote_port == 0 {
                                    "—".to_string()
                                } else {
                                    socket_endpoint(&s.remote_addr, s.remote_port)
                                };
                                let is_sel = self.selected_socket.as_ref() == Some(s);
                                let row_clone = s.clone();
                                let row_key_clone = s.clone();
                                let hover_bg = cx.theme().secondary_hover;
                                let focus_ring = cx.theme().ring;
                                let sock_a11y = format!("{proc_name} PID {} {} {} to {}", s.pid, s.proto, local_disp, remote);
                                if compact_sockets {
                                    v_flex()
                                        .id(("sock-row", i))
                                        .role(Role::Button)
                                        .aria_label(sock_a11y)
                                        .focusable()
                                        .tab_stop(true)
                                        .cursor_pointer()
                                        .py_2()
                                        .px_3()
                                        .gap_1()
                                        .text_xs()
                                        .when(is_sel, |r| r.bg(cx.theme().primary.opacity(0.10)))
                                        .hover(move |r| r.bg(hover_bg))
                                        .border_1()
                                        .border_color(gpui_kit::transparent_black())
                                        .focus_visible(move |s| s.border_color(focus_ring))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_socket = if this.selected_socket.as_ref() == Some(&row_clone) {
                                                None
                                            } else {
                                                Some(row_clone.clone())
                                            };
                                            cx.notify();
                                        }))
                                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                                            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                this.selected_socket = if this.selected_socket.as_ref() == Some(&row_key_clone) {
                                                    None
                                                } else {
                                                    Some(row_key_clone.clone())
                                                };
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        }))
                                        .child(
                                            h_flex()
                                                .justify_between()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    h_flex()
                                                        .gap_1p5()
                                                        .items_center()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(div().font_medium().text_color(cx.theme().foreground).truncate().child(proc_name))
                                                        .child(div().font_features(tabular_nums()).flex_shrink_0().text_color(cx.theme().muted_foreground).child(format!("{}", s.pid)))
                                                        .child(meta_chip(s.proto, None, cx)),
                                                )
                                                .child(div().flex_shrink_0().child(meta_chip(s.state, st_dot, cx))),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(cx.theme().muted_foreground)
                                                .child(format!("{local_disp} → {remote}")),
                                        )
                                        .into_any_element()
                                } else {
                                    h_flex()
                                        .id(("sock-row", i))
                                        .role(Role::Button)
                                        .aria_label(sock_a11y)
                                        .focusable()
                                        .tab_stop(true)
                                        .cursor_pointer()
                                        .py_2()
                                        .px_4()
                                        .gap_2()
                                        .items_center()
                                        .text_xs()
                                        .when(is_sel, |r| r.bg(cx.theme().primary.opacity(0.10)))
                                        .hover(move |r| r.bg(hover_bg))
                                        .border_1()
                                        .border_color(gpui_kit::transparent_black())
                                        .focus_visible(move |s| s.border_color(focus_ring))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_socket = if this.selected_socket.as_ref() == Some(&row_clone) {
                                                None
                                            } else {
                                                Some(row_clone.clone())
                                            };
                                            cx.notify();
                                        }))
                                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                                            if matches!(ev.keystroke.key.as_str(), "enter" | "space") {
                                                this.selected_socket = if this.selected_socket.as_ref() == Some(&row_key_clone) {
                                                    None
                                                } else {
                                                    Some(row_key_clone.clone())
                                                };
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        }))
                                        .child(
                                            h_flex()
                                                .w(px(168.))
                                                .flex_shrink_0()
                                                .gap_1p5()
                                                .items_center()
                                                .min_w_0()
                                                .child(div().font_medium().text_color(cx.theme().foreground).truncate().child(proc_name))
                                                .child(
                                                    div()
                                                        .font_features(tabular_nums())
                                                        .flex_shrink_0()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(format!("{}", s.pid)),
                                                ),
                                        )
                                        .child(div().w(px(62.)).flex_shrink_0().child(meta_chip(s.proto, None, cx)))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(96.))
                                                .truncate()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(cx.theme().foreground)
                                                .child(local_disp),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(96.))
                                                .truncate()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(if remote == "—" { cx.theme().muted_foreground } else { cx.theme().foreground })
                                                .child(remote),
                                        )
                                        .child(div().w(px(108.)).flex_shrink_0().flex().justify_end().child(meta_chip(s.state, st_dot, cx)))
                                        .into_any_element()
                                }
                            }))
                    }),
            )
            .when(matched_sockets > self.socket_limit, |page| page.child(
                Button::new("sockets-more").outline().small().label("Show 64 more connections")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.socket_limit = this.socket_limit.saturating_add(64);
                        cx.notify();
                    }))
            ))
    }
}
