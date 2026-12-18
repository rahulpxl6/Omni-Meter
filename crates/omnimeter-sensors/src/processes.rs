//! Lightweight full-system Windows Process & Service collector + lifecycle controls.
//!
//! Uses a single reusable `NtQuerySystemInformation(SystemProcessInformation)` buffer
//! to sample all running processes (PID, PPID, threads, Working Set RAM, Private Bytes,
//! CPU% delta) with zero per-process handle churn on steady refreshes, plus `EnumServicesStatusExW`
//! for live Windows services.

use omnimeter_ipc::shm::LiveApp;
use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::sync::OnceLock;
use std::time::Instant;
use windows::core::{s, w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, NTSTATUS, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, ControlService, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW,
    QueryServiceConfigW, QueryServiceStatus, StartServiceW, ENUM_SERVICE_STATUS_PROCESSW,
    QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE,
    SERVICE_CONTROL_STOP, SERVICE_PAUSED, SERVICE_PAUSE_PENDING, SERVICE_QUERY_CONFIG,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING, SERVICE_STATE_ALL,
    SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_WIN32,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_SHOWNORMAL};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn os_page_size() -> u64 {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    static SIZE: OnceLock<u64> = OnceLock::new();
    *SIZE.get_or_init(|| {
        let mut pi = PERFORMANCE_INFORMATION {
            cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        if unsafe { GetPerformanceInfo(&mut pi, pi.cb) }.is_ok() && pi.PageSize > 0 {
            pi.PageSize as u64
        } else {
            4096
        }
    })
}

const SYSTEM_PROCESS_INFORMATION: u32 = 5;

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[repr(C)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

type NtQuerySystemInfoFn =
    unsafe extern "system" fn(u32, *mut core::ffi::c_void, u32, *mut u32) -> NTSTATUS;

fn nt_query_system_info() -> Option<NtQuerySystemInfoFn> {
    static FN: OnceLock<Option<NtQuerySystemInfoFn>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        let lib = LoadLibraryExW(w!("ntdll.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let p = GetProcAddress(lib, s!("NtQuerySystemInformation"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            NtQuerySystemInfoFn,
        >(p))
    })
}

fn logical_cpu_count() -> f64 {
    crate::cpu::logical_processor_count().max(1) as f64
}

#[derive(Clone, Debug, Default)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub path: String,
    pub threads: u32,
    pub ram_bytes: u64,
    pub private_bytes: u64,
    pub pagefile_bytes: u64,
    pub hard_faults_per_sec: f32,
    pub cpu_pct: f32,
    pub down_bps: f32,
    pub up_bps: f32,
    pub disk_read_bps: f32,
    pub disk_write_bps: f32,
    pub est_battery_mw: f32,
}

#[derive(Clone, Debug, Default)]
pub struct ProcessIoDelta {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub ram_bytes: u64,
    pub pagefile_bytes: u64,
    pub hard_faults_per_sec: f32,
    pub cpu_pct: f32,
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub read_bps: f32,
    pub write_bps: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    Running,
    Stopped,
    Paused,
    Pending,
    Unknown,
}

impl ServiceState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Stopped => "Stopped",
            Self::Paused => "Paused",
            Self::Pending => "Pending",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ServiceEntry {
    pub name: String,
    pub display_name: String,
    pub pid: u32,
    pub state: ServiceState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
}

fn query_process_buffer(buf: &mut Vec<u64>) -> bool {
    let Some(nt_query) = nt_query_system_info() else {
        return false;
    };
    let mut needed = 0u32;
    for _ in 0..4 {
        let byte_len = buf.len() * std::mem::size_of::<u64>();
        let status = unsafe {
            nt_query(
                SYSTEM_PROCESS_INFORMATION,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                byte_len as u32,
                &mut needed,
            )
        };
        if status.0 >= 0 {
            return true;
        }
        let next_bytes = (needed as usize).max(byte_len * 2).saturating_add(65_536);
        buf.resize(next_bytes.div_ceil(std::mem::size_of::<u64>()), 0);
    }
    false
}

fn read_process_image_name(
    pid: u32,
    image: &UnicodeString,
    buf_start: usize,
    buf_end: usize,
) -> String {
    if pid == 4 {
        return "System".to_string();
    }
    let blen = image.length as usize;
    let bptr = image.buffer as usize;
    if blen >= 2
        && !image.buffer.is_null()
        && bptr.is_multiple_of(std::mem::align_of::<u16>())
        && bptr >= buf_start
        && bptr.checked_add(blen).is_some_and(|end| end <= buf_end)
    {
        let slice = unsafe { std::slice::from_raw_parts(image.buffer, blen / 2) };
        String::from_utf16_lossy(slice)
    } else {
        format!("pid-{pid}")
    }
}

