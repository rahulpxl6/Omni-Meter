//! OmniMeter Taskbar Discovery (Primary `Shell_TrayWnd` + Multi-Monitor `Shell_SecondaryTrayWnd`)
//! paired with auto-hide reveal detection and UI Automation geometry caching.

use omnimeter_core::config::Placement;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, GetWindowRect, IsWindowVisible,
};

#[derive(Clone, Debug)]
pub struct TaskbarInfo {
    pub hwnd: HWND,
    pub primary: bool,
    pub rect: RECT,
    pub tray: Option<RECT>,
    pub dpi: u32,
    pub visible: bool,
    pub buttons: Vec<RECT>,
    pub tray_left: Option<i32>,
}

unsafe impl Send for TaskbarInfo {}
unsafe impl Sync for TaskbarInfo {}

impl TaskbarInfo {
    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    pub fn height(&self) -> i32 {
        (self.rect.bottom - self.rect.top).max(24)
    }

    pub fn slot(&self, placement: Placement, width: i32, offset_dip: i32) -> RECT {
        let s = self.scale();
        let px = |dip: f32| (dip * s).round() as i32;
        let r = self.rect;
        let offset = px(offset_dip as f32);
        let tray_margin = px(10.0);
        let raw_tray_left = self
            .tray_left
            .or(self.tray.map(|t| t.left))
            .unwrap_or(r.right - px(if self.primary { 260.0 } else { 120.0 }));
        let max_right_edge = (raw_tray_left - tray_margin).max(r.left + width);

        let mut valid_buttons: Vec<RECT> = self
            .buttons
            .iter()
            .copied()
            .filter(|b| b.left >= r.left - 2 && b.right <= raw_tray_left + 2)
            .collect();
        valid_buttons.sort_by_key(|b| b.left);

        let x = match placement {
            Placement::TaskbarLeft => {
                let gap = px(10.0);
                let mut candidate = r.left + px(10.0);
                for b in &valid_buttons {
                    if b.left < candidate + width + gap && b.right + gap > candidate {
                        candidate = b.right + gap;
                    }
                }
                candidate + offset
            }
            _ => {
                let gap = px(10.0);
                let ideal = raw_tray_left - tray_margin - width - offset;
                let mut candidate = ideal;
                // Avoid colliding into rightmost taskbar app icons if possible.
                if let Some(rightmost_app) = valid_buttons
                    .iter()
                    .rev()
                    .find(|b| b.right <= raw_tray_left - tray_margin)
                {
                    if candidate < rightmost_app.right + gap && rightmost_app.right + gap + width <= raw_tray_left - 4 {
                        candidate = rightmost_app.right + gap;
                    }
                }
                candidate.min(max_right_edge - width)
            }
        };

        let upper_x = match placement {
            Placement::TaskbarLeft => (max_right_edge - width).max(r.left),
            _ => (max_right_edge - width).max(r.left),
        };
        let x = x.clamp(r.left, upper_x);
        RECT {
            left: x,
            top: r.top,
            right: x + width,
            bottom: r.bottom,
        }
    }
}

fn rect_of(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok()? };
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

fn is_auto_hide_enabled() -> bool {
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        (SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32 & ABS_AUTOHIDE) != 0
    }
}

fn monitor_rect_of(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(mon, &mut mi).as_bool().then_some(mi.rcMonitor)
    }
}

/// Returns true only when the taskbar sits cleanly inside its monitor (not retracted or mid-slide).
fn is_taskbar_onscreen(hwnd: HWND, rect: RECT) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
    }
    let Some(mon) = monitor_rect_of(hwnd) else {
        return true;
    };
    let inter_w = (rect.right.min(mon.right) - rect.left.max(mon.left)).max(0);
    let inter_h = (rect.bottom.min(mon.bottom) - rect.top.max(mon.top)).max(0);
    let full_w = (rect.right - rect.left).max(1);
    let full_h = (rect.bottom - rect.top).max(1);
    // Horizontal taskbars retract top/bottom; vertical taskbars retract left/right.
    let horiz_vis = inter_h * 100 >= full_h * 82 && inter_w >= full_w / 2;
    let vert_vis = inter_w * 100 >= full_w * 82 && inter_h >= full_h / 2;
    let retracted = !(horiz_vis || vert_vis);
    if retracted {
        return false;
    }
    if is_auto_hide_enabled() {
        // Auto-hide at 1-2px peek strip must not render docked capsules.
        return inter_h >= 24 && inter_w >= 24;
    }
    true
}

