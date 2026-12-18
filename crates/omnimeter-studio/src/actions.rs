use crate::brand::{self, tabular_nums};
use crate::loaders::query_hour_apps;
use crate::shell::{hwnd_is_hidden_or_minimized, window_restore_rect};
use crate::{
    config_file_mtime, hairline_panel, is_telemetry_service_running, manage_service_elevated,
    meta_chip, page_spacing, pages, start_service_elevated, theme_engine, ActivityTabMode,
    AppSortCol, HistScale, NavReturn, OmniStudio, PinnedSpike, SocketFilter, STUDIO_CONTENT_MAX,
};
use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::table::ColumnSort;
use gpui_kit::component::{h_flex, ActiveTheme, Sizable, StyledExt};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, AnyElement, App, ClipboardItem, Context, Entity, Focusable, IntoElement,
    ParentElement, Styled, Window,
};
use omnimeter_core::config::{self, Config, MB};
use omnimeter_core::format;
use omnimeter_ipc::control::{self, ControlCommand, StudioNavRequest};
use omnimeter_ipc::shm::StudioPage;
use omnimeter_sensors::network::{self};
use omnimeter_sensors::processes::summarize_self_cost;
use omnimeter_sensors::sockets::{self};
use omnimeter_storage::{self as tsdb};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