fn next_proc_offset(offset: usize, next_entry_offset: u32, proc_align: usize) -> Option<usize> {
    let step = usize::try_from(next_entry_offset).ok()?;
    if step == 0 || !step.is_multiple_of(proc_align) {
        return None;
    }
    offset.checked_add(step)
}

/// Stateful, low-memory process sampler that reuses a scratch buffer and prunes dead PIDs.
pub struct ProcessMonitor {
    buf: Vec<u64>,
    prev_ticks: HashMap<(u32, i64), (i64, u64, u64, u32)>,
    prev_at: Option<Instant>,
    path_cache: HashMap<(u32, i64), String>,
    cpus: f64,
}

impl Default for ProcessMonitor {
    fn default() -> Self {
        Self {
            buf: vec![0u64; (256 * 1024) / std::mem::size_of::<u64>()],
            prev_ticks: HashMap::with_capacity(256),
            prev_at: None,
            path_cache: HashMap::with_capacity(256),
            cpus: logical_cpu_count(),
        }
    }
}

impl ProcessMonitor {
    pub fn sample(&mut self, etw_apps: &[LiveApp]) -> Vec<ProcessEntry> {
        if !query_process_buffer(&mut self.buf) {
            return Vec::new();
        }
        let byte_len = self.buf.len() * std::mem::size_of::<u64>();
        let buf_start = self.buf.as_ptr() as usize;
        let buf_end = buf_start + byte_len;

        // Index ETW apps by PID once per snapshot for O(1) network telemetry merge.
        let mut net_by_pid: HashMap<u32, &LiveApp> = HashMap::with_capacity(etw_apps.len());
        for a in etw_apps {
            if a.pid > 0 {
                net_by_pid.insert(a.pid, a);
            }
        }

        let now = Instant::now();
        let wall_secs = self
            .prev_at
            .map(|t| now.saturating_duration_since(t).as_secs_f64())
            .filter(|v| *v > 0.05);
        let elapsed_ticks = wall_secs
            .map(|s| s * 10_000_000.0 * self.cpus)
            .filter(|v| *v > 1_000.0);

        let mut alive = HashSet::with_capacity(256);
        let mut next_ticks = HashMap::with_capacity(256);
        let mut out = Vec::with_capacity(256);
        let mut offset = 0usize;

        let proc_align = std::mem::align_of::<SystemProcessInformation>();
        while offset + std::mem::size_of::<SystemProcessInformation>() <= byte_len {
            let entry = unsafe {
                &*((self.buf.as_ptr() as *const u8).add(offset) as *const SystemProcessInformation)
            };
            let pid = entry.unique_process_id as u32;

            if pid > 0 {
                let identity = (pid, entry.create_time);
                alive.insert(identity);
                let total_ticks = entry.kernel_time.saturating_add(entry.user_time);
                let read_tot = entry.read_transfer_count.max(0) as u64;
                let write_tot = entry.write_transfer_count.max(0) as u64;
                let hf = entry.hard_fault_count;
                next_ticks.insert(identity, (total_ticks, read_tot, write_tot, hf));

                let (cpu_pct, disk_read_bps, disk_write_bps, hard_faults_per_sec) =
                    match (elapsed_ticks, wall_secs, self.prev_ticks.get(&identity)) {
                        (Some(denom), Some(secs), Some(&(prev_t, prev_r, prev_w, prev_hf))) => {
                            let d = total_ticks.saturating_sub(prev_t) as f64;
                            let dr = read_tot.saturating_sub(prev_r) as f64 / secs;
                            let dw = write_tot.saturating_sub(prev_w) as f64 / secs;
                            let dhf = hf.wrapping_sub(prev_hf) as f64 / secs;
                            (
                                ((d / denom) * 100.0).clamp(0.0, 100.0) as f32,
                                dr as f32,
                                dw as f32,
                                dhf as f32,
                            )
                        }
                        _ => (0.0, 0.0, 0.0, 0.0),
                    };

                let raw_name = read_process_image_name(pid, &entry.image_name, buf_start, buf_end);

                let etw = net_by_pid.get(&pid).copied();
                let path = if let Some(a) = etw.filter(|a| !a.key.is_empty()) {
                    let cached = self
                        .path_cache
                        .entry(identity)
                        .or_insert_with(|| a.key.clone());
                    cached.clone()
                } else if let Some(cached) =
                    self.path_cache.get(&identity).filter(|s| !s.is_empty())
                {
                    cached.clone()
                } else {
                    let p = query_exe_path(pid).unwrap_or_default();
                    if !p.is_empty() {
                        self.path_cache.insert(identity, p.clone());
                    }
                    p
                };

                let ram_bytes = if entry.working_set_private_size > 0 {
                    entry.working_set_private_size as u64
                } else {
                    entry.working_set_size as u64
                };

                out.push(ProcessEntry {
                    pid,
                    parent_pid: entry.inherited_from_unique_process_id as u32,
                    name: raw_name,
                    path,
                    threads: entry.number_of_threads,
                    ram_bytes,
                    private_bytes: (entry.private_page_count as u64).saturating_mul(os_page_size()),
                    pagefile_bytes: entry.pagefile_usage as u64,
                    hard_faults_per_sec,
                    cpu_pct,
                    down_bps: etw.map_or(0.0, |a| a.down_bps),
                    up_bps: etw.map_or(0.0, |a| a.up_bps),
                    disk_read_bps,
                    disk_write_bps,
                    est_battery_mw: etw.map_or(0.0, |a| a.est_battery_mw),
                });
            }

            let Some(next) = next_proc_offset(offset, entry.next_entry_offset, proc_align) else {
                break;
            };
            offset = next;
        }

        // Prune dead PIDs so long-running Studio instances retain flat memory usage.
        self.path_cache.retain(|pid, _| alive.contains(pid));
        self.prev_ticks = next_ticks;
        self.prev_at = Some(now);
        out
    }
}

