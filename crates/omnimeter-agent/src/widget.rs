//! Multi-monitor taskbar widget windows & floating click-through OSD overlay.

use super::{MAIN_HWND, WM_APP_WIDGET};
use omnimeter_core::config::MetricChip;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MapWindowPoints, MonitorFromPoint, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION,
    HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const EV_HOVER_ON: usize = 1;
pub const EV_HOVER_OFF: usize = 2;
pub const EV_DOUBLE_CLICK: usize = 3;
pub const EV_RIGHT_CLICK: usize = 4;
pub const EV_MOVED: usize = 5;
pub const EV_DESTROYED: usize = 6;
pub const EV_SINGLE_CLICK: usize = 7;
pub const EV_DPI_CHANGED: usize = 8;

const CLASS: PCWSTR = w!("OmniMeter.TaskbarBar");
const CLICK_TIMER: usize = 1;
static WAIT_DOUBLE_CLICK: AtomicBool = AtomicBool::new(true);

pub fn set_wait_double_click(wait: bool) {
    WAIT_DOUBLE_CLICK.store(wait, Ordering::Release);
}

thread_local! {
    static PENDING_CLICK: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    static TRACKING: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
    static DRAGGING_HWND: Cell<isize> = const { Cell::new(0) };
    static PRESSED: Cell<Option<(isize, POINT)>> = const { Cell::new(None) };
}

fn post(hwnd: HWND, ev: usize) {
    let main = HWND(MAIN_HWND.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(main, WM_APP_WIDGET, WPARAM(ev), LPARAM(hwnd.0 as isize));
    }
}