impl OmniStudio {
    pub(crate) fn launch_agent(&mut self) {
        let launch = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe.with_file_name("omnimeter.exe"))
                .arg("--background")
                .spawn()
        });
        self.status_is_err = launch.is_err();
        self.status_toast = Some(match launch {
            Ok(_) => "Background agent started".into(),
            Err(e) => format!("Could not start the agent: {e}"),
        });
    }

    pub(crate) fn trigger_service_action(&mut self, action: &'static str, cx: &mut Context<Self>) {
        if self.service_busy {
            return;
        }
        self.service_busy = true;
        self.status_is_err = false;
        self.status_toast = Some(match action {
            "start" => "Starting telemetry service...".into(),
            "uninstall" => "Removing telemetry service...".into(),
            _ => "Installing telemetry service...".into(),
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (res, inst, run) = cx
                .background_spawn(async move {
                    let res = match action {
                        "start" => start_service_elevated(),
                        "uninstall" => manage_service_elevated(false),
                        _ => manage_service_elevated(true),
                    };
                    let (inst, run) = is_telemetry_service_running();
                    (res, inst, run)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.service_busy = false;
                this.svc_installed = inst;
                this.svc_running = run;
                this.status_is_err = res.is_err();
                this.status_toast = Some(match res {
                    Ok(()) => match action {
                        "start" => "Telemetry Service started".into(),
                        "uninstall" => "Telemetry Service removed".into(),
                        _ => "Telemetry Service installed".into(),
                    },
                    Err(e) => e,
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn sync_system_theme(&mut self, cx: &mut Context<Self>) {
        let sys_dark = omnimeter_core::sys::apps_are_dark();
        if sys_dark == self.last_system_dark {
            return;
        }
        self.last_system_dark = sys_dark;
        if self.cfg.theme == config::ThemePreset::System {
            self.designer_preview_dark = sys_dark;
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, None, cx);
            self.pending_theme_window_sync = true;
            cx.notify();
        }
    }

    pub(crate) fn sync_config_from_disk(&mut self, cx: &mut Context<Self>) {
        let Some(disk_mtime) = config_file_mtime() else {
            return;
        };
        if self.cfg_mtime == Some(disk_mtime) {
            return;
        }
        self.cfg_mtime = Some(disk_mtime);
        let next = config::load();
        let theme_changed =
            next.theme != self.cfg.theme || next.custom_theme != self.cfg.custom_theme;
        let ping_changed = next.ping_target != self.cfg.ping_target;
        let repo_changed = next.maintenance.update_repo != self.cfg.maintenance.update_repo;
        let previous = self.cfg.clone();
        self.saved_cfg = next.clone();
        self.cfg = next;
        self.refresh_config_dependents(&previous, cx);
        if theme_changed {
            self.last_system_dark = omnimeter_core::sys::apps_are_dark();
            self.designer_preview_dark = self
                .cfg
                .theme
                .is_dark_with(self.last_system_dark, self.cfg.custom_theme.dark);
            theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, None, cx);
            self.pending_theme_window_sync = true;
        }
        if ping_changed {
            self.ping_error = None;
            self.pending_ping_sync = true;
        }
        if repo_changed {
            self.pending_repo_sync = true;
        }
        cx.notify();
    }

    pub(crate) fn scan_battery_env_async(&self, show_toast: bool, cx: &mut Context<Self>) {
        let specs = self.snap.specs.clone();
        cx.spawn(async move |this, cx| {
            let env = cx
                .background_spawn(async move {
                    omnimeter_sensors::battery_advisor::probe_battery_environment(&specs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.battery_env = env;
                if show_toast {
                    this.status_toast = Some("Battery health & OEM power state scanned".into());
                    this.status_is_err = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn is_desktop_ac_pc(&self) -> bool {
        self.snap.is_desktop_ac_with(self.host_chassis.0)
    }

    pub(crate) fn effective_chassis_label(&self) -> &str {
        if !self.snap.specs.chassis_label.is_empty() {
            &self.snap.specs.chassis_label
        } else {
            &self.host_chassis.1
        }
    }

    pub(crate) fn refresh_service_status_async(&mut self, cx: &mut Context<Self>) {
        if self.svc_check_busy {
            return;
        }
        self.svc_check_busy = true;
        cx.spawn(async move |this, cx| {
            let (inst, run) = cx
                .background_spawn(async { is_telemetry_service_running() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.svc_check_busy = false;
                this.svc_installed = inst;
                this.svc_running = run;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_config_dependents(&mut self, previous: &Config, cx: &mut Context<Self>) {
        if previous.limits != self.cfg.limits {
            self.quota_checked = None;
            if self.settings_section == pages::SettingsSection::Quotas {
                self.refresh_quota_usage(cx);
            }
        }
        let scope_changed =
            previous.exclude_lan_from_live_speeds != self.cfg.exclude_lan_from_live_speeds;
        if scope_changed || previous.clock_format != self.cfg.clock_format {
            self.rebuild_live_points();
        }
        if previous.exclude_lan_from_app_history != self.cfg.exclude_lan_from_app_history {
            self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
            self.reload_history_async(cx);
        }
        if previous.wellbeing != self.cfg.wellbeing {
            self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
            let rule_keys: Vec<String> = self
                .cfg
                .wellbeing
                .category_overrides
                .keys()
                .chain(self.cfg.wellbeing.custom_app_categories.keys())
                .chain(self.cfg.wellbeing.app_limits.keys())
                .cloned()
                .collect();
            self.warm_unseen_app_names_async(rule_keys, cx);
        }
        if previous.theme != self.cfg.theme || previous.custom_theme != self.cfg.custom_theme {
            self.designer_preview_dark = self.cfg.theme.is_dark_with(
                omnimeter_core::sys::apps_are_dark(),
                self.cfg.custom_theme.dark,
            );
        }
        self.activity_table.update(cx, |table, cx| {
            let data = table.delegate_mut();
            data.unit = self.cfg.unit;
            data.decimals = self.cfg.decimals;
            data.decimal_gb = self.cfg.limits.decimal_gb;
            if scope_changed {
                data.measured_pids.clear();
            }
            cx.notify();
        });
    }

    pub(crate) fn sync_custom_theme_widgets(
        &mut self,
        custom: config::CustomTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let custom = custom.sanitized();
        self.applied_custom_theme = custom;
        let (acc_h, _, _) = config::CustomTheme::rgb_to_hsl(custom.accent_rgb);
        let (sec_h, _, _) = config::CustomTheme::rgb_to_hsl(custom.secondary_rgb);
        self.custom_accent_hue_slider.update(cx, |s, cx| {
            s.set_value(acc_h.round().clamp(0., 359.), window, cx)
        });
        self.custom_secondary_hue_slider.update(cx, |s, cx| {
            s.set_value(sec_h.round().clamp(0., 359.), window, cx)
        });
        if !self.custom_accent_hex.focus_handle(cx).is_focused(window) {
            let hex = config::CustomTheme::format_hex(custom.accent_rgb);
            self.custom_accent_hex
                .update(cx, |s, cx| s.set_value(hex, window, cx));
        }
        if !self
            .custom_secondary_hex
            .focus_handle(cx)
            .is_focused(window)
        {
            let hex = config::CustomTheme::format_hex(custom.secondary_rgb);
            self.custom_secondary_hex
                .update(cx, |s, cx| s.set_value(hex, window, cx));
        }
        if !self.custom_surface_hex.focus_handle(cx).is_focused(window) {
            let hex = config::CustomTheme::format_hex(custom.surface_rgb);
            self.custom_surface_hex
                .update(cx, |s, cx| s.set_value(hex, window, cx));
        }
    }

    pub(crate) fn preview_custom_theme_live(
        &mut self,
        next: config::CustomTheme,
        persist: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = next.sanitized();
        self.cfg.theme = config::ThemePreset::Custom;
        self.cfg.custom_theme = next;
        self.designer_preview_dark = next.dark;
        self.sync_custom_theme_widgets(next, window, cx);
        if persist {
            self.save_and_apply(window, cx);
        } else {
            theme_engine::apply_theme(config::ThemePreset::Custom, next, Some(window), cx);
            cx.notify();
        }
    }

    pub(crate) fn save_and_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match config::save_changes(&self.saved_cfg, &self.cfg) {
            Ok(merged) => {
                let previous = self.saved_cfg.clone();
                self.cfg = merged;
                self.saved_cfg = self.cfg.clone();
                self.cfg_mtime = config_file_mtime();
                self.refresh_config_dependents(&previous, cx);
                if self.cfg.start_with_windows != previous.start_with_windows {
                    omnimeter_core::sys::set_autostart(self.cfg.start_with_windows);
                }
                self.status_is_err = false;
                theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
                cx.spawn(async move |this, cx| {
                    let ok = cx
                        .background_spawn(async {
                            control::send_command(&ControlCommand::ReloadConfig {
                                history_changed: false,
                            })
                            .is_ok_and(|r| r.ok)
                        })
                        .await;
                    if !ok {
                        let _ = this.update(cx, |this, cx| {
                            this.status_is_err = false;
                            this.status_toast = Some(
                                "Settings saved. The agent will load them when it is available."
                                    .into(),
                            );
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            Err(e) => {
                let edited = self.cfg.clone();
                self.cfg = self.saved_cfg.clone();
                self.refresh_config_dependents(&edited, cx);
                theme_engine::apply_theme(self.cfg.theme, self.cfg.custom_theme, Some(window), cx);
                self.status_is_err = true;
                self.status_toast = Some(format!("Settings were not saved: {e}"));
            }
        }
        cx.notify();
    }

    pub(crate) fn load_alert_events_async(&mut self, cx: &mut Context<Self>) {
        self.alert_events_loaded = true;
        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_spawn(async {
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| tsdb::recent_alert_events(&db, 25))
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.alert_events = rows;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn clear_alert_events_async(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async {
                    tsdb::open_writer(&config::db_path())
                        .and_then(|db| tsdb::clear_alert_events(&db))
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(()) => {
                        this.alert_events.clear();
                        this.status_is_err = false;
                        this.status_toast = Some("Alert event timeline cleared".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Failed clearing alert events: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn check_version_status_async(&mut self, silent: bool, cx: &mut Context<Self>) {
        if self.update_check_busy {
            return;
        }
        self.update_check_busy = true;
        let repo = self.cfg.maintenance.update_repo.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ver = env!("CARGO_PKG_VERSION");
            let (svc_ok, outcome) = cx
                .background_spawn(async move {
                    let svc = is_telemetry_service_running();
                    let rel = omnimeter_core::updater::check_for_updates(&repo, ver);
                    (svc, rel)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_check_busy = false;
                let svc_txt = if svc_ok.1 {
                    "Service running"
                } else if svc_ok.0 {
                    "Service installed"
                } else {
                    "Service not installed"
                };
                let line = outcome.status_line(ver);
                this.update_release_url = outcome.release_url().map(ToString::to_string);
                match &outcome {
                    omnimeter_core::updater::UpdateCheckOutcome::UpdateAvailable(rel)
                    | omnimeter_core::updater::UpdateCheckOutcome::UpToDate(rel) => {
                        this.update_download_url = rel.download_url.clone();
                        this.update_download_sha256 = rel.sha256.clone();
                    }
                    _ => {
                        this.update_download_url = None;
                        this.update_download_sha256 = None;
                    }
                }
                this.update_check_status = Some(format!("{line} · {svc_txt}"));
                let is_update = matches!(
                    outcome,
                    omnimeter_core::updater::UpdateCheckOutcome::UpdateAvailable(_)
                );
                this.update_is_available = is_update;
                let is_err = matches!(
                    outcome,
                    omnimeter_core::updater::UpdateCheckOutcome::Error(_)
                );
                if !silent || is_update {
                    this.status_is_err = is_err;
                    this.status_toast = Some(line);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn download_and_verify_update_async(&mut self, cx: &mut Context<Self>) {
        if self.update_download_busy {
            return;
        }
        let Some(url) = self.update_download_url.clone() else {
            self.status_is_err = true;
            self.status_toast = Some(
                "No direct installer URL in release manifest — open GitHub release page instead."
                    .into(),
            );
            cx.notify();
            return;
        };
        let Some(sha256) = self.update_download_sha256.clone() else {
            self.status_is_err = true;
            self.status_toast =
                Some("Release manifest is missing a verified SHA-256 checksum.".into());
            cx.notify();
            return;
        };
        let file_name = url
            .rsplit('/')
            .next()
            .filter(|s| s.ends_with(".exe") && !s.contains(".."))
            .unwrap_or("OmniMeter-Setup.exe")
            .to_string();
        let dest = config::data_dir().join("updates").join(file_name);
        self.update_download_busy = true;
        self.update_download_pct = 0.0;
        self.update_downloaded_outcome = None;
        self.update_download_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        self.status_is_err = false;
        self.status_toast = Some("Downloading & verifying OmniMeter installer…".into());
        let cancel = std::sync::Arc::clone(&self.update_download_cancel);
        let prog = std::sync::Arc::new((
            std::sync::atomic::AtomicU64::new(0),
            std::sync::atomic::AtomicU64::new(0),
        ));
        let prog_bg = std::sync::Arc::clone(&prog);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let poll_this = this.clone();
            let poll_prog = std::sync::Arc::clone(&prog);
            let poll_cancel = std::sync::Arc::clone(&cancel);
            cx.spawn(async move |cx| loop {
                smol::Timer::after(Duration::from_millis(120)).await;
                let done = poll_prog.0.load(std::sync::atomic::Ordering::Acquire);
                let tot = poll_prog.1.load(std::sync::atomic::Ordering::Acquire);
                let mut keep = true;
                let _ = poll_this.update(cx, |this, cx| {
                    keep = this.update_download_busy
                        && !poll_cancel.load(std::sync::atomic::Ordering::Acquire);
                    if keep && tot > 0 {
                        this.update_download_pct =
                            ((done as f64 / tot as f64) * 100.0).clamp(0.0, 100.0) as f32;
                        cx.notify();
                    }
                });
                if !keep {
                    break;
                }
            })
            .detach();
            let res = cx
                .background_spawn(async move {
                    omnimeter_core::updater::download_and_verify_installer(
                        &url,
                        &sha256,
                        &dest,
                        env!("CARGO_PKG_VERSION"),
                        Some(&cancel),
                        |done, tot| {
                            prog_bg.0.store(done, std::sync::atomic::Ordering::Release);
                            prog_bg.1.store(tot, std::sync::atomic::Ordering::Release);
                        },
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_download_busy = false;
                match res {
                    Ok(out) => {
                        this.update_download_pct = 100.0;
                        let trust_label = match &out.authenticode {
                            omnimeter_ipc::trust::AuthenticodeStatus::TrustedPublisher => {
                                "Authenticode trusted"
                            }
                            omnimeter_ipc::trust::AuthenticodeStatus::UnsignedOrUntrusted(_) => {
                                "SHA-256 verified (unsigned build)"
                            }
                            omnimeter_ipc::trust::AuthenticodeStatus::Unavailable(_) => {
                                "SHA-256 verified"
                            }
                        };
                        let path = out.path.clone();
                        this.update_downloaded_outcome = Some(out);
                        this.set_toast_folder(
                            format!("Verified installer ({trust_label}): {}", path.display()),
                            path,
                        );
                    }
                    Err(e) => {
                        this.status_is_err = e != "Cancelled by user";
                        this.status_toast = Some(format!("Installer download: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_update_download(&mut self, cx: &mut Context<Self>) {
        self.update_download_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        cx.notify();
    }

    pub(crate) fn refresh_maintenance_meta_async(&mut self, cx: &mut Context<Self>) {
        self.maintenance_meta_checked = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let (bak, exp, stats) = cx
                .background_spawn(async {
                    let db_path = config::db_path();
                    let Ok(db) = tsdb::open_readonly(&db_path) else {
                        return (None, None, None);
                    };
                    let parse = |prefix: &str| -> Option<(i64, String, String)> {
                        let ts = tsdb::get_meta(&db, &format!("{prefix}_last_ms"))
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let path =
                            tsdb::get_meta(&db, &format!("{prefix}_last_path")).unwrap_or_default();
                        let err =
                            tsdb::get_meta(&db, &format!("{prefix}_last_err")).unwrap_or_default();
                        (ts > 0 || !path.is_empty() || !err.is_empty()).then_some((ts, path, err))
                    };
                    let stats = tsdb::db_stats(&db, &db_path);
                    (parse("auto_backup"), parse("auto_export"), Some(stats))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.auto_backup_status = bak;
                this.auto_export_status = exp;
                if let Some(stats) = stats {
                    this.db_stats = stats;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_scheduled_backup_now(&mut self, cx: &mut Context<Self>) {
        if self.maintenance_busy {
            return;
        }
        self.maintenance_busy = true;
        let dir = self.cfg.resolved_backup_dir();
        let keep = self.cfg.maintenance.auto_backup_keep as usize;
        let encrypt = self.cfg.maintenance.encrypt_auto_backups;
        self.status_is_err = false;
        self.status_toast = Some(if encrypt {
            "Running encrypted SQLite backup (.ombak)…".into()
        } else {
            "Running automatic SQLite backup…".into()
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let db_path = config::db_path();
                    let out = tsdb::run_scheduled_backup_with_opts(&db_path, &dir, keep, encrypt)
                        .map_err(|e| e.to_string())?;
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let p_str = out.to_string_lossy().into_owned();
                    if let Ok(w) = tsdb::open_writer(&db_path) {
                        let _ = tsdb::set_meta(&w, "auto_backup_last_ms", &now_ms.to_string());
                        let _ = tsdb::set_meta(&w, "auto_backup_last_path", &p_str);
                        let _ = tsdb::set_meta(&w, "auto_backup_last_err", "");
                        let _ = tsdb::insert_alert_event(
                            &w,
                            &tsdb::AlertEventRow {
                                id: 0,
                                ts: now_ms / 1000,
                                kind: "auto_backup".into(),
                                severity: "info".into(),
                                title: "Automatic SQLite Backup".into(),
                                detail: format!("Saved backup to {p_str}"),
                                pid: 0,
                                app: String::new(),
                            },
                        );
                    }
                    Ok::<(std::path::PathBuf, std::path::PathBuf), String>((out, dir))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                this.alert_events_loaded = false;
                match res {
                    Ok((out, _folder)) => {
                        this.set_toast_folder(
                            format!("Automatic backup saved to {}", out.display()),
                            out,
                        );
                        this.refresh_maintenance_meta_async(cx);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Automatic backup failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_scheduled_export_now(&mut self, cx: &mut Context<Self>) {
        if self.maintenance_busy || self.export_busy {
            return;
        }
        self.maintenance_busy = true;
        self.export_busy = true;
        let dir = self.cfg.resolved_export_dir();
        let format = self.cfg.maintenance.auto_export_format;
        let keep = self.cfg.maintenance.auto_export_keep as usize;
        self.export_progress_label = Some(format!("Exporting {} snapshot…", format.label()));
        self.export_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        let cancel = std::sync::Arc::clone(&self.export_cancel);
        self.status_is_err = false;
        self.status_toast = Some("Running scheduled export…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let db_path = config::db_path();
                    let out = tsdb::run_scheduled_export_with_cancel(
                        &db_path,
                        &dir,
                        format,
                        keep,
                        &cancel,
                        &mut |_, _, _| {},
                    )
                    .map_err(|e| {
                        if e.kind() == std::io::ErrorKind::Interrupted {
                            "Cancelled".to_string()
                        } else {
                            e.to_string()
                        }
                    })?;
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let p_str = out.to_string_lossy().into_owned();
                    if let Ok(w) = tsdb::open_writer(&db_path) {
                        let _ = tsdb::set_meta(&w, "auto_export_last_ms", &now_ms.to_string());
                        let _ = tsdb::set_meta(&w, "auto_export_last_path", &p_str);
                        let _ = tsdb::set_meta(&w, "auto_export_last_err", "");
                        let _ = tsdb::insert_alert_event(
                            &w,
                            &tsdb::AlertEventRow {
                                id: 0,
                                ts: now_ms / 1000,
                                kind: "auto_export".into(),
                                severity: "info".into(),
                                title: "Scheduled Data Export".into(),
                                detail: format!("Saved {} export to {p_str}", format.label()),
                                pid: 0,
                                app: String::new(),
                            },
                        );
                    }
                    Ok::<std::path::PathBuf, String>(out)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                this.export_busy = false;
                this.export_progress_label = None;
                this.alert_events_loaded = false;
                match res {
                    Ok(out) => {
                        this.set_toast_folder(
                            format!("Exported {} snapshot to {}", format.label(), out.display()),
                            out,
                        );
                        this.refresh_maintenance_meta_async(cx);
                    }
                    Err(e) if e == "Cancelled" => {
                        this.status_is_err = false;
                        this.status_toast = Some("Scheduled export cancelled.".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Scheduled export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn add_custom_category_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.st_custom_cat_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            self.status_is_err = true;
            self.status_toast =
                Some("Enter a custom category name first (e.g. Side Hustle).".into());
            cx.notify();
            return;
        }
        let Some(label) = self.cfg.wellbeing.add_custom_category(&raw) else {
            self.status_is_err = true;
            self.status_toast =
                Some("Choose a name that differs from built-in category labels.".into());
            cx.notify();
            return;
        };
        self.st_custom_cat_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.st_rule_custom_cat = Some(label.clone());
        self.status_is_err = false;
        self.status_toast = Some(format!("Added custom category '{label}'"));
        self.save_and_apply(window, cx);
    }

    pub(crate) fn add_wellbeing_rule_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .st_rule_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if raw.is_empty() {
            self.status_is_err = true;
            self.status_toast = Some(if self.st_rule_is_site {
                "Enter a website domain or title keyword first.".into()
            } else {
                "Enter an executable name (e.g. unigetui.exe) or app path first.".into()
            });
            cx.notify();
            return;
        }
        let assigned_label = if let Some(custom_lbl) = self.st_rule_custom_cat.clone() {
            if self.st_rule_is_site {
                self.cfg.wellbeing.context_overrides.remove(&raw);
                self.cfg
                    .wellbeing
                    .custom_context_categories
                    .insert(raw.clone(), custom_lbl.clone());
            } else {
                self.cfg
                    .wellbeing
                    .set_app_custom_category(&raw, &custom_lbl);
            }
            custom_lbl
        } else {
            let cat = self.st_rule_cat;
            if self.st_rule_is_site {
                self.cfg.wellbeing.custom_context_categories.remove(&raw);
                self.cfg
                    .wellbeing
                    .context_overrides
                    .insert(raw.clone(), cat);
            } else {
                self.cfg.wellbeing.set_app_category_override(&raw, cat);
            }
            cat.label().to_string()
        };
        self.st_rule_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.status_is_err = false;
        self.status_toast = Some(format!("Categorized '{raw}' as {assigned_label}"));
        self.save_and_apply(window, cx);
    }

    pub(crate) fn validate_probe_host(raw: &str) -> Result<String, &'static str> {
        let s = raw.trim();
        if s.is_empty() {
            return Err("Enter an IPv4/IPv6 address or hostname.");
        }
        if s.contains("://") || s.contains('/') || s.chars().any(char::is_whitespace) {
            return Err("Enter a bare IP address or hostname without spaces or URL schemes.");
        }
        if s.parse::<std::net::IpAddr>().is_ok() {
            return Ok(s.to_string());
        }
        let host = s.strip_suffix('.').unwrap_or(s);
        let valid_host = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|lbl| {
                !lbl.is_empty()
                    && lbl.len() <= 63
                    && lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !lbl.starts_with('-')
                    && !lbl.ends_with('-')
            });
        if valid_host {
            Ok(s.to_string())
        } else {
            Err("Invalid target format. Use an IP address (e.g. 1.1.1.1) or hostname (e.g. cloudflare.com).")
        }
    }

    pub(crate) fn apply_ping_target(
        &mut self,
        target: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Self::validate_probe_host(target) {
            Ok(valid) => {
                self.ping_error = None;
                self.cfg.ping_target = valid.clone();
                self.ping_input
                    .update(cx, |s, cx| s.set_value(valid, window, cx));
                self.save_and_apply(window, cx);
            }
            Err(msg) => {
                self.ping_error = Some(format!(
                    "{msg} Keeping active probe target {}.",
                    self.cfg.ping_target
                ));
                self.status_is_err = true;
                self.status_toast = Some(msg.into());
                cx.notify();
            }
        }
    }

    pub(crate) fn run_traceroute_async(&mut self, host: String, cx: &mut Context<Self>) {
        let host = match Self::validate_probe_host(&host) {
            Ok(h) => h,
            Err(msg) => {
                self.trace_error = Some(msg.into());
                cx.notify();
                return;
            }
        };
        if self.trace_busy {
            return;
        }
        self.trace_busy = true;
        self.trace_target_ran = host.clone();
        self.trace_error = None;
        self.trace_hops.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { omnimeter_sensors::probe::traceroute(&host, 20) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.trace_busy = false;
                match res {
                    Ok(hops) => {
                        this.trace_hops = hops;
                        this.trace_error = None;
                    }
                    Err(e) => {
                        this.trace_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_dns_lookup_async(&mut self, host: String, cx: &mut Context<Self>) {
        let host = match Self::validate_probe_host(&host) {
            Ok(h) => h,
            Err(msg) => {
                self.dns_error = Some(msg.into());
                cx.notify();
                return;
            }
        };
        if self.dns_busy {
            return;
        }
        self.dns_busy = true;
        self.dns_error = None;
        self.dns_result = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let host_res = host.clone();
            let res = cx
                .background_spawn(
                    async move { omnimeter_sensors::sockets::dns_lookup_timed(&host) },
                )
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dns_busy = false;
                match res {
                    Ok((ips, ms)) => {
                        this.dns_result = Some((host_res, ips, ms));
                        this.dns_error = None;
                    }
                    Err(e) => {
                        this.dns_error = Some(format!("{host_res}: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.diagnostics_busy {
            return;
        }
        self.diagnostics_busy = true;
        let apps = self.snap.apps.clone();
        cx.spawn(async move |this, cx| {
            let (sockets, adapters, names, breakdown, outages) = cx
                .background_spawn(async move {
                    let sockets = sockets::list_all_sockets();
                    let adapters = network::list_adapters();
                    let mut names = HashMap::new();
                    for a in &apps {
                        let base = a.key.rsplit(['\\', '/']).next().unwrap_or(&a.key);
                        if !base.is_empty() {
                            names.insert(a.pid, base.to_string());
                        }
                    }
                    for s in &sockets {
                        if names.contains_key(&s.pid) {
                            continue;
                        }
                        if s.pid == 0 {
                            names.insert(0, "No process owner".into());
                            continue;
                        }
                        if s.pid == 4 {
                            names.insert(4, "System".into());
                            continue;
                        }
                        unsafe {
                            if let Ok(h) =
                                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, s.pid)
                            {
                                let mut buf = [0u16; 260];
                                let mut len = buf.len() as u32;
                                let ok = QueryFullProcessImageNameW(
                                    h,
                                    PROCESS_NAME_WIN32,
                                    PWSTR(buf.as_mut_ptr()),
                                    &mut len,
                                )
                                .is_ok();
                                let _ = CloseHandle(h);
                                if ok && len > 0 {
                                    let full = String::from_utf16_lossy(&buf[..len as usize]);
                                    let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
                                    if !base.is_empty() {
                                        names.insert(s.pid, base.to_string());
                                    }
                                }
                            } else {
                                let mut session_id = 0u32;
                                if windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(
                                    s.pid,
                                    &mut session_id,
                                )
                                .is_ok()
                                {
                                    names.insert(
                                        s.pid,
                                        format!("System / Protected (PID {})", s.pid),
                                    );
                                }
                            }
                        }
                    }
                    let (breakdown, outages) =
                        if let Ok(db) = tsdb::open_readonly(&config::db_path()) {
                            let today = chrono::Local::now().date_naive();
                            let from_k = tsdb::day_key(today - chrono::Duration::days(29));
                            let to_k = tsdb::day_key(today);
                            (
                                tsdb::network_breakdown_for_range(&db, &from_k, &to_k, 16),
                                tsdb::recent_outages(&db, 16),
                            )
                        } else {
                            (Vec::new(), Vec::new())
                        };
                    (sockets, adapters, names, breakdown, outages)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sockets = sockets;
                this.adapters = adapters;
                this.pid_names = names;
                this.net_breakdown = breakdown;
                this.recent_outages = outages;
                this.diagnostics_busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_speedtest_opt_in_async(&mut self, cx: &mut Context<Self>) {
        if self.speedtest_busy || self.upload_speedtest_busy {
            return;
        }
        self.speedtest_busy = true;
        self.speedtest_error = None;
        self.speedtest_result = None;
        self.speedtest_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        let cancel = self.speedtest_cancel.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    omnimeter_core::updater::measure_https_download_throughput(
                        10 * 1024 * 1024,
                        env!("CARGO_PKG_VERSION"),
                        &cancel,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.speedtest_busy = false;
                match res {
                    Ok(stats) => {
                        this.speedtest_result = Some(stats);
                        this.speedtest_error = None;
                    }
                    Err(e) => {
                        this.speedtest_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_upload_speedtest_opt_in_async(&mut self, cx: &mut Context<Self>) {
        if self.speedtest_busy || self.upload_speedtest_busy {
            return;
        }
        self.upload_speedtest_busy = true;
        self.upload_speedtest_error = None;
        self.upload_speedtest_result = None;
        self.speedtest_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        let cancel = self.speedtest_cancel.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    omnimeter_core::updater::measure_https_upload_throughput(
                        4 * 1024 * 1024,
                        env!("CARGO_PKG_VERSION"),
                        &cancel,
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.upload_speedtest_busy = false;
                match res {
                    Ok(stats) => {
                        this.upload_speedtest_result = Some(stats);
                        this.upload_speedtest_error = None;
                    }
                    Err(e) => {
                        this.upload_speedtest_error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_speedtest(&mut self, cx: &mut Context<Self>) {
        self.speedtest_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        cx.notify();
    }

    pub(crate) fn jump_to_activity_app(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_label = match self.page {
            StudioPage::History => "Usage History",
            StudioPage::ScreenTime => "Screen Time",
            StudioPage::Diagnostics => "Network & Ping",
            _ => "Previous View",
        };
        self.push_nav_return(from_label, cx);
        let q = query.trim().to_string();
        self.activity_mode = ActivityTabMode::AllProcesses;
        self.selected_pid = None;
        self.selected_service = None;
        self.selected_app_group = None;
        self.activity_search
            .update(cx, |inp, cx| inp.set_value(q.clone(), window, cx));
        self.activity_table.update(cx, |t, cx| {
            t.clear_selection(cx);
            t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
            t.delegate_mut().set_filter(q);
            t.refresh(cx);
        });
        self.navigate_to_page(StudioPage::Activity, cx);
        cx.notify();
    }

    pub(crate) fn jump_to_diagnostics_pid(
        &mut self,
        pid: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.push_nav_return("Apps & Processes", cx);
        self.socket_filter = SocketFilter::All;
        self.selected_socket = None;
        self.socket_search
            .update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
        self.navigate_to_page(StudioPage::Diagnostics, cx);
        cx.notify();
    }

    pub(crate) fn open_activity_sorted(&mut self, sort_col: AppSortCol, cx: &mut Context<Self>) {
        self.push_nav_return("Live Monitor", cx);
        self.activity_mode = ActivityTabMode::AllProcesses;
        self.selected_pid = None;
        self.selected_service = None;
        self.selected_app_group = None;
        self.pending_clear_activity_search = true;
        let procs = self.proc_snapshot.clone();
        let groups = self.app_groups.clone();
        let svcs = self.svc_snapshot.clone();
        self.activity_table.update(cx, |t, cx| {
            t.clear_selection(cx);
            let d = t.delegate_mut();
            d.set_mode(ActivityTabMode::AllProcesses);
            d.set_filter(String::new());
            d.set_sort(sort_col, ColumnSort::Descending);
            d.set_data(procs, groups, svcs);
            t.refresh(cx);
        });
        self.navigate_to_page(StudioPage::Activity, cx);
        cx.notify();
    }

    pub(crate) fn toggle_live_pause(&mut self, cx: &mut Context<Self>) {
        self.live_paused = !self.live_paused;
        if !self.live_paused {
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes_async(false, cx);
            }
            self.rebuild_live_points();
            self.live_points_dirty = false;
        }
        cx.notify();
    }

    pub(crate) fn toggle_activity_pause(&mut self, cx: &mut Context<Self>) {
        self.activity_paused = !self.activity_paused;
        if !self.activity_paused {
            self.refresh_activity_snapshot(cx);
        }
        cx.notify();
    }

    pub(crate) fn select_history_day(&mut self, date: NaiveDate, cx: &mut Context<Self>) {
        if date > Local::now().date_naive() {
            return;
        }
        self.hist_anchor = date;
        self.hist_scale = HistScale::Day;
        self.hist_pinned_hour = None;
        self.hist_hour_loading = false;
        self.hist_hour_apps.clear();
        self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
        self.hist_app_limit = crate::pages::history::HIST_APP_PAGE_SIZE;
        self.hist_selected_app = None;
        self.hist_app_series.clear();
        self.hist_apps_scroll.reset();
        self.reload_history_async(cx);
        cx.notify();
    }

    pub(crate) fn select_screentime_day(&mut self, date: NaiveDate, cx: &mut Context<Self>) {
        if date > Local::now().date_naive() {
            return;
        }
        self.st_anchor = date;
        self.st_scale = HistScale::Day;
        self.st_pinned_hour = None;
        self.st_hour_loading = false;
        self.st_hour_apps.clear();
        self.st_hour_contexts.clear();
        self.st_selected_app = None;
        self.st_app_limit = crate::pages::screentime::ST_LIST_PAGE_SIZE;
        self.st_context_limit = crate::pages::screentime::ST_LIST_PAGE_SIZE;
        self.st_app_series.clear();
        self.st_apps_scroll.reset();
        self.reload_screentime_async(cx);
        cx.notify();
    }

    pub(crate) fn on_history_bar_click(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(key) = self
            .hist_bar_keys
            .borrow()
            .get(ix)
            .cloned()
            .or_else(|| self.hist_rows.get(ix).map(|r| r.key.clone()))
        else {
            return;
        };
        match self.hist_scale {
            HistScale::Day => {
                let tail = key.split_whitespace().last().unwrap_or(&key);
                if let Ok(hr) = tail.parse::<u32>() {
                    if self.hist_pinned_hour == Some(hr) {
                        self.hist_pinned_hour = None;
                        self.hist_hour_loading = false;
                        self.hist_hour_apps.clear();
                        self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
                    } else {
                        self.hist_pinned_hour = Some(hr);
                        self.hist_hour_apps.clear();
                        self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
                        self.load_hour_apps_async(self.hist_anchor, hr, cx);
                    }
                    self.hist_app_limit = crate::pages::history::HIST_APP_PAGE_SIZE;
                    self.hist_apps_scroll.reset();
                    cx.notify();
                }
            }
            HistScale::Month => {
                if let Ok(d) = NaiveDate::parse_from_str(&key, "%Y-%m-%d") {
                    self.select_history_day(d, cx);
                }
            }
            HistScale::Year => {
                if let Ok(d) = NaiveDate::parse_from_str(&format!("{key}-01"), "%Y-%m-%d") {
                    self.hist_anchor = d;
                    self.hist_scale = HistScale::Month;
                    self.hist_pinned_hour = None;
                    self.hist_hour_loading = false;
                    self.hist_hour_apps.clear();
                    self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
                    self.hist_app_limit = crate::pages::history::HIST_APP_PAGE_SIZE;
                    self.hist_apps_scroll.reset();
                    self.reload_history_async(cx);
                    cx.notify();
                }
            }
            HistScale::All => {
                if let Ok(yr) = key.trim().parse::<i32>() {
                    if let Some(d) = NaiveDate::from_ymd_opt(yr, 1, 1) {
                        self.hist_anchor = d;
                        self.hist_scale = HistScale::Year;
                        self.hist_pinned_hour = None;
                        self.hist_hour_loading = false;
                        self.hist_hour_apps.clear();
                        self.hist_view_epoch = self.hist_view_epoch.wrapping_add(1);
                        self.hist_app_limit = crate::pages::history::HIST_APP_PAGE_SIZE;
                        self.hist_apps_scroll.reset();
                        self.reload_history_async(cx);
                        cx.notify();
                    }
                }
            }
        }
    }

    pub(crate) fn load_hour_apps_async(
        &mut self,
        day: NaiveDate,
        hour: u32,
        cx: &mut Context<Self>,
    ) {
        self.hist_hour_loading = true;
        let exclude_lan = self.cfg.exclude_lan_from_app_history;
        cx.spawn(async move |this, cx| {
            let apps = cx
                .background_spawn(async move {
                    let apps = query_hour_apps(day, hour, exclude_lan);
                    let keys: Vec<String> = apps.iter().map(|a| a.key.clone()).collect();
                    omnimeter_core::sys::warm_pe_friendly_app_names(&keys);
                    apps
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.hist_scale == HistScale::Day
                    && this.hist_anchor == day
                    && this.hist_pinned_hour == Some(hour)
                {
                    this.hist_hour_apps = apps;
                    this.hist_hour_loading = false;
                    this.hist_view_epoch = this.hist_view_epoch.wrapping_add(1);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn load_app_history_async(
        &mut self,
        app_key: String,
        app_name: String,
        cx: &mut Context<Self>,
    ) {
        self.history_trend_loading = true;
        self.hist_selected_app = Some((app_key.clone(), app_name));
        self.hist_app_focus_bar = None;
        self.hist_app_series.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let requested_key = app_key.clone();
            let series = cx
                .background_spawn(async move {
                    omnimeter_core::sys::warm_pe_friendly_app_names([&app_key]);
                    tsdb::open_readonly(&config::db_path())
                        .map(|db| tsdb::app_history_series(&db, &app_key, 30))
                        .unwrap_or_default()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .hist_selected_app
                    .as_ref()
                    .is_some_and(|(key, _)| key == &requested_key)
                {
                    this.history_trend_loading = false;
                    this.hist_app_series = series;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn export_history_hour_csv(
        &mut self,
        out: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some(hr) = self
            .hist_pinned_hour
            .filter(|_| self.hist_scale == HistScale::Day)
        else {
            self.status_is_err = true;
            self.status_toast =
                Some("Select an hour bar in Day view before exporting an hourly breakdown.".into());
            cx.notify();
            return;
        };
        if self.export_busy {
            return;
        }
        self.export_busy = true;
        self.export_progress_label = Some("Exporting hourly CSV…".into());
        let rows = self.hist_hour_apps.clone();
        let hr_lbl = format::clock_hour_range(hr, self.cfg.use_24h_clock());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let row_count = rows.len();
                    let mut csv = String::from("Hour,App,Key,Download Bytes,Upload Bytes,Total Bytes,WAN Download Bytes,WAN Upload Bytes,Disk Read Bytes,Disk Write Bytes\n");
                    for a in &rows {
                        use std::fmt::Write as _;
                        let _ = writeln!(
                            csv,
                            "{},{},{},{},{},{},{},{},{},{}",
                            tsdb::csv_cell(&hr_lbl),
                            tsdb::csv_cell(&a.name),
                            tsdb::csv_cell(&a.key),
                            a.rx,
                            a.tx,
                            a.rx.saturating_add(a.tx),
                            a.wan_rx,
                            a.wan_tx,
                            a.disk_read,
                            a.disk_write,
                        );
                    }
                    config::write_atomic(&out, &csv).map(|()| (row_count, out))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export_busy = false;
                this.export_progress_label = None;
                match res {
                    Ok((row_count, out)) => {
                        this.set_toast_folder(
                            format!("Exported {row_count} hour rows to {}", out.display()),
                            out,
                        );
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Hourly CSV export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn export_history_json(
        &mut self,
        out: std::path::PathBuf,
        total_rx: u64,
        total_tx: u64,
        cx: &mut Context<Self>,
    ) {
        if self.export_busy {
            return;
        }
        self.export_busy = true;
        self.export_progress_label = Some("Exporting usage JSON…".into());
        let pinned_hr = if self.hist_scale == HistScale::Day {
            self.hist_pinned_hour
        } else {
            None
        };
        let scale_name = match self.hist_scale {
            HistScale::Day => "day",
            HistScale::Month => "month",
            HistScale::Year => "year",
            HistScale::All => "all",
        };
        let anchor_str = self.hist_anchor.format("%Y-%m-%d").to_string();
        let quota_unit = if self.cfg.limits.decimal_gb {
            "GB"
        } else {
            "GiB"
        };
        let hist_rows = self.hist_rows.clone();
        let hist_apps = self.hist_apps.clone();
        let hour_apps = pinned_hr.map(|_| self.hist_hour_apps.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let payload = serde_json::json!({
                        "scale": scale_name,
                        "anchor": anchor_str,
                        "pinned_hour": pinned_hr,
                        "quota_unit": quota_unit,
                        "total_rx_bytes": total_rx,
                        "total_tx_bytes": total_tx,
                        "buckets": hist_rows.iter().map(|r| serde_json::json!({
                            "key": r.key,
                            "rx_bytes": r.rx,
                            "tx_bytes": r.tx,
                            "wan_rx_bytes": r.wan_rx,
                            "wan_tx_bytes": r.wan_tx,
                        })).collect::<Vec<_>>(),
                        "top_apps": hist_apps.iter().map(|a| serde_json::json!({
                            "name": a.name,
                            "key": a.key,
                            "rx_bytes": a.rx,
                            "tx_bytes": a.tx,
                            "wan_rx_bytes": a.wan_rx,
                            "wan_tx_bytes": a.wan_tx,
                            "disk_read_bytes": a.disk_read,
                            "disk_write_bytes": a.disk_write,
                        })).collect::<Vec<_>>(),
                        "hour_apps": hour_apps.as_ref().map(|apps| apps.iter().map(|a| serde_json::json!({
                            "name": a.name,
                            "key": a.key,
                            "rx_bytes": a.rx,
                            "tx_bytes": a.tx,
                            "wan_rx_bytes": a.wan_rx,
                            "wan_tx_bytes": a.wan_tx,
                            "disk_read_bytes": a.disk_read,
                            "disk_write_bytes": a.disk_write,
                        })).collect::<Vec<_>>()),
                    });
                    serde_json::to_string_pretty(&payload)
                        .map_err(std::io::Error::other)
                        .and_then(|s| config::write_atomic(&out, &s))
                        .map(|()| out)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export_busy = false;
                this.export_progress_label = None;
                match res {
                    Ok(out) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            out.to_string_lossy().to_string(),
                        ));
                        this.set_toast_folder(
                            format!("Exported JSON & copied path: {}", out.display()),
                            out,
                        );
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("JSON export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn export_scoped_csv_async(
        &mut self,
        out: std::path::PathBuf,
        apps_report: bool,
        cx: &mut Context<Self>,
    ) {
        if self.export_busy {
            return;
        }
        self.export_busy = true;
        self.export_progress_label = Some(if apps_report {
            "Exporting per-app CSV…".into()
        } else {
            "Exporting period CSV…".into()
        });
        self.export_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        let cancel = std::sync::Arc::clone(&self.export_cancel);
        let prog = std::sync::Arc::new((
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(0),
        ));
        let prog_bg = std::sync::Arc::clone(&prog);
        let (from, to) = match self.hist_scale {
            HistScale::Day => {
                let k = tsdb::day_key(self.hist_anchor);
                (k.clone(), k)
            }
            HistScale::Month => {
                tsdb::month_bounds(self.hist_anchor.year(), self.hist_anchor.month())
            }
            HistScale::Year => (
                format!("{:04}-01-01", self.hist_anchor.year()),
                format!("{:04}-12-31", self.hist_anchor.year()),
            ),
            HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
        };
        let label_prefix = if apps_report {
            "Per-app CSV"
        } else {
            "Period CSV"
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let poll_this = this.clone();
            let poll_prog = std::sync::Arc::clone(&prog);
            let poll_cancel = std::sync::Arc::clone(&cancel);
            cx.spawn(async move |cx| loop {
                smol::Timer::after(Duration::from_millis(90)).await;
                let done = poll_prog.0.load(std::sync::atomic::Ordering::Acquire);
                let tot = poll_prog.1.load(std::sync::atomic::Ordering::Acquire);
                let mut keep = true;
                let _ = poll_this.update(cx, |this, cx| {
                    keep =
                        this.export_busy && !poll_cancel.load(std::sync::atomic::Ordering::Acquire);
                    if keep && tot > 0 {
                        let pct = ((done as f64 / tot as f64) * 100.0).clamp(0.0, 100.0);
                        this.export_progress_label =
                            Some(format!("{label_prefix} · {done}/{tot} ({pct:.0}%)"));
                        cx.notify();
                    }
                });
                if !keep {
                    break;
                }
            })
            .detach();
            let res = cx
                .background_spawn(async move {
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    let count = if apps_report {
                        tsdb::export_apps_csv_with_cancel(
                            &db,
                            &out,
                            &from,
                            &to,
                            &cancel,
                            &mut |done, tot| {
                                prog_bg.0.store(done, std::sync::atomic::Ordering::Release);
                                prog_bg.1.store(tot, std::sync::atomic::Ordering::Release);
                            },
                        )
                    } else {
                        tsdb::export_range_csv_with_cancel(
                            &db,
                            &out,
                            &from,
                            &to,
                            &cancel,
                            &mut |done, tot| {
                                prog_bg.0.store(done, std::sync::atomic::Ordering::Release);
                                prog_bg.1.store(tot, std::sync::atomic::Ordering::Release);
                            },
                        )
                    }
                    .map_err(|e| {
                        if e.kind() == std::io::ErrorKind::Interrupted {
                            "Cancelled".to_string()
                        } else {
                            e.to_string()
                        }
                    })?;
                    Ok::<(usize, std::path::PathBuf), String>((count, out))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export_busy = false;
                this.export_progress_label = None;
                match res {
                    Ok((n, p)) => {
                        this.status_is_err = false;
                        this.status_toast =
                            Some(format!("Exported {n} CSV rows to {}", p.display()));
                    }
                    Err(e) if e == "Cancelled" => {
                        this.status_is_err = false;
                        this.status_toast = Some("CSV export cancelled.".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("CSV export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn live_quota_rate_bps(&self) -> f64 {
        if !self.snap.is_fresh() {
            return 0.0;
        }
        let s = self.snap.latest().unwrap_or_default();
        let sp = s.display_net_speeds(self.cfg.exclude_lan_from_live_speeds);
        if self.cfg.limits.download_only {
            f64::from(sp[0].max(0.0))
        } else {
            f64::from(sp[0].max(0.0) + sp[1].max(0.0))
        }
    }

    pub(crate) fn quota_banner(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.cfg.limits.any() || self.quota_usage.is_empty() {
            return None;
        }
        let tightest = omnimeter_core::limits::tightest(&self.quota_usage)?;
        let pct = (tightest.fraction() as f32 * 100.0).clamp(0.0, 100.0);
        let accent = brand::usage_accent(pct, cx);
        let decimal = self.cfg.limits.decimal_gb;
        let eta_label = omnimeter_core::limits::quota_eta_secs(
            tightest.used,
            tightest.limit,
            self.live_quota_rate_bps(),
        )
        .map(omnimeter_core::limits::format_eta);
        let net_profile_match = self
            .cfg
            .limits
            .active_network_quota(&self.snap.wifi_ssid, &self.snap.iface_name)
            .is_some();
        let active_net_name = if !self.snap.network_key.is_empty() {
            Some(self.snap.network_key.clone())
        } else if !self.snap.wifi_ssid.is_empty() {
            Some(self.snap.wifi_ssid.clone())
        } else {
            None
        };
        let mut sorted = self.quota_usage.clone();
        sorted.sort_by(|a, b| b.fraction().total_cmp(&a.fraction()));
        let others: Vec<_> = sorted.into_iter().skip(1).collect();
        Some(
            hairline_panel(cx)
                .id("quota-banner")
                .cursor_pointer()
                .hover(|s| s.border_color(cx.theme().foreground.opacity(0.28)))
                .on_click(cx.listener(|this, _, _, cx| {
                    let from_label = match this.page {
                        StudioPage::History => "Usage History",
                        StudioPage::ScreenTime => "Screen Time",
                        StudioPage::Activity => "Apps & Processes",
                        _ => "Live Monitor",
                    };
                    this.push_nav_return(from_label, cx);
                    this.settings_section = pages::SettingsSection::Quotas;
                    this.navigate_to_page(StudioPage::Settings, cx);
                    cx.notify();
                }))
                .px_4()
                .py_3()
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
                                .child(meta_chip(
                                    &format!("{} Quota", tightest.period.name()),
                                    Some(accent),
                                    cx,
                                ))
                                .when(net_profile_match, |row| {
                                    let lbl = active_net_name.as_deref().unwrap_or("Network");
                                    row.child(meta_chip(
                                        &format!("Net: {lbl}"),
                                        Some(cx.theme().primary),
                                        cx,
                                    ))
                                })
                                .when(self.snap.network_metered, |row| {
                                    row.child(meta_chip("Metered", Some(cx.theme().yellow), cx))
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .font_features(tabular_nums())
                                        .font_medium()
                                        .text_color(cx.theme().foreground)
                                        .child(tightest.summary_with_unit(decimal)),
                                )
                                .when_some(eta_label, |row, eta| {
                                    row.child(meta_chip(&eta, Some(cx.theme().chart_2), cx))
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(tightest.resets_text()),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .flex_wrap()
                                .children(others.into_iter().map(|u| {
                                    meta_chip(
                                        &format!("{}: {}%", u.period.name(), u.percent()),
                                        None,
                                        cx,
                                    )
                                }))
                                .child(
                                    Button::new("quota-banner-manage")
                                        .xsmall()
                                        .outline()
                                        .label("Limits")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings_section = pages::SettingsSection::Quotas;
                                            this.navigate_to_page(StudioPage::Settings, cx);
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    Progress::new("live-quota-banner-bar")
                        .xsmall()
                        .color(accent)
                        .value(pct),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn export_history_csv(&mut self, cx: &mut Context<Self>) {
        self.status_is_err = false;
        self.status_toast = Some("Exporting history CSV...".into());
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async {
                    tsdb::open_readonly(&config::db_path())
                        .map_err(|e| e.to_string())
                        .and_then(|db| {
                            let out = config::data_dir().join("omnimeter-export.csv");
                            tsdb::export_days_csv(&db, &out)
                                .map(|n| (n, out))
                                .map_err(|e| e.to_string())
                        })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok((n, out)) => {
                        this.set_toast_folder(
                            format!("Exported {n} rows to {}", out.display()),
                            out,
                        );
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Export error: {e}"));
                        this.toast_open_folder = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn export_summary_json_async(
        &mut self,
        out: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.export_busy {
            return;
        }
        self.export_busy = true;
        self.export_progress_label = Some("Summary JSON · 0/6 (0%)".into());
        self.export_cancel
            .store(false, std::sync::atomic::Ordering::Release);
        let cancel = std::sync::Arc::clone(&self.export_cancel);
        let prog = std::sync::Arc::new((
            std::sync::atomic::AtomicUsize::new(0),
            std::sync::atomic::AtomicUsize::new(6),
        ));
        let prog_bg = std::sync::Arc::clone(&prog);
        let (from, to) = match self.hist_scale {
            HistScale::Day => {
                let k = tsdb::day_key(self.hist_anchor);
                (k.clone(), k)
            }
            HistScale::Month => {
                tsdb::month_bounds(self.hist_anchor.year(), self.hist_anchor.month())
            }
            HistScale::Year => (
                format!("{:04}-01-01", self.hist_anchor.year()),
                format!("{:04}-12-31", self.hist_anchor.year()),
            ),
            HistScale::All => ("0000-00-00".into(), "9999-99-99".into()),
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let poll_this = this.clone();
            let poll_prog = std::sync::Arc::clone(&prog);
            let poll_cancel = std::sync::Arc::clone(&cancel);
            cx.spawn(async move |cx| loop {
                smol::Timer::after(Duration::from_millis(80)).await;
                let done = poll_prog.0.load(std::sync::atomic::Ordering::Acquire);
                let tot = poll_prog.1.load(std::sync::atomic::Ordering::Acquire);
                let mut keep = true;
                let _ = poll_this.update(cx, |this, cx| {
                    keep =
                        this.export_busy && !poll_cancel.load(std::sync::atomic::Ordering::Acquire);
                    if keep && tot > 0 {
                        let pct = ((done as f64 / tot as f64) * 100.0).clamp(0.0, 100.0);
                        this.export_progress_label =
                            Some(format!("Summary JSON · {done}/{tot} ({pct:.0}%)"));
                        cx.notify();
                    }
                });
                if !keep {
                    break;
                }
            })
            .detach();
            let res = cx
                .background_spawn(async move {
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    let count = tsdb::export_summary_json_with_cancel(
                        &db,
                        &out,
                        &from,
                        &to,
                        &cancel,
                        &mut |done, tot| {
                            prog_bg.0.store(done, std::sync::atomic::Ordering::Release);
                            prog_bg.1.store(tot, std::sync::atomic::Ordering::Release);
                        },
                    )
                    .map_err(|e| {
                        if e.kind() == std::io::ErrorKind::Interrupted {
                            "Cancelled".to_string()
                        } else {
                            e.to_string()
                        }
                    })?;
                    Ok::<(usize, std::path::PathBuf), String>((count, out))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export_busy = false;
                this.export_progress_label = None;
                match res {
                    Ok((n, p)) => {
                        this.set_toast_folder(
                            format!("Exported {n} summary JSON records to {}", p.display()),
                            p,
                        );
                    }
                    Err(e) if e == "Cancelled" => {
                        this.status_is_err = false;
                        this.status_toast = Some("JSON export cancelled.".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Summary JSON export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn export_diagnostics_json(&mut self, cx: &mut Context<Self>) {
        let ping_target = self.cfg.ping_target.clone();
        let pid_names = self.pid_names.clone();
        let db_stats = self.db_stats.clone();
        let latest = self.snap.latest().unwrap_or_default();
        let bus_fresh = self.snap.is_fresh();
        let etw_drops = self.snap.etw_events_lost;
        let shm_trunc = self.snap.truncated_flows;
        let svc_installed = self.svc_installed;
        let svc_running = self.svc_running;
        let chassis = self.host_chassis.1.clone();
        let cfg_summary = serde_json::json!({
            "studio_basic_mode": self.cfg.studio_basic_mode,
            "operating_mode": format!("{:?}", self.cfg.operating_mode),
            "exclude_lan_from_live_speeds": self.cfg.exclude_lan_from_live_speeds,
            "exclude_lan_from_app_history": self.cfg.exclude_lan_from_app_history,
            "privacy_pause": self.cfg.privacy_pause,
            "track_window_context": self.cfg.wellbeing.track_window_context,
            "animations": self.cfg.effective_animations(),
        });
        let redact_ip = |ip: &str| -> String {
            let trimmed = ip.trim();
            if trimmed == "127.0.0.1" || trimmed == "::1" || trimmed == "*" || trimmed.is_empty() {
                trimmed.to_string()
            } else if trimmed.contains(':') {
                "<REDACTED_IPV6>".to_string()
            } else {
                let mut octs = trimmed.split('.');
                match (octs.next(), octs.next(), octs.next(), octs.next()) {
                    (Some(a), Some(b), Some(_), Some(_)) => format!("{a}.{b}.x.x"),
                    _ => "<REDACTED_IP>".to_string(),
                }
            }
        };
        let redact_text = |s: &str| -> String {
            let user = std::env::var("USERNAME").unwrap_or_default();
            if !user.is_empty() {
                s.replace(&format!("\\Users\\{user}"), "\\Users\\<USER>")
                    .replace(&format!("/Users/{user}"), "/Users/<USER>")
            } else {
                s.to_string()
            }
        };
        self.status_is_err = false;
        self.status_toast = Some("Exporting redacted diagnostics bundle JSON…".into());
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let db_path = config::db_path();
                    let db_stats = tsdb::open_readonly(&db_path)
                        .ok()
                        .map(|db| tsdb::db_stats(&db, &db_path))
                        .unwrap_or(db_stats);
                    let out = config::data_dir().join("omnimeter-diagnostics-bundle.json");
                    let adapters = network::list_adapters();
                    let sockets = sockets::list_all_sockets();
                    let payload = serde_json::json!({
                        "schema": "omnimeter-redacted-support-bundle-v1",
                        "exported_at": Local::now().to_rfc3339(),
                        "app_version": env!("CARGO_PKG_VERSION"),
                        "chassis": redact_text(&chassis),
                        "service": {
                            "installed": svc_installed,
                            "running": svc_running,
                        },
                        "bus": {
                            "fresh": bus_fresh,
                            "valid_mask": latest.valid_mask,
                            "etw_events_lost": etw_drops,
                            "etw_flows_truncated": shm_trunc,
                            "cpu_temp_diag": latest.cpu_temp_diag,
                            "storage_status": latest.storage_status,
                        },
                        "db_stats": {
                            "size_bytes": db_stats.size_bytes,
                            "wal_bytes": db_stats.wal_bytes,
                            "freelist_bytes": db_stats.freelist_bytes,
                            "day_rows": db_stats.day_rows,
                            "app_rows": db_stats.app_rows,
                            "minute_rows": db_stats.minute_rows,
                            "srum_rows": db_stats.srum_rows,
                            "battery_rows": db_stats.battery_rows,
                            "network_rows": db_stats.network_rows,
                            "outage_rows": db_stats.outage_rows,
                            "table_breakdown": db_stats.table_breakdown.iter().map(|t| serde_json::json!({
                                "table": t.table,
                                "label": t.label,
                                "rows": t.rows,
                                "bytes": t.est_bytes,
                            })).collect::<Vec<_>>(),
                        },
                        "config": cfg_summary,
                        "ping_target": ping_target,
                        "adapters": adapters.iter().map(|a| serde_json::json!({
                            "name": redact_text(&a.name),
                            "description": redact_text(&a.description),
                            "up": a.up,
                            "ipv4": a.ipv4.iter().map(|ip| redact_ip(ip)).collect::<Vec<_>>(),
                            "gateways": a.gateways.iter().map(|ip| redact_ip(ip)).collect::<Vec<_>>(),
                            "dns_servers": a.dns_servers.iter().map(|ip| redact_ip(ip)).collect::<Vec<_>>(),
                            "link_speed_bps": a.link_speed,
                        })).collect::<Vec<_>>(),
                        "socket_count": sockets.len(),
                        "sockets": sockets.iter().take(256).map(|s| serde_json::json!({
                            "proto": format!("{:?}", s.proto),
                            "local": format!("{}:{}", redact_ip(&s.local_addr), s.local_port),
                            "remote": format!("{}:{}", redact_ip(&s.remote_addr), s.remote_port),
                            "state": format!("{:?}", s.state),
                            "pid": s.pid,
                            "process": pid_names.get(&s.pid).map(|p| redact_text(p)),
                        })).collect::<Vec<_>>(),
                    });
                    serde_json::to_string_pretty(&payload)
                        .map_err(|e| e.to_string())
                        .and_then(|s| config::write_atomic(&out, &s).map_err(|e| e.to_string()))
                        .map(|()| out)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(out) => {
                        this.set_toast_folder(
                            format!("Exported redacted support bundle to {}", out.display()),
                            out,
                        );
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Diagnostics export failed: {e}"));
                        this.toast_open_folder = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn jump_to_pid(&mut self, pid: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.push_nav_return("Network & Ping", cx);
        self.activity_mode = ActivityTabMode::AllProcesses;
        self.selected_service = None;
        self.selected_app_group = None;
        self.activity_search
            .update(cx, |inp, cx| inp.set_value(pid.to_string(), window, cx));
        self.activity_table.update(cx, |t, cx| {
            t.delegate_mut().set_mode(ActivityTabMode::AllProcesses);
            t.delegate_mut().set_filter(pid.to_string());
            t.refresh(cx);
        });
        self.navigate_to_page(StudioPage::Activity, cx);
        self.selected_pid = Some(pid);
        self.selected_proc_snapshot = self.proc_snapshot.iter().find(|p| p.pid == pid).cloned();
        self.selected_proc_exited = self.selected_proc_snapshot.is_none();
        cx.notify();
    }

    pub(crate) fn resolve_socket_host(&mut self, ip: String, cx: &mut Context<Self>) {
        if ip == "*"
            || ip == "0.0.0.0"
            || ip == "::"
            || self.rdns_cache.contains_key(&ip)
            || !self.rdns_pending.insert(ip.clone())
        {
            return;
        }
        self.rdns_busy = !self.rdns_pending.is_empty();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ip_key = ip.clone();
            let resolved = cx
                .background_spawn(async move { sockets::reverse_dns(&ip) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.rdns_pending.remove(&ip_key);
                this.rdns_busy = !this.rdns_pending.is_empty();
                if this.rdns_cache.len() >= 512 && !this.rdns_cache.contains_key(&ip_key) {
                    let evict: Vec<String> = this.rdns_cache.keys().take(128).cloned().collect();
                    for k in evict {
                        this.rdns_cache.remove(&k);
                    }
                }
                this.rdns_cache
                    .insert(ip_key, resolved.unwrap_or_else(|| "No PTR record".into()));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_self_cost(&mut self, cx: &mut Context<Self>) {
        self.self_cost_checked = Some(Instant::now());
        if let Some(mut monitor) = self.proc_cost_mon.take() {
            cx.spawn(async move |this, cx| {
                let (monitor, cost) = cx
                    .background_spawn(async move {
                        let procs = monitor.sample(&[]);
                        let cost = summarize_self_cost(&procs);
                        (monitor, cost)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.proc_cost_mon = Some(monitor);
                    this.self_cost = cost;
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(crate) fn pin_chart_index(&mut self, ix: usize) {
        let Some(pt) = self.points.get(ix) else {
            return;
        };
        let scope = if self.cfg.exclude_lan_from_live_speeds {
            "Internet traffic"
        } else {
            "Interface traffic"
        };
        let adapter = if self.snap.iface_name.is_empty() {
            "Active adapter".to_string()
        } else {
            self.snap.iface_name.clone()
        };
        self.pinned_spike = Some(PinnedSpike {
            index: ix,
            ts_ms: pt.ts_ms,
            label: pt.t.clone(),
            down_bps: pt.down_mb * MB,
            up_bps: pt.up_mb * MB,
            scope,
            adapter,
        });
    }

    pub(crate) fn pin_peak_traffic(&mut self) -> bool {
        let peak_ix = self
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.down_mb.is_finite() || p.up_mb.is_finite())
            .max_by(|(_, a), (_, b)| {
                let ta = a.down_mb.max(0.0) + a.up_mb.max(0.0);
                let tb = b.down_mb.max(0.0) + b.up_mb.max(0.0);
                ta.total_cmp(&tb)
            })
            .map(|(i, _)| i);
        if let Some(ix) = peak_ix {
            self.pin_chart_index(ix);
            true
        } else {
            false
        }
    }

    pub(crate) fn open_pinned_spike_in_history(&mut self, cx: &mut Context<Self>) {
        self.push_nav_return("Live Monitor", cx);
        let pinned_label = self.pinned_spike.as_ref().map(|s| s.label.clone());
        let (date, hour) = self
            .pinned_spike
            .as_ref()
            .and_then(|s| Local.timestamp_millis_opt(s.ts_ms).single())
            .map(|dt| (dt.date_naive(), Some(dt.hour())))
            .unwrap_or_else(|| (Local::now().date_naive(), None));
        self.hist_scale = HistScale::Day;
        self.hist_anchor = date;
        self.hist_pinned_hour = hour;
        self.hist_hour_apps.clear();
        self.hist_selected_app = None;
        self.hist_app_series.clear();
        self.hist_apps_scroll.reset();
        self.navigate_to_page(StudioPage::History, cx);
        if let (Some(hr), Some(lbl)) = (hour, pinned_label) {
            let span = format::clock_hour_range(hr, self.cfg.use_24h_clock());
            self.status_is_err = false;
            self.status_toast = Some(format!(
                "Inspecting {span} in History from pinned {lbl} spike"
            ));
        }
        cx.notify();
    }

    pub(crate) fn is_ui_visible(&self) -> bool {
        self.window_visible && !hwnd_is_hidden_or_minimized(self.studio_hwnd)
    }

    pub(crate) fn recent_ping_headline(&self) -> (String, bool) {
        if !self.snap.is_fresh() {
            return ("Live data unavailable".into(), false);
        }
        match omnimeter_ipc::shm::TelemetrySample::recent_ping_for_target(
            &self.snap.samples,
            &self.cfg.ping_target,
            2,
        ) {
            Some((ms, 0)) => (format::latency(ms), false),
            Some((ms, missed)) => (format!("{} · {missed} missed", format::latency(ms)), true),
            None => {
                let any_probe = !omnimeter_ipc::shm::probe_readings(
                    &self.snap.samples,
                    &self.cfg.ping_target,
                    8,
                )
                .is_empty();
                (
                    if any_probe {
                        "No recent reply"
                    } else {
                        "Waiting for probes"
                    }
                    .into(),
                    false,
                )
            }
        }
    }

    pub(crate) fn capture_window_bounds(&mut self, window: &Window) -> bool {
        if hwnd_is_hidden_or_minimized(self.studio_hwnd) || window.is_maximized() {
            return false;
        }
        let Some(rect) = window_restore_rect(window) else {
            return false;
        };
        if self.cfg.studio_bounds == Some(rect) {
            return false;
        }
        self.cfg.studio_bounds = Some(rect);
        true
    }

    pub(crate) fn persist_studio_ui_prefs(&mut self) {
        if self.saved_cfg.studio_bounds == self.cfg.studio_bounds
            && self.saved_cfg.studio_sidebar_collapsed == self.cfg.studio_sidebar_collapsed
            && self.saved_cfg.studio_activity_col_mask == self.cfg.studio_activity_col_mask
            && self.saved_cfg.studio_activity_col_widths == self.cfg.studio_activity_col_widths
            && self.saved_cfg.tour_completed == self.cfg.tour_completed
        {
            return;
        }
        if let Ok(merged) = config::save_changes(&self.saved_cfg, &self.cfg) {
            self.cfg = merged;
            self.saved_cfg = self.cfg.clone();
            self.cfg_mtime = config_file_mtime();
        }
    }

    pub(crate) fn apply_nav_section(&mut self, req: &StudioNavRequest) {
        let Some(sec) = req.section.as_deref() else {
            return;
        };
        let key = sec.trim().to_ascii_lowercase();
        match req.page {
            StudioPage::Overview => {
                if key == "pin_peak" {
                    self.pending_pin_peak = true;
                } else if key == "tour" {
                    self.tour_open = true;
                    self.tour_step = 0;
                    self.guide_section = pages::GuideSection::Setup;
                }
            }
            StudioPage::Settings => {
                self.settings_section = match key.as_str() {
                    "monitoring" | "alerts" => pages::SettingsSection::Monitoring,
                    "wellbeing" | "screen_time" | "screentime" | "focus" => {
                        pages::SettingsSection::Wellbeing
                    }
                    "quotas" | "limits" | "data_limits" => pages::SettingsSection::Quotas,
                    "maintenance" | "service" => pages::SettingsSection::Maintenance,
                    _ => pages::SettingsSection::General,
                };
            }
            StudioPage::Designer => {
                self.pill_studio_tab = match key.as_str() {
                    "metrics" | "chips" | "layout" => 1,
                    "themes" | "colors" | "presets" => 2,
                    _ => 0,
                };
            }
            StudioPage::ScreenTime => {
                if matches!(key.as_str(), "rules" | "budgets" | "categories") {
                    self.st_show_rules = true;
                }
            }
            StudioPage::Guide => {
                if key == "tour" {
                    self.tour_open = true;
                    self.tour_step = 0;
                    self.guide_section = pages::GuideSection::Setup;
                } else {
                    self.guide_section = match key.as_str() {
                        "atlas" | "screenshots" | "features" => pages::GuideSection::Atlas,
                        "workflows" | "recipes" | "tips" => pages::GuideSection::Workflows,
                        "shortcuts" | "keys" | "glossary" => pages::GuideSection::Shortcuts,
                        _ => pages::GuideSection::Setup,
                    };
                }
            }
            _ => {}
        }
    }

    pub(crate) fn apply_nav_request(&mut self, req: StudioNavRequest, cx: &mut Context<Self>) {
        self.apply_nav_section(&req);
        if let Some(pid) = req.filter_pid {
            self.pending_filter_pid = Some(pid);
        }
        self.pending_navigation = Some(req.page);
        let _ = cx;
    }

    pub(crate) fn push_nav_return(&mut self, label: &'static str, cx: &App) {
        self.nav_return = Some(NavReturn {
            from_page: self.page,
            label,
            scroll_y: self.scroll.handle.offset().y,
            settings_section: self.settings_section,
            hist_scale: self.hist_scale,
            hist_anchor: self.hist_anchor,
            hist_pinned_hour: self.hist_pinned_hour,
            hist_apps_tab: self.hist_apps_tab,
            hist_app_sort: self.hist_app_sort,
            hist_category_filter: self.hist_category_filter,
            hist_custom_category_filter: self.hist_custom_category_filter.clone(),
            hist_selected_app: self.hist_selected_app.clone(),
            hist_apps_scroll_y: self.hist_apps_scroll.handle.offset().y,
            st_scale: self.st_scale,
            st_anchor: self.st_anchor,
            st_pinned_hour: self.st_pinned_hour,
            st_state_filter: self.st_state_filter,
            st_apps_tab: self.st_apps_tab,
            st_category_filter: self.st_category_filter,
            st_custom_category_filter: self.st_custom_category_filter.clone(),
            st_selected_app: self.st_selected_app.clone(),
            st_apps_scroll_y: self.st_apps_scroll.handle.offset().y,
            activity_mode: self.activity_mode,
            activity_filter: self.activity_search.read(cx).value().to_string(),
            selected_pid: self.selected_pid,
            selected_service: self.selected_service.clone(),
            selected_app_group: self.selected_app_group.clone(),
        });
    }

    pub(crate) fn pop_nav_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ret) = self.nav_return.take() else {
            return;
        };
        self.settings_section = ret.settings_section;
        self.hist_scale = ret.hist_scale;
        self.hist_anchor = ret.hist_anchor;
        self.hist_pinned_hour = ret.hist_pinned_hour;
        self.hist_apps_tab = ret.hist_apps_tab;
        self.hist_app_sort = ret.hist_app_sort;
        self.hist_category_filter = ret.hist_category_filter;
        self.hist_custom_category_filter = ret.hist_custom_category_filter;
        self.hist_selected_app = ret.hist_selected_app;
        self.hist_app_focus_bar = None;
        self.hist_apps_scroll.restore_y(ret.hist_apps_scroll_y);
        self.st_scale = ret.st_scale;
        self.st_anchor = ret.st_anchor;
        self.st_pinned_hour = ret.st_pinned_hour;
        self.st_state_filter = ret.st_state_filter;
        self.st_apps_tab = ret.st_apps_tab;
        self.st_category_filter = ret.st_category_filter;
        self.st_custom_category_filter = ret.st_custom_category_filter;
        self.st_selected_app = ret.st_selected_app;
        self.st_apps_scroll.restore_y(ret.st_apps_scroll_y);
        self.activity_mode = ret.activity_mode;
        self.selected_pid = ret.selected_pid;
        self.selected_service = ret.selected_service;
        self.selected_app_group = ret.selected_app_group;
        let filter = ret.activity_filter;
        self.activity_search
            .update(cx, |s, cx| s.set_value(filter.clone(), window, cx));
        self.activity_table.update(cx, |t, cx| {
            t.delegate_mut().set_mode(ret.activity_mode);
            t.delegate_mut().set_filter(filter);
            t.refresh(cx);
        });
        self.navigate_to_page(ret.from_page, cx);
        self.scroll.restore_y(ret.scroll_y);
        self.page_scroll.insert(ret.from_page as u8, ret.scroll_y);
        cx.notify();
    }

    pub(crate) fn nav_return_banner(
        &self,
        content_width: f32,
        cx: &Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let ret = self
            .nav_return
            .as_ref()
            .filter(|r| r.from_page != self.page)?;
        let (pad, _) = page_spacing(content_width);
        Some(
            h_flex()
                .w_full()
                .flex_shrink_0()
                .bg(cx.theme().background)
                .border_b_1()
                .border_color(cx.theme().border.opacity(0.65))
                .child(
                    h_flex()
                        .w_full()
                        .max_w(px(STUDIO_CONTENT_MAX))
                        .mx_auto()
                        .px(pad)
                        .py_1p5()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("omni-nav-back")
                                .xsmall()
                                .outline()
                                .icon(IconName::ChevronLeft)
                                .label(format!("Back to {}", ret.label))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.pop_nav_return(window, cx);
                                })),
                        )
                        .child(
                            Button::new("omni-nav-dismiss")
                                .xsmall()
                                .ghost()
                                .icon(IconName::X)
                                .accessibility_label("Dismiss return bar")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.nav_return = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn navigate_to_page(&mut self, page: StudioPage, cx: &mut Context<Self>) {
        if page != self.page {
            let previous = self.page;
            self.page_scroll
                .insert(previous as u8, self.scroll.handle.offset().y);
            let offset = self
                .page_scroll
                .get(&(page as u8))
                .copied()
                .unwrap_or(px(0.));
            self.scroll.restore_y(offset);
            // Trim large off-page transient buffers when switching away without an active drilldown.
            if previous == StudioPage::History && self.hist_selected_app.is_none() {
                self.hist_hour_apps.clear();
                self.hist_app_series.clear();
            }
            if previous == StudioPage::ScreenTime
                && self.st_selected_app.is_none()
                && self.st_selected_context.is_none()
            {
                self.st_hour_apps.clear();
                self.st_hour_contexts.clear();
                self.st_app_series.clear();
            }
            if previous == StudioPage::Overview && self.points.capacity() > 600 {
                self.points.shrink_to(360);
            }
        }
        self.page = page;
        self.confirm_clear_history = false;
        self.confirm_clear_context_history = false;
        self.confirm_reset_defaults = false;
        self.confirm_clear_alerts = false;
        self.confirm_reset_db_dir = false;
        self.confirm_clear_srum = false;
        self.pending_kill = None;
        self.pending_service_action = None;
        self.diag_focus_ix = None;
        self.hist_app_focus_bar = None;
        if page == StudioPage::Overview && self.live_points_dirty {
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes_async(false, cx);
            }
            self.rebuild_live_points();
            self.live_points_dirty = false;
        }
        if matches!(
            page,
            StudioPage::Activity | StudioPage::History | StudioPage::Settings | StudioPage::Guide
        ) && self.pending_svc_check
        {
            self.pending_svc_check = false;
            self.refresh_service_status_async(cx);
        }
        if page == StudioPage::History {
            self.reload_history_async(cx);
            self.refresh_quota_usage(cx);
        } else if page == StudioPage::ScreenTime {
            let rule_keys: Vec<String> = self
                .cfg
                .wellbeing
                .category_overrides
                .keys()
                .chain(self.cfg.wellbeing.custom_app_categories.keys())
                .chain(self.cfg.wellbeing.app_limits.keys())
                .cloned()
                .collect();
            self.warm_unseen_app_names_async(rule_keys, cx);
            self.reload_screentime_async(cx);
        } else if page == StudioPage::Diagnostics {
            self.refresh_diagnostics(cx);
        } else if page == StudioPage::Hardware {
            let live_keys: Vec<String> = self.snap.apps.iter().map(|a| a.key.clone()).collect();
            self.warm_unseen_app_names_async(live_keys, cx);
            self.reload_history_async(cx);
        } else if page == StudioPage::Settings {
            if self
                .maintenance_meta_checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
            {
                self.refresh_maintenance_meta_async(cx);
            }
            if self.settings_section == pages::SettingsSection::Quotas {
                self.refresh_quota_usage(cx);
            }
        } else if page == StudioPage::Activity {
            self.refresh_activity_snapshot(cx);
        } else if matches!(page, StudioPage::Overview | StudioPage::Designer) {
            self.refresh_quota_usage(cx);
        }
    }

    pub(crate) fn set_toast_folder(&mut self, msg: String, path: std::path::PathBuf) {
        self.status_is_err = false;
        self.toast_open_folder = Some(path);
        self.toast_folder_msg = Some(msg.clone());
        self.status_toast = Some(msg);
    }

    pub(crate) fn tick_toast_auto_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.status_toast != self.toast_seen_msg {
            self.toast_seen_msg = self.status_toast.clone();
            if self.status_toast.as_ref() != self.toast_folder_msg.as_ref() {
                self.toast_open_folder = None;
                self.toast_folder_msg = None;
            }
            self.toast_expires_at = if self.status_toast.is_some() && !self.status_is_err {
                Some(Instant::now() + Duration::from_secs(4))
            } else {
                None
            };
        } else if self.status_is_err {
            self.toast_expires_at = None;
        } else if self
            .toast_expires_at
            .is_some_and(|exp| Instant::now() >= exp)
        {
            self.status_toast = None;
            self.toast_open_folder = None;
            self.toast_folder_msg = None;
            self.toast_seen_msg = None;
            self.toast_expires_at = None;
            cx.notify();
        }
    }

    pub(crate) fn refresh_on_wake(&mut self, cx: &mut Context<Self>) {
        self.sync_config_from_disk(cx);
        self.sync_system_theme(cx);
        self.poll_bus(cx);
        if self.page == StudioPage::Overview && self.live_points_dirty {
            if self.live_window_secs > 60 {
                self.maybe_reload_recent_minutes_async(false, cx);
            }
            self.rebuild_live_points();
            self.live_points_dirty = false;
        }
        if matches!(
            self.page,
            StudioPage::Activity | StudioPage::History | StudioPage::Settings | StudioPage::Guide
        ) {
            self.pending_svc_check = false;
            self.refresh_service_status_async(cx);
        }
        if self.page == StudioPage::Activity {
            self.refresh_activity_snapshot(cx);
        } else if self.page == StudioPage::Diagnostics {
            self.refresh_diagnostics(cx);
        }
        cx.notify();
    }

    pub(crate) fn add_privacy_exclusion_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .privacy_rule_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if raw.is_empty() {
            self.status_is_err = true;
            self.status_toast = Some(if self.privacy_rule_is_domain {
                "Enter a website domain or keyword to exclude (e.g. bank.com).".into()
            } else {
                "Enter an executable or app name to exclude (e.g. keepass.exe).".into()
            });
            cx.notify();
            return;
        }
        if self.privacy_rule_is_domain {
            if !self
                .cfg
                .wellbeing
                .excluded_domains
                .iter()
                .any(|r| r == &raw)
            {
                self.cfg.wellbeing.excluded_domains.push(raw.clone());
            }
        } else if !self.cfg.wellbeing.excluded_apps.iter().any(|r| r == &raw) {
            self.cfg.wellbeing.excluded_apps.push(raw.clone());
        }
        self.privacy_rule_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.status_is_err = false;
        self.status_toast = Some(format!("Added '{raw}' to Screen Time privacy exclusions"));
        self.save_and_apply(window, cx);
    }

    pub(crate) fn add_network_quota_from_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self
            .net_quota_ssid_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let gb_raw = self.net_quota_gb_input.read(cx).value().trim().to_string();
        if key.is_empty() {
            self.status_is_err = true;
            self.status_toast = Some("Enter a Wi-Fi SSID or interface name first.".into());
            cx.notify();
            return;
        }
        let daily_gb = if gb_raw.is_empty() {
            2.0
        } else {
            gb_raw.parse::<f64>().unwrap_or(0.0).clamp(0.1, 10_000.0)
        };
        let entry = self
            .cfg
            .limits
            .per_network_quotas
            .entry(key.clone())
            .or_default();
        entry.daily_gb = daily_gb;
        self.net_quota_ssid_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.net_quota_gb_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.status_is_err = false;
        self.status_toast = Some(format!("Saved {daily_gb:.1} daily cap for network '{key}'"));
        self.save_and_apply(window, cx);
    }

    pub(crate) fn apply_service_lan_policy_async(&mut self, cx: &mut Context<Self>) {
        let cgnat = self.cfg.treat_cgnat_as_lan;
        let cidrs = self.cfg.custom_lan_cidrs.clone();
        self.service_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    crate::service::configure_lan_policy_elevated(cgnat, &cidrs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.service_busy = false;
                match res {
                    Ok(()) => {
                        this.status_is_err = false;
                        this.status_toast =
                            Some("Applied telemetry LAN/CGNAT policy to Windows service".into());
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn import_srum_from_csv_async(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        if self.srum_busy {
            return;
        }
        self.srum_busy = true;
        self.status_is_err = false;
        self.status_toast = Some(format!("Importing Windows SRUM CSV {}…", path.display()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let content = std::fs::read_to_string(&path)
                        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
                    let records = omnimeter_core::srum::parse_srumutil_csv(&content)
                        .map_err(|e| format!("Invalid SRUM CSV: {e}"))?;
                    let mut db =
                        tsdb::open_writer(&config::db_path()).map_err(|e| e.to_string())?;
                    let imported =
                        tsdb::upsert_srum_records(&mut db, &records).map_err(|e| e.to_string())?;
                    Ok::<usize, String>(imported)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.srum_busy = false;
                match res {
                    Ok(n) => {
                        this.cfg.srum_last_imported_ms =
                            Some(chrono::Utc::now().timestamp_millis());
                        let _ = config::save_changes(&this.saved_cfg, &this.cfg).map(|saved| {
                            this.saved_cfg = saved.clone();
                            this.cfg = saved;
                        });
                        this.status_is_err = false;
                        this.status_toast =
                            Some(format!("Imported {n} Windows SRUM app-day baseline rows"));
                        this.reload_history_async(cx);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn capture_srum_elevated_async(&mut self, cx: &mut Context<Self>) {
        if self.srum_busy {
            return;
        }
        self.srum_busy = true;
        self.status_is_err = false;
        self.status_toast =
            Some("Requesting Windows SRUM baseline export (powercfg /srumutil)…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let temp_csv = config::data_dir().join("srumutil-import.tmp.csv");
                    let _ = std::fs::remove_file(&temp_csv);
                    let cap = crate::service::run_srumutil_elevated(&temp_csv);
                    if let Err(err) = cap {
                        let _ = std::fs::remove_file(&temp_csv);
                        return Err(err);
                    }
                    let text = std::fs::read_to_string(&temp_csv)
                        .map_err(|e| format!("Could not read SRUM report: {e}"));
                    let _ = std::fs::remove_file(&temp_csv);
                    let content = text?;
                    let records = omnimeter_core::srum::parse_srumutil_csv(&content)
                        .map_err(|e| format!("Could not parse SRUM report: {e}"))?;
                    let mut db =
                        tsdb::open_writer(&config::db_path()).map_err(|e| e.to_string())?;
                    tsdb::upsert_srum_records(&mut db, &records).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.srum_busy = false;
                match res {
                    Ok(n) => {
                        this.cfg.srum_last_imported_ms =
                            Some(chrono::Utc::now().timestamp_millis());
                        let _ = config::save_changes(&this.saved_cfg, &this.cfg).map(|saved| {
                            this.saved_cfg = saved.clone();
                            this.cfg = saved;
                        });
                        this.status_is_err = false;
                        this.status_toast = Some(format!(
                            "Imported {n} Windows SRUM baseline rows via powercfg"
                        ));
                        this.reload_history_async(cx);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn clear_srum_history_async(&mut self, cx: &mut Context<Self>) {
        if self.srum_busy {
            return;
        }
        self.srum_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async {
                    let db = tsdb::open_writer(&config::db_path()).map_err(|e| e.to_string())?;
                    tsdb::clear_srum_history(&db).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.srum_busy = false;
                match res {
                    Ok(()) => {
                        this.srum_rows.clear();
                        this.srum_totals = (0, 0);
                        this.status_is_err = false;
                        this.status_toast = Some("Cleared imported OS SRUM baseline rows".into());
                        this.reload_history_async(cx);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Could not clear SRUM baseline: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn cancel_active_export(&mut self, cx: &mut Context<Self>) {
        if !self.export_busy {
            return;
        }
        self.export_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        self.status_is_err = false;
        self.status_toast = Some("Cancelling export…".into());
        cx.notify();
    }

    pub(crate) fn run_encrypted_backup(
        &mut self,
        path: std::path::PathBuf,
        passphrase: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.maintenance_busy {
            return;
        }
        self.maintenance_busy = true;
        self.status_is_err = false;
        self.status_toast = Some(if passphrase.is_some() {
            "Saving AES-256-GCM passphrase-encrypted backup (.ombak)…".into()
        } else {
            "Saving Windows DPAPI-encrypted backup (.ombak)…".into()
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let db = config::db_path();
                    tsdb::backup_encrypted_to_path(&db, &path, passphrase.as_deref())
                        .map(|()| format!("Encrypted backup saved to {}", path.display()))
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                this.status_is_err = res.is_err();
                this.status_toast =
                    Some(res.unwrap_or_else(|e| format!("Encrypted backup failed: {e}")));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn migrate_db_folder_async(
        &mut self,
        next_dir: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.maintenance_busy {
            return;
        }
        self.maintenance_busy = true;
        self.status_is_err = false;
        self.status_toast = Some("Copying verified telemetry database to destination…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let old_db = config::db_path();
                    let target_dir = next_dir.clone().unwrap_or_else(config::data_dir);
                    std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
                    let new_db = target_dir.join("telemetry.db");
                    let same = old_db == new_db
                        || (old_db.exists()
                            && new_db.exists()
                            && std::fs::canonicalize(&old_db).ok()
                                == std::fs::canonicalize(&new_db).ok());
                    if !same && old_db.exists() {
                        tsdb::backup_to_path(&old_db, &new_db).map_err(|e| e.to_string())?;
                    }
                    config::set_custom_db_dir_override(next_dir.as_deref())
                        .map_err(|e| e.to_string())?;
                    Ok::<std::path::PathBuf, String>(new_db)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                match res {
                    Ok(new_db) => {
                        this.custom_db_dir = config::custom_db_dir_override();
                        this.status_is_err = false;
                        this.status_toast = Some(format!(
                            "Database target set to {} — restart Agent/Studio for live writes to switch files.",
                            new_db.display()
                        ));
                        this.reload_history_async(cx);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Database move failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_history_compare_async(&mut self, cx: &mut Context<Self>) {
        if self.hist_cmp_busy {
            return;
        }
        self.hist_cmp_busy = true;
        let (a0, a1) = self.hist_cmp_a;
        let (b0, b1) = self.hist_cmp_b;
        let af = tsdb::day_key(a0.min(a1));
        let at = tsdb::day_key(a0.max(a1));
        let bf = tsdb::day_key(b0.min(b1));
        let bt = tsdb::day_key(b0.max(b1));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let db = tsdb::open_readonly(&config::db_path()).map_err(|e| e.to_string())?;
                    Ok::<tsdb::RangeComparison, String>(tsdb::compare_ranges_summary(
                        &db, &af, &at, &bf, &bt,
                    ))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.hist_cmp_busy = false;
                match res {
                    Ok(cmp) => {
                        this.hist_cmp_result = Some(cmp);
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Range comparison failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_restore_modal(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let needs_pass = tsdb::is_passphrase_backup_file(&path);
        let is_encrypted = tsdb::is_encrypted_backup_file(&path);
        let existing = self.backup_pass_input.read(cx).value().trim().to_string();
        self.restore_modal_pass
            .update(cx, |st, cx| st.set_value(existing, window, cx));
        self.restore_merge_hours = true;
        self.restore_replace_existing = false;
        self.restore_modal = Some((path, needs_pass, is_encrypted));
        if needs_pass {
            window.focus(&self.restore_modal_pass.focus_handle(cx), cx);
        } else {
            window.focus(&self.restore_modal_focus, cx);
        }
        cx.notify();
    }

    pub(crate) fn confirm_restore_modal(&mut self, cx: &mut Context<Self>) {
        if self.maintenance_busy {
            return;
        }
        let Some((path, needs_pass, _)) = self.restore_modal.clone() else {
            return;
        };
        let pass_raw = self.restore_modal_pass.read(cx).value().trim().to_string();
        if needs_pass && pass_raw.is_empty() {
            self.status_is_err = true;
            self.status_toast = Some("Enter the .ombak backup passphrase to restore.".into());
            cx.notify();
            return;
        }
        let pass_opt = (!pass_raw.is_empty()).then_some(pass_raw);
        let opts = tsdb::RestoreOptions {
            replace_existing: self.restore_replace_existing,
            merge_missing_hours: self.restore_merge_hours,
        };
        let context_days = self.cfg.wellbeing.context_retention_days;
        self.restore_modal = None;
        self.maintenance_busy = true;
        self.status_is_err = false;
        self.status_toast = Some(if opts.replace_existing {
            "Saving safety snapshot & replacing matching days…".into()
        } else if opts.merge_missing_hours {
            "Saving safety snapshot & merging missing days + hours…".into()
        } else {
            "Saving safety snapshot & importing missing days…".into()
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let db = config::db_path();
                    tsdb::open_writer(&db)
                        .and_then(|mut dst| {
                            let summary = tsdb::restore_encrypted_from_path_with_options(
                                &mut dst,
                                &path,
                                pass_opt.as_deref(),
                                opts,
                            )?;
                            if let Some(context_days) = context_days {
                                tsdb::prune_context_history(&dst, context_days)?;
                            }
                            Ok(summary)
                        })
                        .map(|s| {
                            let _ = control::send_command(&ControlCommand::HistoryImported);
                            format!(
                                "Restore complete ({:?}): {} days added, {} app rows imported",
                                s.source, s.days_imported, s.apps_imported
                            )
                        })
                        .map_err(|e| format!("Restore error: {e}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.maintenance_busy = false;
                this.status_is_err = result.is_err();
                this.status_toast = Some(result.unwrap_or_else(|e| e));
                this.reload_history_async(cx);
                this.reload_screentime_async(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn add_osd_game_profile_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .osd_rule_app_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        if raw.is_empty() {
            return;
        }
        let pattern = if raw.ends_with(".exe") {
            raw
        } else {
            format!("{raw}.exe")
        };
        let profile = omnimeter_core::config::OsdGameProfile {
            corner: self.cfg.osd_corner,
            opacity: self.cfg.osd_opacity,
            show_fps: self.osd_rule_fps,
            show_01pct_low: self.osd_rule_p01,
            show_stutters: self.osd_rule_stutters,
            show_frametime_graph: self.osd_rule_ft_graph,
            show_bottleneck: self.osd_rule_bottleneck,
            chips: self.cfg.osd_chips.clone(),
        };
        self.cfg.osd_game_profiles.insert(pattern.clone(), profile);
        self.osd_rule_app_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.status_is_err = false;
        self.status_toast = Some(format!("Saved Gaming OSD profile for {pattern}"));
        self.save_and_apply(window, cx);
    }

    pub(crate) fn toggle_osd_benchmark(&mut self, cx: &mut Context<Self>) {
        if !self.osd_bench_active {
            self.osd_bench_active = true;
            self.osd_bench_started = Some(Instant::now());
            self.osd_bench_samples.clear();
            self.status_is_err = false;
            self.status_toast = Some("Gaming OSD benchmark recording started (1 Hz)…".into());
        } else {
            self.osd_bench_active = false;
            let elapsed = self
                .osd_bench_started
                .take()
                .map_or(0.0, |t| t.elapsed().as_secs_f32());
            let samples = std::mem::take(&mut self.osd_bench_samples);
            if samples.is_empty() {
                self.status_is_err = true;
                self.status_toast = Some(
                    "Benchmark stopped: no active DXGI FPS samples captured (launch a DX/3D window or toggle OSD).".into(),
                );
            } else {
                let n = samples.len() as f32;
                let avg_fps = samples.iter().map(|s| s.fps).sum::<f32>() / n;
                let p1_low_fps = samples
                    .iter()
                    .filter(|s| s.fps_1pct_low > 0.0)
                    .map(|s| s.fps_1pct_low)
                    .fold(f32::INFINITY, f32::min);
                let p01_low_fps = samples
                    .iter()
                    .filter(|s| s.fps_01pct_low > 0.0)
                    .map(|s| s.fps_01pct_low)
                    .fold(f32::INFINITY, f32::min);
                let total_stutters = samples.iter().map(|s| s.stutters).sum();
                let peak_frametime_ms = samples
                    .iter()
                    .map(|s| s.frametime_ms)
                    .filter(|&ft| ft > 0.0)
                    .fold(0.0_f32, f32::max);
                let summary = crate::OsdBenchSummary {
                    started_at: Local::now().to_rfc3339(),
                    duration_secs: elapsed.max(n),
                    sample_count: samples.len(),
                    avg_fps,
                    p1_low_fps: if p1_low_fps.is_finite() {
                        p1_low_fps
                    } else {
                        0.0
                    },
                    p01_low_fps: if p01_low_fps.is_finite() {
                        p01_low_fps
                    } else {
                        0.0
                    },
                    total_stutters,
                    peak_frametime_ms,
                    samples,
                };
                self.status_is_err = false;
                self.status_toast = Some(format!(
                    "Benchmark captured {}s · Avg {:.1} FPS · 1% {:.1} · 0.1% {:.1}",
                    summary.sample_count, summary.avg_fps, summary.p1_low_fps, summary.p01_low_fps
                ));
                self.osd_bench_last = Some(summary);
            }
        }
        cx.notify();
    }

    pub(crate) fn export_osd_benchmark(&mut self, csv: bool, cx: &mut Context<Self>) {
        if self.export_busy {
            return;
        }
        let Some(summary) = self.osd_bench_last.clone() else {
            return;
        };
        self.export_busy = true;
        self.export_progress_label = Some("Exporting OSD benchmark…".into());
        let ext = if csv { "csv" } else { "json" };
        let path = config::data_dir().join(format!(
            "omnimeter-osd-benchmark-{}.{ext}",
            Local::now().format("%Y%m%d-%H%M%S")
        ));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    let content = if csv {
                        let mut out = String::from(
                            "TimestampMs,FPS,FrametimeMs,Low1PctFPS,Low01PctFPS,Stutters\n",
                        );
                        for s in &summary.samples {
                            use std::fmt::Write as _;
                            let _ = writeln!(
                                out,
                                "{},{:.2},{:.2},{:.2},{:.2},{}",
                                s.ts_ms,
                                s.fps,
                                s.frametime_ms,
                                s.fps_1pct_low,
                                s.fps_01pct_low,
                                s.stutters
                            );
                        }
                        Ok(out)
                    } else {
                        serde_json::to_string_pretty(&serde_json::json!({
                            "started_at": summary.started_at,
                            "duration_secs": summary.duration_secs,
                            "sample_count": summary.sample_count,
                            "avg_fps": summary.avg_fps,
                            "p1_low_fps": summary.p1_low_fps,
                            "p01_low_fps": summary.p01_low_fps,
                            "total_stutters": summary.total_stutters,
                            "samples": summary.samples.iter().map(|s| serde_json::json!({
                                "ts_ms": s.ts_ms,
                                "fps": s.fps,
                                "frametime_ms": s.frametime_ms,
                                "fps_1pct_low": s.fps_1pct_low,
                                "fps_01pct_low": s.fps_01pct_low,
                                "stutters": s.stutters,
                            })).collect::<Vec<_>>(),
                        }))
                        .map_err(|e| e.to_string())
                    };
                    content
                        .and_then(|s| config::write_atomic(&path, &s).map_err(|e| e.to_string()))
                        .map(|()| path)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export_busy = false;
                this.export_progress_label = None;
                match res {
                    Ok(path) => {
                        this.set_toast_folder(
                            format!("Exported benchmark to {}", path.display()),
                            path,
                        );
                    }
                    Err(e) => {
                        this.status_is_err = true;
                        this.status_toast = Some(format!("Benchmark export failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn apply_custom_compare_dates(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parse = |inp: &Entity<InputState>, fallback: NaiveDate| -> Result<NaiveDate, String> {
            let raw = inp.read(cx).value().trim().to_string();
            if raw.is_empty() {
                return Ok(fallback);
            }
            NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
                .map_err(|_| format!("Invalid date '{raw}' — use YYYY-MM-DD"))
        };
        let res = (|| -> Result<_, String> {
            let a0 = parse(&self.hist_cmp_from_a_input, self.hist_cmp_a.0)?;
            let a1 = parse(&self.hist_cmp_to_a_input, self.hist_cmp_a.1)?;
            let b0 = parse(&self.hist_cmp_from_b_input, self.hist_cmp_b.0)?;
            let b1 = parse(&self.hist_cmp_to_b_input, self.hist_cmp_b.1)?;
            Ok(((a0.min(a1), a0.max(a1)), (b0.min(b1), b0.max(b1))))
        })();
        match res {
            Ok((a, b)) => {
                self.hist_cmp_a = a;
                self.hist_cmp_b = b;
                self.hist_cmp_from_a_input.update(cx, |s, cx| {
                    s.set_value(a.0.format("%Y-%m-%d").to_string(), window, cx)
                });
                self.hist_cmp_to_a_input.update(cx, |s, cx| {
                    s.set_value(a.1.format("%Y-%m-%d").to_string(), window, cx)
                });
                self.hist_cmp_from_b_input.update(cx, |s, cx| {
                    s.set_value(b.0.format("%Y-%m-%d").to_string(), window, cx)
                });
                self.hist_cmp_to_b_input.update(cx, |s, cx| {
                    s.set_value(b.1.format("%Y-%m-%d").to_string(), window, cx)
                });
                self.refresh_history_compare_async(cx);
            }
            Err(e) => {
                self.status_is_err = true;
                self.status_toast = Some(e);
                cx.notify();
            }
        }
    }
}
