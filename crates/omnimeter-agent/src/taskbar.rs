//! OmniMeter Taskbar Discovery (Primary `Shell_TrayWnd` + Multi-Monitor `Shell_SecondaryTrayWnd`)
//! paired with auto-hide reveal detection and UI Automation geometry caching.

use omnimeter_core::config::Placement;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WAIT_EVENT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, SetWinEventHook, TreeScope_Descendants,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId,
    UIA_ControlTypePropertyId, UnhookWinEvent, HWINEVENTHOOK,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, FindWindowExW, GetAncestor, GetClassNameW, GetWindowRect,
    IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, TranslateMessage,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW, GA_ROOT, MSG, MWMO_ALERTABLE, PM_REMOVE, QS_ALLINPUT,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

#[derive(Clone, Debug, PartialEq, Eq)]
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

    /// Returns the `(left, right)` screen-X pixel bounds inside the taskbar reserved for widgets
    /// between the left edge padding and the system tray edge padding.
    pub fn usable_horizontal_bounds(&self) -> (i32, i32) {
        let px = |dip: i32| (dip as f32 * self.scale()).round() as i32;
        let gap = px(10);
        let left = self.rect.left + gap;
        let right = self
            .tray_left
            .or(self.tray.map(|r| r.left))
            .unwrap_or(self.rect.right - px(if self.primary { 260 } else { 190 }))
            .min(self.rect.right)
            - gap;
        (left, right)
    }

    /// Returns sorted `(min_left, max_left)` screen-X intervals where a horizontal widget of
    /// `width` pixels fits in empty taskbar space without overlapping any taskbar icons or tray.
    pub fn free_slots(&self, width: i32) -> Vec<(i32, i32)> {
        let tb_w = self.rect.right - self.rect.left;
        let tb_h = self.rect.bottom - self.rect.top;
        if tb_h > tb_w * 2 {
            // Vertical taskbars cannot host horizontal wide pills without clipping.
            return Vec::new();
        }
        let px = |dip: i32| (dip as f32 * self.scale()).round() as i32;
        let gap = px(10);
        let (left, right) = self.usable_horizontal_bounds();
        let unready_geometry = self.buttons.is_empty() && (self.primary || self.tray.is_none());
        if width <= 0 || width > right - left || unready_geometry {
            return Vec::new();
        }
        let mut occupied: Vec<_> = self
            .buttons
            .iter()
            .filter(|r| r.right > left && r.left < right)
            .map(|r| (r.left - gap, r.right + gap))
            .collect();
        occupied.sort_unstable();
        let mut cursor = left;
        let mut ranges = Vec::new();
        // The sentinel evaluates the final free interval before the system tray.
        for (start, end) in occupied.into_iter().chain(std::iter::once((right, right))) {
            let max_left = start.min(right) - width;
            if max_left >= cursor {
                ranges.push((cursor, max_left));
            }
            cursor = cursor.max(end);
        }
        ranges
    }

    /// Converts an arbitrary dragged screen X (`left` edge of the pill/group) into the closest
    /// edge-anchored `(Placement, offset_dip)` so re-evaluating `slot()` lands back on `x`.
    pub fn placement_and_offset_for_x(&self, width: i32, x: i32) -> (Placement, i32) {
        let (left, right) = self.usable_horizontal_bounds();
        let scale = self.scale().max(0.5);
        let dist_left = x - left;
        let dist_right = (right - width) - x;
        if dist_left <= dist_right {
            let offset = (dist_left as f32 / scale).round() as i32;
            (Placement::TaskbarLeft, offset.clamp(-4000, 4000))
        } else {
            let offset = (dist_right as f32 / scale).round() as i32;
            (Placement::TaskbarRight, offset.clamp(-4000, 4000))
        }
    }

    pub fn slot(&self, placement: Placement, width: i32, offset_dip: i32) -> Option<RECT> {
        let ranges = self.free_slots(width);
        if ranges.is_empty() {
            return None;
        }
        let px = |dip: i32| (dip as f32 * self.scale()).round() as i32;
        let (left, right) = self.usable_horizontal_bounds();
        let ideal = if placement == Placement::TaskbarLeft {
            left + px(offset_dip)
        } else {
            right - width - px(offset_dip)
        };
        let best = nearest_free_x(&ranges, ideal)?;
        Some(RECT {
            left: best,
            right: best + width,
            top: self.rect.top,
            bottom: self.rect.bottom,
        })
    }
}