/// Lightweight per-process disk I/O & hard-fault delta tracker for Agent SHM & 1-minute SQLite history.
pub struct ProcessIoSampler {
    buf: Vec<u64>,
    prev_io: HashMap<(u32, i64), (u64, u64)>,
    prev_ticks: HashMap<(u32, i64), i64>,
    prev_faults: HashMap<(u32, i64), u32>,
    prev_at: Option<Instant>,
    path_cache: HashMap<(u32, i64), String>,
}

impl Default for ProcessIoSampler {
    fn default() -> Self {
        Self {
            buf: vec![0u64; (256 * 1024) / std::mem::size_of::<u64>()],
            prev_io: HashMap::with_capacity(256),
            prev_ticks: HashMap::with_capacity(256),
            prev_faults: HashMap::with_capacity(256),
            prev_at: None,
            path_cache: HashMap::with_capacity(256),
        }
    }
}

impl ProcessIoSampler {
    pub fn sample_deltas(&mut self) -> Vec<ProcessIoDelta> {
        if !query_process_buffer(&mut self.buf) {
            return Vec::new();
        }
        let byte_len = self.buf.len() * std::mem::size_of::<u64>();
        let buf_start = self.buf.as_ptr() as usize;
        let buf_end = buf_start + byte_len;
        let now = Instant::now();
        let wall_secs = self
            .prev_at
            .map(|t| now.saturating_duration_since(t).as_secs_f64())
            .filter(|v| *v > 0.05);
        let cores = logical_cpu_count();
        let mut alive = HashSet::with_capacity(256);
        let mut next_io = HashMap::with_capacity(256);
        let mut next_ticks = HashMap::with_capacity(256);
        let mut next_faults = HashMap::with_capacity(256);
        let mut out = Vec::new();
        let mut offset = 0usize;

        let proc_align = std::mem::align_of::<SystemProcessInformation>();
        while offset + std::mem::size_of::<SystemProcessInformation>() <= byte_len {
            let entry = unsafe {
                &*((self.buf.as_ptr() as *const u8).add(offset) as *const SystemProcessInformation)
            };
            let pid = entry.unique_process_id as u32;
            if pid > 0 {
                let identity = (pid, entry.create_time);
                alive.insert(identity);
                let read_tot = entry.read_transfer_count.max(0) as u64;
                let write_tot = entry.write_transfer_count.max(0) as u64;
                let ticks = entry.user_time.saturating_add(entry.kernel_time);
                let hf = entry.hard_fault_count;
                next_io.insert(identity, (read_tot, write_tot));
                next_ticks.insert(identity, ticks);
                next_faults.insert(identity, hf);

                if let Some(secs) = wall_secs {
                    let (dr, dw) =
                        self.prev_io
                            .get(&identity)
                            .map_or((0, 0), |&(prev_r, prev_w)| {
                                (
                                    read_tot.saturating_sub(prev_r),
                                    write_tot.saturating_sub(prev_w),
                                )
                            });
                    let cpu_pct = self.prev_ticks.get(&identity).map_or(0.0, |&prev_t| {
                        let d_ticks = (ticks - prev_t).max(0) as f64;
                        ((d_ticks / 10_000_000.0) / (secs * cores) * 100.0).clamp(0.0, 100.0) as f32
                    });
                    let d_hf = self
                        .prev_faults
                        .get(&identity)
                        .map_or(0, |&prev_hf| hf.wrapping_sub(prev_hf));
                    if dr > 0 || dw > 0 || cpu_pct >= 0.5 || d_hf > 0 {
                        let name =
                            read_process_image_name(pid, &entry.image_name, buf_start, buf_end);
                        let path = if let Some(cached) =
                            self.path_cache.get(&identity).filter(|s| !s.is_empty())
                        {
                            cached.clone()
                        } else {
                            let p = query_exe_path(pid).unwrap_or_default();
                            if !p.is_empty() {
                                self.path_cache.insert(identity, p.clone());
                            }
                            p
                        };
                        let ram_bytes = if entry.working_set_private_size > 0 {
                            entry.working_set_private_size as u64
                        } else {
                            entry.working_set_size as u64
                        };
                        out.push(ProcessIoDelta {
                            pid,
                            name,
                            path,
                            ram_bytes,
                            pagefile_bytes: entry.pagefile_usage as u64,
                            hard_faults_per_sec: (d_hf as f64 / secs) as f32,
                            cpu_pct,
                            read_bytes: dr,
                            write_bytes: dw,
                            read_bps: (dr as f64 / secs) as f32,
                            write_bps: (dw as f64 / secs) as f32,
                        });
                    }
                }
            }
            let Some(next) = next_proc_offset(offset, entry.next_entry_offset, proc_align) else {
                break;
            };
            offset = next;
        }

        self.path_cache.retain(|pid, _| alive.contains(pid));
        self.prev_io = next_io;
        self.prev_ticks = next_ticks;
        self.prev_faults = next_faults;
        self.prev_at = Some(now);
        out
    }
}