pub fn enumerate_taskbars() -> Vec<HWND> {
    struct List(Vec<(HWND, bool)>);
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let list = &mut *(lp.0 as *mut List);
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut cls);
        if n > 0 {
            let name = String::from_utf16_lossy(&cls[..n as usize]);
            if name == "Shell_TrayWnd" {
                list.0.push((hwnd, true));
            } else if name == "Shell_SecondaryTrayWnd" {
                list.0.push((hwnd, false));
            }
        }
        true.into()
    }
    let mut list = List(Vec::new());
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut list as *mut List as isize));
    }
    list.0.sort_by_key(|(_, primary)| !*primary);
    list.0.into_iter().map(|(h, _)| h).collect()
}

pub type SharedTaskbars = Arc<Mutex<Vec<TaskbarInfo>>>;

fn query_taskbar(
    uia: &IUIAutomation,
    hwnd: HWND,
    primary: bool,
    prev: Option<&TaskbarInfo>,
    run_uia: bool,
) -> Option<TaskbarInfo> {
    let rect = rect_of(hwnd)?;
    let visible = is_taskbar_onscreen(hwnd, rect);
    let tray = unsafe { FindWindowExW(hwnd, None, w!("TrayNotifyWnd"), None).ok().and_then(rect_of) };
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        d => d,
    };
    let mut info = TaskbarInfo {
        hwnd,
        primary,
        rect,
        tray,
        dpi,
        visible,
        buttons: prev.map(|p| p.buttons.clone()).unwrap_or_default(),
        tray_left: prev.and_then(|p| p.tray_left),
    };

    if !visible || !run_uia {
        if let Some(t) = tray {
            info.tray_left = Some(info.tray_left.map_or(t.left, |l| l.min(t.left)));
        }
        return Some(info);
    }

    let tb_w = (rect.right - rect.left).max(1);
    let mut next_buttons = Vec::new();
    let mut next_tray_left = tray.map(|t| t.left);

    unsafe {
        if let Ok(root) = uia.ElementFromHandle(hwnd) {
            if let Ok(cache) = uia.CreateCacheRequest() {
                let _ = cache.AddProperty(UIA_ClassNamePropertyId);
                let _ = cache.AddProperty(UIA_AutomationIdPropertyId);
                let _ = cache.AddProperty(UIA_BoundingRectanglePropertyId);
                let _ = cache.AddProperty(UIA_ControlTypePropertyId);
                if let (Ok(cond), Ok(all)) = (
                    uia.CreateTrueCondition(),
                    root.FindAllBuildCache(TreeScope_Descendants, &uia.CreateTrueCondition().ok()?, &cache),
                ) {
                    let _ = cond;
                    if let Ok(len) = all.Length() {
                        for i in 0..len {
                            let Ok(e) = all.GetElement(i) else { continue };
                            let class = e.CachedClassName().map(|s| s.to_string()).unwrap_or_default();
                            let id = e.CachedAutomationId().map(|s| s.to_string()).unwrap_or_default();
                            let ctype = e.CachedControlType().map(|c| c.0).unwrap_or_default();
                            let Ok(r) = e.CachedBoundingRectangle() else { continue };
                            let ew = r.right - r.left;
                            let eh = r.bottom - r.top;
                            if ew <= 4 || eh <= 8 || ew >= (tb_w * 72 / 100) {
                                continue;
                            }
                            if r.bottom < rect.top - 4 || r.top > rect.bottom + 4 {
                                continue;
                            }

                            let is_tray_el = class.starts_with("SystemTray.")
                                || class == "TrayNotifyWnd"
                                || id.contains("SystemTray")
                                || id.contains("ShowHiddenIcons")
                                || id.contains("OverflowChevron")
                                || id.contains("TrayChevron");

                            let is_taskbar_button = class == "Taskbar.TaskListButtonAutomationPeer"
                                || class == "Taskbar.ExperienceToggleButtonAutomationPeer"
                                || class == "Taskbar.WidgetsButtonAutomationPeer"
                                || (class == "ToggleButton" && id.ends_with("Button"))
                                || id == "WidgetsButton"
                                || id.contains("Widget")
                                || class.contains("Widget")
                                || id == "StartButton"
                                || id == "SearchButton"
                                || id == "TaskViewButton"
                                || id.starts_with("Appid:")
                                // UIA Button (50000) / MenuItem (50011) controls inside taskbar bounds
                                || ((ctype == 50000 || ctype == 50011) && ew < 320);

                            if is_tray_el {
                                next_tray_left = Some(next_tray_left.map_or(r.left, |l| l.min(r.left)));
                            } else if is_taskbar_button {
                                // Only push right-side button elements to tray if clearly inside right tray block
                                if class.contains("Tray") {
                                    next_tray_left = Some(next_tray_left.map_or(r.left, |l| l.min(r.left)));
                                } else {
                                    next_buttons.push(r);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !next_buttons.is_empty() {
        info.buttons = next_buttons;
    }
    if next_tray_left.is_some() {
        info.tray_left = next_tray_left;
    }
    Some(info)
}

pub fn spawn_layout_watcher() -> SharedTaskbars {
    let shared: SharedTaskbars = Arc::new(Mutex::new(Vec::new()));
    let out = shared.clone();
    let _ = std::thread::Builder::new()
        .name("omnimeter-taskbar-uia".into())
        .spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return;
            }
            let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
                return;
            };
            let mut last_uia = Instant::now() - Duration::from_secs(10);
            let mut prev_list: Vec<TaskbarInfo> = Vec::new();
            let mut settle_rescan_at: Option<Instant> = None;

            loop {
                let hwnds = enumerate_taskbars();
                let now = Instant::now();
                let rect_or_vis_changed = hwnds.len() != prev_list.len()
                    || hwnds.iter().enumerate().any(|(i, &h)| {
                        let cur_r = rect_of(h);
                        let cur_v = cur_r.is_some_and(|r| is_taskbar_onscreen(h, r));
                        let p = prev_list.get(i);
                        p.is_none_or(|p| {
                            p.hwnd != h || p.visible != cur_v || (cur_v && cur_r != Some(p.rect))
                        })
                    });

                let revealed = hwnds.iter().enumerate().any(|(i, &h)| {
                    let cur_v = rect_of(h).is_some_and(|r| is_taskbar_onscreen(h, r));
                    cur_v && prev_list.get(i).is_none_or(|p| !p.visible)
                });
                if revealed {
                    // Schedule a follow-up UIA scan after Windows finishes slide-in animation.
                    settle_rescan_at = Some(now + Duration::from_millis(260));
                }

                let due_settle = settle_rescan_at.is_some_and(|t| now >= t);
                if due_settle {
                    settle_rescan_at = None;
                }

                let run_uia = rect_or_vis_changed
                    || due_settle
                    || now.duration_since(last_uia) >= Duration::from_millis(1600);
                if run_uia {
                    last_uia = now;
                }

                let mut list = Vec::with_capacity(hwnds.len());
                for (idx, h) in hwnds.into_iter().enumerate() {
                    let prev = prev_list.iter().find(|p| p.hwnd == h);
                    if let Some(tb) = query_taskbar(&uia, h, idx == 0, prev, run_uia) {
                        list.push(tb);
                    }
                }
                prev_list = list.clone();
                if let Ok(mut g) = out.lock() {
                    *g = list;
                }
                std::thread::sleep(Duration::from_millis(220));
            }
        });
    shared
}