fn cancel_click(hwnd: HWND) -> bool {
    unsafe {
        let _ = KillTimer(hwnd, CLICK_TIMER);
    }
    PENDING_CLICK.with(|pending| pending.borrow_mut().remove(&(hwnd.0 as isize)))
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let key = hwnd.0 as isize;
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            if let Some((owner, start)) = PRESSED.get() {
                if owner == key && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 1 {
                    let mut cursor = POINT::default();
                    if GetCursorPos(&mut cursor).is_ok()
                        && (cursor.x.abs_diff(start.x) >= GetSystemMetrics(SM_CXDRAG).max(1) as u32
                            || cursor.y.abs_diff(start.y)
                                >= GetSystemMetrics(SM_CYDRAG).max(1) as u32)
                    {
                        PRESSED.set(None);
                        DRAGGING.set(true);
                        DRAGGING_HWND.set(key);
                        cancel_click(hwnd);
                        let mut before = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut before);
                        let _ = ReleaseCapture();
                        let coordinates =
                            (cursor.x as u16 as u32) | ((cursor.y as u16 as u32) << 16);
                        SendMessageW(
                            hwnd,
                            WM_NCLBUTTONDOWN,
                            WPARAM(HTCAPTION as usize),
                            LPARAM(coordinates as isize),
                        );
                        DRAGGING.set(false);
                        DRAGGING_HWND.set(0);
                        let mut after = RECT::default();
                        if GetWindowRect(hwnd, &mut after).is_ok()
                            && (after.left, after.top) != (before.left, before.top)
                        {
                            post(hwnd, EV_MOVED);
                        }
                        return LRESULT(0);
                    }
                }
            }
            if DRAGGING.get() || PRESSED.get().is_some() {
                return LRESULT(0);
            }
            let need_track = TRACKING.with(|s| s.borrow_mut().insert(key));
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                post(hwnd, EV_HOVER_ON);
            }
        }
        WM_MOUSELEAVE => {
            TRACKING.with(|s| {
                s.borrow_mut().remove(&key);
            });
            post(hwnd, EV_HOVER_OFF);
        }
        WM_LBUTTONDOWN => {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor).is_ok() {
                PRESSED.set(Some((key, cursor)));
                SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if PRESSED.get().is_some_and(|(owner, _)| owner == key) {
                PRESSED.set(None);
                let _ = ReleaseCapture();
                if WAIT_DOUBLE_CLICK.load(Ordering::Acquire)
                    && SetTimer(hwnd, CLICK_TIMER, GetDoubleClickTime(), None) != 0
                {
                    PENDING_CLICK.with(|pending| pending.borrow_mut().insert(key));
                } else {
                    post(hwnd, EV_SINGLE_CLICK);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            if !WAIT_DOUBLE_CLICK.load(Ordering::Acquire) {
                let mut cursor = POINT::default();
                if GetCursorPos(&mut cursor).is_ok() {
                    PRESSED.set(Some((key, cursor)));
                    SetCapture(hwnd);
                }
                return LRESULT(0);
            }
            PRESSED.set(None);
            cancel_click(hwnd);
            let _ = ReleaseCapture();
            post(hwnd, EV_DOUBLE_CLICK);
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            if lp.0 != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 1 {
                let suggested = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    (suggested.right - suggested.left).max(1),
                    (suggested.bottom - suggested.top).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            post(hwnd, EV_DPI_CHANGED);
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == CLICK_TIMER => {
            if cancel_click(hwnd) {
                post(hwnd, EV_SINGLE_CLICK);
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if PRESSED.get().is_some_and(|(owner, _)| owner == key) {
                PRESSED.set(None);
            }
        }
        WM_RBUTTONUP => post(hwnd, EV_RIGHT_CLICK),
        WM_DESTROY => {
            cancel_click(hwnd);
            if PRESSED.get().is_some_and(|(owner, _)| owner == key) {
                PRESSED.set(None);
            }
            TRACKING.with(|s| {
                s.borrow_mut().remove(&key);
            });
            post(hwnd, EV_DESTROYED);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub fn register_class() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

pub struct Widget {
    pub hwnd: HWND,
    pub floating: bool,
    pub parent: HWND,
    pub chip: Option<MetricChip>,
    pub hover: bool,
    pub hover_t: f32,
    rect: Option<RECT>,
    topmost: bool,
}

impl Widget {
    pub fn create(
        floating: bool,
        click_through: bool,
        topmost: bool,
        taskbar: Option<HWND>,
        chip: Option<MetricChip>,
    ) -> Option<Self> {
        Self::create_with_title(
            floating,
            click_through,
            topmost,
            taskbar,
            chip,
            windows::core::w!("OmniMeter Pill"),
        )
    }

    pub fn create_with_title(
        floating: bool,
        click_through: bool,
        topmost: bool,
        taskbar: Option<HWND>,
        chip: Option<MetricChip>,
        title: windows::core::PCWSTR,
    ) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if floating && click_through {
                ex |= WS_EX_TRANSPARENT;
            }
            if floating && topmost {
                ex |= WS_EX_TOPMOST;
            }
            let style = if floating { WS_POPUP } else { WS_CHILD };
            let hwnd = CreateWindowExW(
                ex,
                CLASS,
                title,
                style,
                0,
                0,
                1,
                1,
                if floating {
                    HWND::default()
                } else {
                    taskbar.unwrap_or_default()
                },
                None,
                hinst,
                None,
            )
            .ok()?;
            let mut parent = HWND::default();
            if floating {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);
            } else if let Some(tb) = taskbar {
                if GetAncestor(hwnd, GA_PARENT) != tb && SetParent(hwnd, tb).is_err() {
                    let _ = DestroyWindow(hwnd);
                    return None;
                }
                parent = tb;
            }
            Some(Self {
                hwnd,
                floating,
                parent,
                chip,
                hover: false,
                hover_t: 0.0,
                rect: None,
                topmost: floating && topmost,
            })
        }
    }

    pub fn is_dragging(&self) -> bool {
        DRAGGING_HWND.get() == self.hwnd.0 as isize
    }

    pub fn alive(&self) -> bool {
        unsafe {
            if !IsWindow(self.hwnd).as_bool() {
                return false;
            }
            self.floating || GetAncestor(self.hwnd, GA_PARENT) == self.parent
        }
    }

    pub fn screen_rect(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        r
    }

    pub fn place_docked(&mut self, r: RECT) {
        if self.rect == Some(r) {
            unsafe {
                if GetWindow(self.parent, GW_CHILD).ok() != Some(self.hwnd) {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut p = [POINT {
            x: r.left,
            y: r.top,
        }];
        unsafe { MapWindowPoints(None, self.parent, &mut p) };
        if unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                p[0].x,
                p[0].y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .is_ok()
        {
            self.rect = Some(r);
        }
    }

    /// Ensures a newly created floating widget lands on its target monitor's DPI before its first draw/present.
    pub fn preposition_for_dpi(&self, x: i32, y: i32) {
        if !self.floating || self.rect.is_some() || self.is_dragging() {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn place_floating(&mut self, x: i32, y: i32, w: i32, h: i32, topmost: bool, show: bool) {
        self.place_floating_with_bounds(None, [x, y, w, h], topmost, show);
    }

    pub fn place_floating_in(&mut self, area: RECT, rect: [i32; 4], topmost: bool, show: bool) {
        self.place_floating_with_bounds(Some(area), rect, topmost, show);
    }

    fn place_floating_with_bounds(
        &mut self,
        explicit_area: Option<RECT>,
        [x, y, w, h]: [i32; 4],
        topmost: bool,
        show: bool,
    ) {
        if self.is_dragging() {
            return;
        }
        let (x, y) = match explicit_area {
            Some(area) => Self::clamp_rect_to_work(x, y, w, h, area),
            None => Self::clamp_to_work_area(x, y, w, h),
        };
        let r = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let vis_now = unsafe { IsWindowVisible(self.hwnd).as_bool() };
        // Explorer and other window managers can change the native stacking state.
        let native_topmost =
            unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
        let stacking_changed =
            native_topmost != topmost || self.topmost != topmost || (show && !vis_now);
        if self.rect == Some(r) && !stacking_changed && vis_now == show {
            return;
        }
        let mut flags = SWP_NOACTIVATE;
        if show {
            flags |= SWP_SHOWWINDOW;
        }
        if !stacking_changed {
            flags |= SWP_NOZORDER;
        }
        let z_order = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        if unsafe { SetWindowPos(self.hwnd, z_order, x, y, w, h, flags) }.is_ok() {
            self.rect = Some(r);
            self.topmost = topmost;
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() != visible {
                let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    /// Returns a sensible bottom-right primary work-area anchor when `floating_pos` is unset.
    pub fn default_floating_origin(w: i32, h: i32) -> (i32, i32) {
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(mon, &mut mi).as_bool()
        };
        if !ok {
            return (80, 80);
        }
        let work = mi.rcWork;
        (
            (work.right - w - 16).max(work.left),
            (work.bottom - h - 16).max(work.top),
        )
    }

    /// Returns the work area (`rcWork`) of the monitor closest to `(x, y)`.
    pub fn work_area_for(x: i32, y: i32, w: i32, h: i32) -> Option<RECT> {
        let pt = POINT {
            x: x + w / 2,
            y: y + h / 2,
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(mon, &mut mi).as_bool()
        };
        ok.then_some(mi.rcWork)
    }

    /// Temporarily drops a topmost floating widget below popup menus while keeping it visible.
    pub fn suspend_topmost(&mut self) {
        if !self.floating || !self.topmost {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        self.topmost = false;
    }

    /// Re-asserts topmost Z-order (for example above borderless fullscreen windows).
    pub fn reassert_topmost(&self) {
        if !self.topmost || !self.floating {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Clamps floating coordinates cleanly inside the nearest connected monitor's work area (`rcWork`)
    /// so monitor disconnects or resolution switches never strand the pill off-screen.
    fn clamp_to_work_area(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
        let pt = POINT {
            x: x + w / 2,
            y: y + h / 2,
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(mon, &mut mi).as_bool()
        };
        if !ok {
            return (x, y);
        }
        Self::clamp_rect_to_work(x, y, w, h, mi.rcWork)
    }

    fn clamp_rect_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
        let cx = x.clamp(work.left, (work.right - w).max(work.left));
        let cy = y.clamp(work.top, (work.bottom - h).max(work.top));
        (cx, cy)
    }

    pub fn present(&self, dc: HDC, w: i32, h: i32) -> windows::core::Result<()> {
        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                None,
                Some(&size),
                dc,
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_floating_coords_inside_work_area() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        assert_eq!(
            Widget::clamp_rect_to_work(2500, 1200, 140, 32, work),
            (1780, 1000)
        );
        assert_eq!(Widget::clamp_rect_to_work(-200, -50, 140, 32, work), (0, 0));
    }
}