fn query_exe_path(pid: u32) -> Option<String> {
    if pid <= 4 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                .is_ok();
        let _ = CloseHandle(h);
        (ok && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn system_exe(name: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\{name}")
}

fn is_process_alive(pid: u32) -> bool {
    if pid <= 4 {
        return true;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        ok && code == 259 // STILL_ACTIVE
    }
}

fn run_elevated(exe: &str, args: &str) -> Result<u32, String> {
    let f = HSTRING::from(exe);
    let p = HSTRING::from(args);
    unsafe {
        let fg = GetForegroundWindow();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            hwnd: fg,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(f.as_ptr()),
            lpParameters: PCWSTR(p.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info)
            .map_err(|_| "Administrator UAC approval was declined or cancelled".to_string())?;
        let mut code = 0u32;
        if !info.hProcess.is_invalid() {
            let wait =
                windows::Win32::System::Threading::WaitForSingleObject(info.hProcess, 30_000);
            let got_code = GetExitCodeProcess(info.hProcess, &mut code).is_ok();
            let _ = CloseHandle(info.hProcess);
            if wait != WAIT_OBJECT_0 || !got_code {
                return Err("Elevated action timed out or failed before completion".into());
            }
        }
        Ok(code)
    }
}

/// Terminates a running Windows process (or its process tree when `tree = true`).
/// Tries direct Win32 termination -> non-elevated `taskkill` -> UAC-elevated `taskkill`.
pub fn terminate_process(pid: u32, tree: bool) -> Result<String, String> {
    if pid <= 4 {
        return Err("Refusing to terminate core Windows kernel process".into());
    }
    if pid == std::process::id() {
        return Err("Refusing to terminate OmniMeter Studio itself".into());
    }
    if !is_process_alive(pid) {
        return Ok(format!("Process PID {pid} already exited"));
    }

    if !tree {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let res = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
                if res.is_ok() {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    if !is_process_alive(pid) {
                        return Ok(format!("Ended process PID {pid}"));
                    }
                }
            }
        }
    }

    let taskkill = system_exe("taskkill.exe");
    let pid_s = pid.to_string();
    let args: Vec<&str> = if tree {
        vec!["/F", "/T", "/PID", &pid_s]
    } else {
        vec!["/F", "/PID", &pid_s]
    };
    if let Ok(out) = std::process::Command::new(&taskkill)
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() || !is_process_alive(pid) {
            return Ok(format!(
                "Ended process{} PID {pid}",
                if tree { " tree" } else { "" }
            ));
        }
    }

    let param = if tree {
        format!("/F /T /PID {pid}")
    } else {
        format!("/F /PID {pid}")
    };
    let code = run_elevated(&taskkill, &param)?;
    std::thread::sleep(std::time::Duration::from_millis(80));
    if code == 0 || !is_process_alive(pid) {
        Ok(format!(
            "Ended process{} PID {pid}",
            if tree { " tree" } else { "" }
        ))
    } else {
        Err(format!(
            "Windows denied termination of PID {pid} (protected/PPL process, code {code})"
        ))
    }
}