/// Clamps `desired_x` into the closest valid `[min_left, max_left]` interval in `ranges`.
pub fn nearest_free_x(ranges: &[(i32, i32)], desired_x: i32) -> Option<i32> {
    ranges
        .iter()
        .map(|&(lo, hi)| desired_x.clamp(lo, hi))
        .min_by_key(|&x| x.abs_diff(desired_x))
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
        GetMonitorInfoW(mon, &mut mi)
            .as_bool()
            .then_some(mi.rcMonitor)
    }
}

/// Returns true only when the taskbar sits cleanly inside its monitor (not retracted or mid-slide).
fn is_taskbar_onscreen(hwnd: HWND, rect: RECT, auto_hide: bool) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
    }
    let Some(mon) = monitor_rect_of(hwnd) else {
        return true;
    };
    taskbar_intersection_visible(rect, mon, auto_hide)
}

fn taskbar_intersection_visible(rect: RECT, mon: RECT, auto_hide: bool) -> bool {
    let inter_w = (rect.right.min(mon.right) - rect.left.max(mon.left)).max(0);
    let inter_h = (rect.bottom.min(mon.bottom) - rect.top.max(mon.top)).max(0);
    let full_w = (rect.right - rect.left).max(1);
    let full_h = (rect.bottom - rect.top).max(1);
    // Horizontal taskbars retract top/bottom; vertical taskbars retract left/right.
    let visible = if full_w >= full_h {
        inter_h * 100 >= full_h * 82 && inter_w >= full_w / 2
    } else {
        inter_w * 100 >= full_w * 82 && inter_h >= full_h / 2
    };
    visible && (!auto_hide || (inter_h >= 24 && inter_w >= 24))
}

pub fn enumerate_taskbar_entries() -> Vec<(HWND, bool)> {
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
    list.0
}

pub type SharedTaskbars = Arc<Mutex<Vec<TaskbarInfo>>>;

