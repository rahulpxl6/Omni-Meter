//! ABI-safe inter-process communication for OmniMeter.
//!
//! Fixes SpeedMeter's shared-memory hazards:
//! * Pure `#[repr(C)]` POD fields only (no Rust `Option<T>` across shared memory).
//! * Seqlock crash-recovery via `fetch_or(1)` on writer initialization.
//! * Generation + monotonic `head` dirty checking so 120 FPS readers never
//!   re-copy the 3,600-sample ring buffer when nothing changed.
//! * 4,096-flow service table capacity (`Global\OmniMeter.Service.v1`).
//! * Separate Named Pipe control channel (`\\.\pipe\OmniMeter.Control.v1`).

pub mod control;
pub mod locking;
pub mod service_table;
pub mod shm;

/// Copies a UTF-8 string into a fixed UTF-16 buffer, always NUL-terminating.
pub fn set_wide(dst: &mut [u16], s: &str) {
    if dst.is_empty() {
        return;
    }
    let mut n = 0usize;
    let limit = dst.len() - 1;
    for unit in s.encode_utf16().take(limit) {
        dst[n] = unit;
        n += 1;
    }
    dst[n..].fill(0);
}

/// Decodes a NUL-terminated UTF-16 buffer into a `String`.
pub fn get_wide(src: &[u16]) -> String {
    let end = src.iter().position(|&c| c == 0).unwrap_or(src.len());
    String::from_utf16_lossy(&src[..end])
}

/// Instance suffix when `OMNIMETER_DATA_DIR` points to an isolated dev/demo profile.
pub fn instance_suffix() -> &'static str {
    static SUFFIX: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SUFFIX.get_or_init(|| match std::env::var("OMNIMETER_DATA_DIR") {
        Ok(dir) if !dir.is_empty() => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            dir.to_lowercase().hash(&mut h);
            format!(".{:016x}", h.finish())
        }
        _ => String::new(),
    })
}