/// Ends ALL running instances matching `exe_name` (entire application + child trees).
pub fn terminate_all_by_name(exe_name: &str) -> Result<String, String> {
    let self_pid = std::process::id();
    let target = exe_name.trim().to_ascii_lowercase();
    if target.is_empty()
        || target == "system"
        || target == "registry"
        || target == "smss.exe"
        || target == "csrss.exe"
    {
        return Err("Refusing to terminate protected Windows core component".into());
    }

    let mut mon = ProcessMonitor::default();
    let procs = mon.sample(&[]);
    let matching: Vec<u32> = procs
        .iter()
        .filter(|p| p.pid > 4 && p.pid != self_pid && p.name.to_ascii_lowercase() == target)
        .map(|p| p.pid)
        .collect();
    if matching.is_empty() {
        return Ok(format!("No running instances of {exe_name}"));
    }

    // First pass: direct non-elevated termination on user-accessible PIDs.
    let mut killed = 0usize;
    for &pid in &matching {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let ok = TerminateProcess(h, 1).is_ok();
                let _ = CloseHandle(h);
                if ok {
                    killed += 1;
                }
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(80));

    let survivors: Vec<u32> = matching
        .iter()
        .copied()
        .filter(|&p| is_process_alive(p))
        .collect();
    if survivors.is_empty() {
        return Ok(format!(
            "Ended entire {exe_name} ({} process{})",
            killed.max(matching.len()),
            if matching.len() == 1 { "" } else { "es" }
        ));
    }

    // Second pass: non-elevated taskkill /IM
    let taskkill = system_exe("taskkill.exe");
    let _ = std::process::Command::new(&taskkill)
        .args(["/F", "/T", "/IM", exe_name])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(90));

    let still_alive: Vec<u32> = survivors
        .into_iter()
        .filter(|&p| is_process_alive(p))
        .collect();
    if still_alive.is_empty() {
        return Ok(format!(
            "Ended entire {exe_name} ({} process{})",
            matching.len(),
            if matching.len() == 1 { "" } else { "es" }
        ));
    }

    // Third pass: single UAC prompt for remaining elevated / WindowsApps processes.
    let quoted = format!("\"{}\"", exe_name.replace('"', ""));
    let code = run_elevated(&taskkill, &format!("/F /T /IM {quoted}"))?;
    std::thread::sleep(std::time::Duration::from_millis(120));
    let remaining: Vec<u32> = still_alive
        .into_iter()
        .filter(|&p| is_process_alive(p))
        .collect();
    if remaining.is_empty() || code == 0 {
        Ok(format!(
            "Ended entire {exe_name} ({} process{})",
            matching.len(),
            if matching.len() == 1 { "" } else { "es" }
        ))
    } else {
        Err(format!(
            "{} process(es) of {exe_name} are Windows-protected (code {code})",
            remaining.len()
        ))
    }
}