fn query_taskbar(
    uia: &IUIAutomation,
    true_cond: Option<&IUIAutomationCondition>,
    hwnd: HWND,
    primary: bool,
    prev: Option<&TaskbarInfo>,
    run_uia: bool,
    sampling: (RECT, bool),
) -> TaskbarInfo {
    let (rect, visible) = sampling;
    let tray = unsafe {
        FindWindowExW(hwnd, None, w!("TrayNotifyWnd"), None)
            .ok()
            .and_then(rect_of)
    };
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
            info.tray_left = Some(t.left);
        }
        return info;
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
                if let Some(cond) = true_cond {
                    if let Ok(all) = root.FindAllBuildCache(TreeScope_Descendants, cond, &cache) {
                        if let Ok(len) = all.Length() {
                            for i in 0..len {
                                let Ok(e) = all.GetElement(i) else { continue };
                                let class = e
                                    .CachedClassName()
                                    .map(|s| s.to_string())
                                    .unwrap_or_default();
                                let id = e
                                    .CachedAutomationId()
                                    .map(|s| s.to_string())
                                    .unwrap_or_default();
                                let ctype = e.CachedControlType().map(|c| c.0).unwrap_or_default();
                                let Ok(r) = e.CachedBoundingRectangle() else {
                                    continue;
                                };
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
                                    || id.contains("Clock")
                                    || id.contains("DateTime")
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
                                    next_tray_left =
                                        Some(next_tray_left.map_or(r.left, |l| l.min(r.left)));
                                } else if is_taskbar_button {
                                    // Only push right-side button elements to tray if clearly inside right tray block
                                    if class.contains("Tray") {
                                        next_tray_left =
                                            Some(next_tray_left.map_or(r.left, |l| l.min(r.left)));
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
    }

    if !next_buttons.is_empty() || !primary {
        info.buttons = next_buttons;
    }
    if next_tray_left.is_some() {
        info.tray_left = next_tray_left;
    }
    info
}

static WIN_EVENT_DIRTY: AtomicBool = AtomicBool::new(false);

fn is_taskbar_class_slice(slice: &[u16]) -> bool {
    const SHELL_TRAY: [u16; 13] = [
        b'S' as u16,
        b'h' as u16,
        b'e' as u16,
        b'l' as u16,
        b'l' as u16,
        b'_' as u16,
        b'T' as u16,
        b'r' as u16,
        b'a' as u16,
        b'y' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
    ];
    const SEC_TRAY: [u16; 22] = [
        b'S' as u16,
        b'h' as u16,
        b'e' as u16,
        b'l' as u16,
        b'l' as u16,
        b'_' as u16,
        b'S' as u16,
        b'e' as u16,
        b'c' as u16,
        b'o' as u16,
        b'n' as u16,
        b'd' as u16,
        b'a' as u16,
        b'r' as u16,
        b'y' as u16,
        b'T' as u16,
        b'r' as u16,
        b'a' as u16,
        b'y' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
    ];
    slice == SHELL_TRAY || slice == SEC_TRAY
}

fn is_taskbar_window_class(hwnd: HWND) -> bool {
    let mut cls = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut cls) };
    if n <= 0 {
        return false;
    }
    is_taskbar_class_slice(&cls[..n as usize])
}

fn is_taskbar_win_event(event: u32) -> bool {
    matches!(
        event,
        EVENT_OBJECT_CREATE
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_REORDER
            | EVENT_OBJECT_LOCATIONCHANGE
    )
}

unsafe extern "system" fn taskbar_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _event_time: u32,
) {
    if hwnd.0.is_null() || !is_taskbar_win_event(event) {
        return;
    }
    let root = GetAncestor(hwnd, GA_ROOT);
    let target = if root.0.is_null() { hwnd } else { root };
    if is_taskbar_window_class(target) {
        WIN_EVENT_DIRTY.store(true, Ordering::Release);
    }
}

unsafe fn pump_sta_messages() {
    let mut msg = MSG::default();
    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

static WATCHER_WAKE_EVENT: OnceLock<usize> = OnceLock::new();

fn watcher_wake_event() -> Option<windows::Win32::Foundation::HANDLE> {
    let raw = *WATCHER_WAKE_EVENT.get_or_init(|| unsafe {
        CreateEventW(None, false, false, None)
            .map(|h| h.0 as usize)
            .unwrap_or(0)
    });
    (raw != 0).then_some(windows::Win32::Foundation::HANDLE(raw as *mut _))
}

unsafe fn wait_for_taskbar_events(timeout_ms: u32) {
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
    let wake_ev = watcher_wake_event();
    loop {
        pump_sta_messages();
        if WIN_EVENT_DIRTY.load(Ordering::Acquire) || WATCHER_FORCE_REFRESH.load(Ordering::Acquire)
        {
            break;
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            break;
        }
        let ms = rem.as_millis().min(u128::from(timeout_ms)) as u32;
        if let Some(ev) = wake_ev {
            let handles = [ev];
            let r = MsgWaitForMultipleObjectsEx(Some(&handles), ms, QS_ALLINPUT, MWMO_ALERTABLE);
            if r != WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                break;
            }
        } else {
            let r = MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_ALERTABLE);
            if r != WAIT_OBJECT_0 {
                break;
            }
        }
    }
}

static WATCHER_WAKE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();
static WATCHER_FORCE_REFRESH: AtomicBool = AtomicBool::new(false);

