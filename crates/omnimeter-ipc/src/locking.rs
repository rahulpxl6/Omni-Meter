//! Kernel mutexes protect POD payloads shared across processes.
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{
    CreateMutexW, MUTEX_MODIFY_STATE, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
    WaitForSingleObject,
};
use windows::core::{HSTRING, PCWSTR, w};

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
    pub fn new(name: &str) -> Option<Self> {
        unsafe {
            // Authenticated readers need synchronization and release rights, not mapping write access.
            let sec = SddlAttributes::from_sddl(w!(
                "D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;BA)(A;;0x00100001;;;AU)"
            ))?;
            let name = HSTRING::from(name);
            let handle = OpenMutexW(
                MUTEX_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                false,
                &name,
            )
            .or_else(|_| CreateMutexW(Some(&sec.attrs), false, &name));
            handle.ok().map(Self)
        }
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
            let _ = ReleaseMutex(self.0.0);
        }
    }
}