/// Lists all installed Win32 Windows services cleanly in a single SCM call.
pub fn list_services() -> Vec<ServiceEntry> {
    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else {
            return Vec::new();
        };
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut resume = 0u32;
        let _ = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut needed,
            &mut count,
            Some(&mut resume),
            None,
        );
        if needed == 0 {
            let _ = CloseServiceHandle(scm);
            return Vec::new();
        }
        let mut buf = vec![0u8; needed as usize];
        resume = 0;
        let ok = EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            Some(&mut buf),
            &mut needed,
            &mut count,
            Some(&mut resume),
            None,
        );
        let _ = CloseServiceHandle(scm);
        if let Err(e) = ok {
            if e.code() != ERROR_MORE_DATA.to_hresult() || count == 0 {
                return Vec::new();
            }
        }
        let ptr = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
        let entries = std::slice::from_raw_parts(ptr, count as usize);
        let mut out = Vec::with_capacity(entries.len());
        for s in entries {
            let name = s.lpServiceName.to_string().unwrap_or_default();
            let display_name = s.lpDisplayName.to_string().unwrap_or_else(|_| name.clone());
            let state = match s.ServiceStatusProcess.dwCurrentState {
                SERVICE_RUNNING => ServiceState::Running,
                SERVICE_STOPPED => ServiceState::Stopped,
                SERVICE_PAUSED => ServiceState::Paused,
                SERVICE_START_PENDING | SERVICE_STOP_PENDING | SERVICE_PAUSE_PENDING => {
                    ServiceState::Pending
                }
                _ => ServiceState::Unknown,
            };
            out.push(ServiceEntry {
                name,
                display_name,
                pid: s.ServiceStatusProcess.dwProcessId,
                state,
            });
        }
        out.sort_by(|a, b| {
            (b.state == ServiceState::Running)
                .cmp(&(a.state == ServiceState::Running))
                .then_with(|| {
                    a.display_name
                        .to_lowercase()
                        .cmp(&b.display_name.to_lowercase())
                })
        });
        out
    }
}

/// Queries the executable binary path for a single Windows service on demand.
pub fn query_service_binary(service_name: &str) -> Option<String> {
    unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
        let wname = HSTRING::from(service_name);
        let Ok(svc) = OpenServiceW(scm, &wname, SERVICE_QUERY_CONFIG) else {
            let _ = CloseServiceHandle(scm);
            return None;
        };
        let mut needed = 0u32;
        let _ = QueryServiceConfigW(svc, None, 0, &mut needed);
        let res = if needed > 0 {
            let mut buf = vec![0u8; needed as usize];
            let cfg_ptr = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
            if QueryServiceConfigW(svc, Some(cfg_ptr), needed, &mut needed).is_ok() {
                (*cfg_ptr).lpBinaryPathName.to_string().ok()
            } else {
                None
            }
        } else {
            None
        };
        let _ = CloseServiceHandle(svc);
        let _ = CloseServiceHandle(scm);
        res
    }
}

/// Starts, stops, or restarts a Windows service (elevating via UAC if access denied).
pub fn control_service(name: &str, action: ServiceAction) -> Result<String, String> {
    let direct_ok = unsafe {
        let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT);
        if let Ok(scm) = scm {
            let wname = HSTRING::from(name);
            let access = match action {
                ServiceAction::Start => SERVICE_START | SERVICE_QUERY_STATUS,
                ServiceAction::Stop => SERVICE_STOP | SERVICE_QUERY_STATUS,
                ServiceAction::Restart => SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS,
            };
            let ok = if let Ok(svc) = OpenServiceW(scm, &wname, access) {
                let res = match action {
                    ServiceAction::Start => StartServiceW(svc, None).is_ok(),
                    ServiceAction::Stop => {
                        let mut st = SERVICE_STATUS::default();
                        ControlService(svc, SERVICE_CONTROL_STOP, &mut st).is_ok()
                    }
                    ServiceAction::Restart => {
                        let mut st = SERVICE_STATUS::default();
                        let _ = ControlService(svc, SERVICE_CONTROL_STOP, &mut st);
                        for _ in 0..20 {
                            let mut cur = SERVICE_STATUS::default();
                            if QueryServiceStatus(svc, &mut cur).is_ok()
                                && cur.dwCurrentState == SERVICE_STOPPED
                            {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(150));
                        }
                        StartServiceW(svc, None).is_ok()
                    }
                };
                let _ = CloseServiceHandle(svc);
                res
            } else {
                false
            };
            let _ = CloseServiceHandle(scm);
            ok
        } else {
            false
        }
    };

    if direct_ok {
        return Ok(format!("{action:?} succeeded for {name}"));
    }

    let query_service_state =
        || -> Option<windows::Win32::System::Services::SERVICE_STATUS_CURRENT_STATE> {
            unsafe {
                let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
                let wname = HSTRING::from(name);
                let state = OpenServiceW(scm, &wname, SERVICE_QUERY_STATUS)
                    .ok()
                    .and_then(|svc| {
                        let mut st = SERVICE_STATUS::default();
                        let ok = QueryServiceStatus(svc, &mut st).is_ok();
                        let _ = CloseServiceHandle(svc);
                        ok.then_some(st.dwCurrentState)
                    });
                let _ = CloseServiceHandle(scm);
                state
            }
        };

    let quoted = format!("\"{}\"", name.replace('"', ""));
    let res = match action {
        ServiceAction::Start => run_elevated(&system_exe("net.exe"), &format!("start {quoted}")),
        ServiceAction::Stop => run_elevated(&system_exe("net.exe"), &format!("stop {quoted}")),
        ServiceAction::Restart => {
            let ps_name = name.replace(['"', '`', '$', '\0'], "").replace('\'', "''");
            let script = format!("Restart-Service -Name '{ps_name}' -Force -ErrorAction Stop");
            let encoded = encode_powershell_command(&script);
            run_elevated(
                &system_exe(r"WindowsPowerShell\v1.0\powershell.exe"),
                &format!(
                    "-NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {encoded}"
                ),
            )
        }
    };
    let reached_target = |state| match action {
        ServiceAction::Start | ServiceAction::Restart => state == SERVICE_RUNNING,
        ServiceAction::Stop => state == SERVICE_STOPPED,
    };
    match res {
        Ok(0) => Ok(format!("{action:?} completed for {name}")),
        Ok(code) => {
            if query_service_state().is_some_and(reached_target) {
                Ok(format!("{action:?} verified active for {name}"))
            } else {
                Err(format!(
                    "Service {action:?} for {name} exited with code {code}"
                ))
            }
        }
        Err(err) => {
            if let Some(st) = query_service_state() {
                if reached_target(st) {
                    return Ok(format!("{action:?} verified active for {name}"));
                }
                if matches!(st, SERVICE_START_PENDING | SERVICE_STOP_PENDING) {
                    return Err(format!(
                        "{err} (service {name} is still transitioning state)"
                    ));
                }
            }
            Err(err)
        }
    }
}