fn watcher_wake_pair() -> &'static (Mutex<bool>, Condvar) {
    WATCHER_WAKE.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

pub fn wake_layout_watcher() {
    let (m, cv) = watcher_wake_pair();
    if let Ok(mut g) = m.lock() {
        *g = true;
        cv.notify_one();
    }
    if let Some(ev) = watcher_wake_event() {
        unsafe {
            let _ = SetEvent(ev);
        }
    }
}

pub fn reset_and_wake(shared: &SharedTaskbars) {
    if let Ok(mut list) = shared.lock() {
        list.clear();
    }
    WATCHER_FORCE_REFRESH.store(true, Ordering::Release);
    wake_layout_watcher();
}

pub fn spawn_layout_watcher(docked_active: Arc<AtomicBool>, agent: HWND) -> SharedTaskbars {
    let shared: SharedTaskbars = Arc::new(Mutex::new(Vec::new()));
    let out = shared.clone();
    let agent = agent.0 as isize;
    let _ = std::thread::Builder::new()
        .name("omnimeter-taskbar-uia".into())
        .spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            let Ok(uia) =
                CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let true_cond = uia.CreateTrueCondition().ok();
            let mut hook: Option<HWINEVENTHOOK> = None;
            let mut last_uia = Instant::now() - Duration::from_secs(10);
            let mut prev_list: Vec<TaskbarInfo> = Vec::new();
            let mut entries = Vec::new();
            let mut discover_at = Instant::now();
            let mut auto_hide = false;
            let mut settle_rescan_at: Option<Instant> = None;
            let mut pending_dirty_at: Option<Instant> = None;

            loop {
                if !docked_active.load(Ordering::Acquire) {
                    if let Some(h) = hook.take() {
                        let _ = UnhookWinEvent(h);
                    }
                    if !prev_list.is_empty() {
                        prev_list.clear();
                        if let Ok(mut g) = out.lock() {
                            g.clear();
                        }
                    }
                    let (m, cv) = watcher_wake_pair();
                    if let Ok(g) = m.lock() {
                        if let Ok((mut woken_g, _)) =
                            cv.wait_timeout_while(g, Duration::from_secs(5), |woken| {
                                !*woken && !docked_active.load(Ordering::Acquire)
                            })
                        {
                            *woken_g = false;
                        }
                    }
                    discover_at = Instant::now();
                    continue;
                }
                if hook.is_none() {
                    let h = SetWinEventHook(
                        EVENT_OBJECT_CREATE,
                        EVENT_OBJECT_LOCATIONCHANGE,
                        None,
                        Some(taskbar_win_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );
                    if !h.is_invalid() {
                        hook = Some(h);
                    }
                }
                pump_sta_messages();
                let now = Instant::now();
                let force_refresh = WATCHER_FORCE_REFRESH.swap(false, Ordering::AcqRel);
                if force_refresh {
                    prev_list.clear();
                    pending_dirty_at = None;
                    settle_rescan_at = Some(now + Duration::from_millis(260));
                }
                if WIN_EVENT_DIRTY.swap(false, Ordering::AcqRel) {
                    pending_dirty_at.get_or_insert(now + Duration::from_millis(150));
                }
                let win_dirty = pending_dirty_at.is_some_and(|due| now >= due);
                if win_dirty {
                    pending_dirty_at = None;
                }
                if force_refresh || win_dirty || now >= discover_at {
                    entries = enumerate_taskbar_entries();
                    auto_hide = is_auto_hide_enabled();
                    discover_at = now + Duration::from_millis(1200);
                }

                let geometry: Vec<_> = entries
                    .iter()
                    .filter_map(|&(h, primary)| {
                        let rect = rect_of(h)?;
                        Some((h, primary, rect, is_taskbar_onscreen(h, rect, auto_hide)))
                    })
                    .collect();
                let revealed = geometry.iter().any(|&(h, _, _, visible)| {
                    visible
                        && prev_list
                            .iter()
                            .find(|p| p.hwnd == h)
                            .is_none_or(|p| !p.visible)
                });
                if revealed {
                    settle_rescan_at = Some(now + Duration::from_millis(260));
                }
                let due_settle = settle_rescan_at.is_some_and(|t| now >= t);
                if due_settle {
                    settle_rescan_at = None;
                }

                let needs_geometry = geometry.iter().any(|&(h, primary, _, visible)| {
                    visible
                        && prev_list
                            .iter()
                            .find(|p| p.hwnd == h)
                            .is_none_or(|p| p.buttons.is_empty() && (primary || p.tray.is_none()))
                });
                let on_screen = geometry.iter().any(|&(_, _, _, visible)| visible);
                // On the first reveal there may be no safe cached placement. Query immediately
                // when the taskbar is visible, then retry once Explorer has finished settling.
                let run_uia = on_screen
                    && (due_settle
                        || (needs_geometry
                            && (revealed
                                || now.duration_since(last_uia) >= Duration::from_millis(260)))
                        || ((win_dirty
                            || now.duration_since(last_uia) >= Duration::from_millis(2400))
                            && settle_rescan_at.is_none()));
                let collect = |previous: &[TaskbarInfo], run_uia: bool| {
                    geometry
                        .iter()
                        .map(|&(h, primary, rect, visible)| {
                            let prev = previous.iter().find(|p| p.hwnd == h);
                            query_taskbar(
                                &uia,
                                true_cond.as_ref(),
                                h,
                                primary,
                                prev,
                                run_uia,
                                (rect, visible),
                            )
                        })
                        .collect::<Vec<_>>()
                };
                let publish = |previous: &mut Vec<TaskbarInfo>, list: Vec<TaskbarInfo>| {
                    let changed = previous.len() != list.len()
                        || previous.iter().zip(&list).any(|(old, new)| {
                            old.hwnd != new.hwnd || ((old.visible || new.visible) && old != new)
                        });
                    if changed {
                        if let Ok(mut shared) = out.lock() {
                            *shared = list.clone();
                        }
                        *previous = list;
                        let _ = PostMessageW(
                            HWND(agent as *mut _),
                            super::WM_APP_TASKBAR_LAYOUT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                };
                // Use cached positions before querying Explorer's accessibility tree.
                if auto_hide || !run_uia {
                    let cached = collect(&prev_list, false);
                    publish(&mut prev_list, cached);
                }
                if run_uia {
                    last_uia = now;
                    let refreshed = collect(&prev_list, true);
                    publish(&mut prev_list, refreshed);
                }
                let any_tb_visible = prev_list.iter().any(|tb| tb.visible);
                let wait_ms = if auto_hide && (any_tb_visible || pending_dirty_at.is_some()) {
                    60
                } else if auto_hide {
                    350
                } else if pending_dirty_at.is_some() || settle_rescan_at.is_some() {
                    150
                } else {
                    1200
                };
                wait_for_taskbar_events(wait_ms);
            }
        });
    shared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autohide_waits_until_the_taskbar_is_mostly_visible() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let horizontal = |top| RECT {
            left: 0,
            top,
            right: 1920,
            bottom: top + 48,
        };
        assert!(!taskbar_intersection_visible(
            horizontal(1078),
            monitor,
            true
        ));
        assert!(!taskbar_intersection_visible(
            horizontal(1050),
            monitor,
            true
        ));
        assert!(taskbar_intersection_visible(
            horizontal(1038),
            monitor,
            true
        ));

        let vertical = RECT {
            left: 1890,
            top: 0,
            right: 1938,
            bottom: 1080,
        };
        assert!(!taskbar_intersection_visible(vertical, monitor, true));
    }

    #[test]
    fn dock_uses_free_intervals_for_the_whole_group() {
        let rect = |left, right| RECT {
            left,
            top: 100,
            right,
            bottom: 148,
        };
        let mut tb = TaskbarInfo {
            hwnd: HWND::default(),
            primary: true,
            rect: rect(-1000, 0),
            tray: Some(rect(-100, 0)),
            dpi: 96,
            visible: true,
            buttons: vec![rect(-960, -900), rect(-520, -175)],
            tray_left: None,
        };
        for side in [Placement::TaskbarLeft, Placement::TaskbarRight] {
            for offset in [-40, 0, 160] {
                let slot = tb.slot(side, 340, offset).unwrap();
                assert!(slot.left >= -890 && slot.right <= -530);
                assert!(tb.slot(side, 380, offset).is_none());
            }
        }
        tb.buttons.clear();
        assert!(tb.slot(Placement::TaskbarRight, 120, 0).is_none());
    }

    #[test]
    fn centered_taskbar_free_slots_skip_icons_and_roundtrip_drag_position() {
        let rect = |left, right| RECT {
            left,
            top: 1032,
            right,
            bottom: 1080,
        };
        // 1920px taskbar @ 150% DPI (144) with centered Start+apps block [760..1160] and tray [1680..1920].
        // px(10) = 15, so usable bounds = [15 .. 1665], gaps around buttons = [15..745] and [1175..1665].
        let tb = TaskbarInfo {
            hwnd: HWND::default(),
            primary: true,
            rect: rect(0, 1920),
            tray: Some(rect(1680, 1920)),
            dpi: 144,
            visible: true,
            buttons: vec![rect(760, 1160)],
            tray_left: Some(1680),
        };
        let pill_w = 240;
        let ranges = tb.free_slots(pill_w);
        assert_eq!(ranges, vec![(15, 505), (1175, 1425)]);

        // Dragging inside the right gap stays inside [1175, 1425].
        let right_x = nearest_free_x(&ranges, 1300).unwrap();
        assert_eq!(right_x, 1300);
        let (p_right, off_right) = tb.placement_and_offset_for_x(pill_w, right_x);
        assert_eq!(p_right, Placement::TaskbarRight);
        let roundtrip_right = tb.slot(p_right, pill_w, off_right).unwrap();
        assert!((roundtrip_right.left - right_x).abs() <= 1);

        // Dragging into the middle of centered icons snaps cleanly to the nearest gap edge.
        assert_eq!(nearest_free_x(&ranges, 950).unwrap(), 1175);
        assert_eq!(nearest_free_x(&ranges, 700).unwrap(), 505);

        // Dragging into the left gap anchors to TaskbarLeft and round-trips cleanly.
        let left_x = nearest_free_x(&ranges, 120).unwrap();
        assert_eq!(left_x, 120);
        let (p_left, off_left) = tb.placement_and_offset_for_x(pill_w, left_x);
        assert_eq!(p_left, Placement::TaskbarLeft);
        let roundtrip_left = tb.slot(p_left, pill_w, off_left).unwrap();
        assert!((roundtrip_left.left - left_x).abs() <= 1);
    }

    #[test]
    fn win_event_filter_matches_taskbar_classes_and_events() {
        use windows::Win32::UI::WindowsAndMessaging::EVENT_OBJECT_NAMECHANGE;
        let to_u16 = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert!(is_taskbar_class_slice(&to_u16("Shell_TrayWnd")));
        assert!(is_taskbar_class_slice(&to_u16("Shell_SecondaryTrayWnd")));
        assert!(!is_taskbar_class_slice(&to_u16("CabinetWClass")));
        assert!(!is_taskbar_class_slice(&[]));

        assert!(is_taskbar_win_event(EVENT_OBJECT_CREATE));
        assert!(is_taskbar_win_event(EVENT_OBJECT_LOCATIONCHANGE));
        assert!(is_taskbar_win_event(EVENT_OBJECT_REORDER));
        assert!(!is_taskbar_win_event(EVENT_OBJECT_NAMECHANGE));
    }
}
