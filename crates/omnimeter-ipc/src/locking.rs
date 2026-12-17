//! Kernel mutexes protect POD payloads shared across processes.
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, HANDLE, HLOCAL, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenMutexW, ReleaseMutex, WaitForSingleObject, MUTEX_MODIFY_STATE,
    SYNCHRONIZATION_SYNCHRONIZE,
};

/// RAII wrapper around a Win32 SDDL security descriptor for kernel objects & pipes.
pub struct SddlAttributes {
    descriptor: PSECURITY_DESCRIPTOR,
    pub attrs: SECURITY_ATTRIBUTES,
}

impl SddlAttributes {
    pub fn from_sddl(sddl: PCWSTR) -> Option<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .ok()?;
        }
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        Some(Self { descriptor, attrs })
    }

    pub fn from_sddl_str(sddl: &str) -> Option<Self> {
        let wide = HSTRING::from(sddl);
        Self::from_sddl(PCWSTR(wide.as_ptr()))
    }
}

/// Returns the current process token user SID string (e.g. `S-1-5-21-...`), if available.
pub fn current_user_sid_string() -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.ok()?;
    struct TokenGuard(HANDLE);
    impl Drop for TokenGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _guard = TokenGuard(token);

    let mut needed = 0u32;
    unsafe {
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
    }
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )
    }
    .ok()?;
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut wide = PWSTR::null();
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut wide) }.ok()?;
    if wide.0.is_null() {
        return None;
    }
    let sid = unsafe { wide.to_string().ok() };
    unsafe {
        let _ = LocalFree(HLOCAL(wide.0.cast()));
    }
    sid
}

pub fn sddl_for_current_user(rights: &str) -> Option<SddlAttributes> {
    if let Some(sid) = current_user_sid_string() {
        if let Some(attrs) = SddlAttributes::from_sddl_str(&format!(
            "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;CO)(A;;{rights};;;{sid})"
        )) {
            return Some(attrs);
        }
    }
    SddlAttributes::from_sddl(w!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;CO)"))
}

pub fn current_user_sddl() -> Option<SddlAttributes> {
    sddl_for_current_user("GA")
}

impl Drop for SddlAttributes {
    fn drop(&mut self) {
        if !self.descriptor.0.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.descriptor.0));
            }
        }
    }
}

pub struct SharedLock(HANDLE);
unsafe impl Send for SharedLock {}

impl SharedLock {
    fn create_with_sddl(name: &str, sddl: &SddlAttributes) -> Option<Self> {
        unsafe {
            let name = HSTRING::from(name);
            let handle = OpenMutexW(
                MUTEX_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                false,
                &name,
            )
            .or_else(|_| CreateMutexW(Some(&sddl.attrs), false, &name));
            handle.ok().map(Self)
        }
    }

    /// Opens or creates a writer-only kernel mutex accessible only to SYSTEM, LocalService, and Admins.
    pub fn new_writer_only(name: &str) -> Option<Self> {
        let sec = SddlAttributes::from_sddl(w!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;BA)"))?;
        Self::create_with_sddl(name, &sec)
    }

    /// Opens or creates a per-user scoped mutex (SYSTEM, Admins, Creator Owner, and current user SID).
    pub fn new_user_scoped(name: &str) -> Option<Self> {
        let sec = current_user_sddl()?;
        Self::create_with_sddl(name, &sec)
    }

    pub fn new(name: &str) -> Option<Self> {
        Self::new_user_scoped(name)
    }

    pub fn acquire(&self) -> Option<SharedGuard<'_>> {
        self.acquire_for(250)
    }

    pub fn acquire_for(&self, timeout_ms: u32) -> Option<SharedGuard<'_>> {
        let result = unsafe { WaitForSingleObject(self.0, timeout_ms) };
        (result == WAIT_OBJECT_0 || result == WAIT_ABANDONED).then_some(SharedGuard(self))
    }
}
impl Drop for SharedLock {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub struct SharedGuard<'a>(&'a SharedLock);
impl Drop for SharedGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0 .0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_locks_acquire_and_release() {
        assert!(current_user_sid_string().is_some());
        let user_lock = SharedLock::new_user_scoped(&format!(
            "Local\\OmniMeter.UserLock.{}",
            std::process::id()
        ))
        .expect("user lock");
        let guard = user_lock.acquire().expect("acquire user lock");
        drop(guard);

        let writer_lock = SharedLock::new_writer_only(&format!(
            "Local\\OmniMeter.WriterLock.{}",
            std::process::id()
        ))
        .expect("writer lock");
        let guard2 = writer_lock.acquire().expect("acquire writer lock");
        drop(guard2);
    }
}