/// Reveals an executable or file inside Windows Explorer.
pub fn open_file_location(path: &str) {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return;
    }
    let clean = if std::path::Path::new(trimmed).exists() {
        trimmed
    } else if let Some(ix) = trimmed.to_ascii_lowercase().find(".exe") {
        trimmed[..ix + 4].trim()
    } else {
        trimmed
    };
    let _ = std::process::Command::new("explorer.exe")
        .arg(format!("/select,{clean}"))
        .spawn();
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub scope: &'static str,
    pub enabled: bool,
    pub reg_path: String,
}

fn is_startup_approved_enabled(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    name: &str,
) -> bool {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ,
    };
    unsafe {
        let mut h = HKEY::default();
        let sub = HSTRING::from(subkey);
        if RegOpenKeyExW(root, &sub, 0, KEY_READ, &mut h).is_err() {
            return true;
        }
        let val_name = HSTRING::from(name);
        let mut data = [0u8; 32];
        let mut len = data.len() as u32;
        let ok = RegQueryValueExW(
            h,
            &val_name,
            None,
            None,
            Some(data.as_mut_ptr()),
            Some(&mut len),
        )
        .is_ok();
        let _ = RegCloseKey(h);
        if ok && len >= 1 {
            matches!(data[0], 0x02 | 0x06 | 0x00)
        } else {
            true
        }
    }
}

fn encode_powershell_command(script: &str) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        let v = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[(v >> 18) & 0x3F] as char);
        out.push(B64[(v >> 12) & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            B64[(v >> 6) & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[v & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

fn read_run_registry_scope(
    root: windows::Win32::System::Registry::HKEY,
    run_key: &str,
    approved_key: &str,
    scope: &'static str,
    out: &mut Vec<StartupEntry>,
) {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, KEY_READ,
    };
    unsafe {
        let mut h = HKEY::default();
        let sub = HSTRING::from(run_key);
        if RegOpenKeyExW(root, &sub, 0, KEY_READ, &mut h).is_err() {
            return;
        }
        let mut index = 0u32;
        let mut name_buf = vec![0u16; 512];
        let mut data_buf = vec![0u8; 4096];
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut val_type = 0u32;
            let mut data_len = data_buf.len() as u32;
            let err = RegEnumValueW(
                h,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut val_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            );
            if err == ERROR_MORE_DATA && data_buf.len() < 65_536 {
                let next_cap = ((data_len as usize).max(data_buf.len() * 2)).min(65_536);
                if next_cap > data_buf.len() {
                    data_buf.resize(next_cap, 0);
                    continue;
                }
            }
            if err.is_err() {
                if err == ERROR_MORE_DATA {
                    index += 1;
                    continue;
                }
                break;
            }
            index += 1;
            if !matches!(val_type, 1 | 2) {
                continue;
            }
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let wide_len = (data_len as usize) / 2;
            let (pairs, _) = data_buf[..wide_len * 2].as_chunks::<2>();
            let words: Vec<u16> = pairs
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&w| w != 0)
                .collect();
            let command = String::from_utf16_lossy(&words);
            let enabled = is_startup_approved_enabled(root, approved_key, &name);
            out.push(StartupEntry {
                name,
                command,
                scope,
                enabled,
                reg_path: approved_key.to_string(),
            });
        }
        let _ = RegCloseKey(h);
    }
}

pub fn list_startup_items() -> Vec<StartupEntry> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut out = Vec::new();
    read_run_registry_scope(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        "Current User",
        &mut out,
    );
    read_run_registry_scope(
        HKEY_LOCAL_MACHINE,
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        "Local Machine",
        &mut out,
    );
    read_run_registry_scope(
        HKEY_LOCAL_MACHINE,
        r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
        "Machine (32-bit)",
        &mut out,
    );
    out.sort_by_key(|a| a.name.to_ascii_lowercase());
    out
}

pub fn set_startup_enabled(item: &StartupEntry, enable: bool) -> Result<(), String> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_WRITE, REG_BINARY, REG_OPTION_NON_VOLATILE,
    };
    let root = if item.scope == "Current User" {
        HKEY_CURRENT_USER
    } else {
        HKEY_LOCAL_MACHINE
    };
    unsafe {
        let mut h = HKEY::default();
        let sub = HSTRING::from(&item.reg_path);
        RegCreateKeyExW(
            root,
            &sub,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut h,
            None,
        )
        .ok()
        .map_err(|e| format!("Cannot open startup approval key (try running as Administrator for system items): {e}"))?;
        let mut data = [0u8; 12];
        data[0] = if enable { 0x02 } else { 0x03 };
        let val_name = HSTRING::from(&item.name);
        let res = RegSetValueExW(h, &val_name, 0, REG_BINARY, Some(&data));
        let _ = RegCloseKey(h);
        res.ok()
            .map_err(|e| format!("Failed updating startup state: {e}"))
    }
}

/// Summarizes OmniMeter's own CPU and working-set footprint from sampled process entries.
#[derive(Clone, Debug, Default)]
pub struct OmniSelfCost {
    pub agent_ram_bytes: u64,
    pub agent_cpu_pct: f32,
    pub studio_ram_bytes: u64,
    pub studio_cpu_pct: f32,
    pub service_ram_bytes: u64,
    pub service_cpu_pct: f32,
}

impl OmniSelfCost {
    pub fn total_ram_bytes(&self) -> u64 {
        self.agent_ram_bytes + self.studio_ram_bytes + self.service_ram_bytes
    }

    pub fn total_cpu_pct(&self) -> f32 {
        self.agent_cpu_pct + self.studio_cpu_pct + self.service_cpu_pct
    }
}

pub fn summarize_self_cost(procs: &[ProcessEntry]) -> OmniSelfCost {
    let mut cost = OmniSelfCost::default();
    for p in procs {
        let low = p.name.to_ascii_lowercase();
        if low == "omnimeter.exe" {
            cost.agent_ram_bytes += p.ram_bytes;
            cost.agent_cpu_pct += p.cpu_pct;
        } else if low == "omnimeter-studio.exe" {
            cost.studio_ram_bytes += p.ram_bytes;
            cost.studio_cpu_pct += p.cpu_pct;
        } else if low == "omnimeter-service.exe" {
            cost.service_ram_bytes += p.ram_bytes;
            cost.service_cpu_pct += p.cpu_pct;
        }
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_current_process_with_ram() {
        let mut mon = ProcessMonitor::default();
        let procs = mon.sample(&[]);
        assert!(
            procs.len() > 5,
            "expected multiple processes, got {}",
            procs.len()
        );
        let me = std::process::id();
        let found = procs.iter().find(|p| p.pid == me);
        assert!(
            found.is_some(),
            "current PID {me} missing from process snapshot"
        );
        assert!(found.unwrap().ram_bytes > 0);
    }

    #[test]
    fn enumerates_windows_services() {
        let svcs = list_services();
        assert!(!svcs.is_empty(), "expected non-empty service list");
    }
}
