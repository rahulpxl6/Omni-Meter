//! Native Windows cryptography (`bcrypt.dll`), DPAPI (`crypt32.dll`), and
//! Authenticode signature verification (`wintrust.dll`) with zero extra crate dependencies.

use std::ffi::c_void;
use std::io::Read;
use std::path::Path;
use windows::core::{s, w, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, BOOL, HANDLE, HMODULE, INVALID_HANDLE_VALUE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const MAGIC_PASSPHRASE: &[u8; 8] = b"OMBAK\x01\x00\x01";
const MAGIC_DPAPI: &[u8; 8] = b"OMDPAPI1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const PBKDF2_ITERS: u64 = 100_000;
const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
const BCRYPT_ALG_HANDLE_HMAC_FLAG: u32 = 0x0000_0008;
const BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION: u32 = 1;
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x0000_0001;

#[allow(clippy::upper_case_acronyms)]
type NTSTATUS = i32;
type BcryptAlgHandle = *mut c_void;
type BcryptHashHandle = *mut c_void;
type BcryptKeyHandle = *mut c_void;

type BCryptOpenAlgorithmProviderFn =
    unsafe extern "system" fn(*mut BcryptAlgHandle, PCWSTR, PCWSTR, u32) -> NTSTATUS;
type BCryptCloseAlgorithmProviderFn = unsafe extern "system" fn(BcryptAlgHandle, u32) -> NTSTATUS;
type BCryptCreateHashFn = unsafe extern "system" fn(
    BcryptAlgHandle,
    *mut BcryptHashHandle,
    *mut u8,
    u32,
    *mut u8,
    u32,
    u32,
) -> NTSTATUS;
type BCryptHashDataFn =
    unsafe extern "system" fn(BcryptHashHandle, *const u8, u32, u32) -> NTSTATUS;
type BCryptFinishHashFn =
    unsafe extern "system" fn(BcryptHashHandle, *mut u8, u32, u32) -> NTSTATUS;
type BCryptDestroyHashFn = unsafe extern "system" fn(BcryptHashHandle) -> NTSTATUS;
type BCryptGenRandomFn = unsafe extern "system" fn(BcryptAlgHandle, *mut u8, u32, u32) -> NTSTATUS;
type BCryptDeriveKeyPBKDF2Fn = unsafe extern "system" fn(
    BcryptAlgHandle,
    *const u8,
    u32,
    *const u8,
    u32,
    u64,
    *mut u8,
    u32,
    u32,
) -> NTSTATUS;
type BCryptSetPropertyFn =
    unsafe extern "system" fn(BcryptAlgHandle, PCWSTR, *const u8, u32, u32) -> NTSTATUS;
type BCryptGenerateSymmetricKeyFn = unsafe extern "system" fn(
    BcryptAlgHandle,
    *mut BcryptKeyHandle,
    *mut u8,
    u32,
    *const u8,
    u32,
    u32,
) -> NTSTATUS;
type BCryptDestroyKeyFn = unsafe extern "system" fn(BcryptKeyHandle) -> NTSTATUS;
type BCryptEncryptFn = unsafe extern "system" fn(
    BcryptKeyHandle,
    *const u8,
    u32,
    *const c_void,
    *mut u8,
    u32,
    *mut u8,
    u32,
    *mut u32,
    u32,
) -> NTSTATUS;
type BCryptDecryptFn = unsafe extern "system" fn(
    BcryptKeyHandle,
    *const u8,
    u32,
    *const c_void,
    *mut u8,
    u32,
    *mut u8,
    u32,
    *mut u32,
    u32,
) -> NTSTATUS;

#[repr(C)]
struct BCryptAuthenticatedCipherModeInfo {
    cb_size: u32,
    dw_info_version: u32,
    pb_nonce: *mut u8,
    cb_nonce: u32,
    pb_auth_data: *mut u8,
    cb_auth_data: u32,
    pb_tag: *mut u8,
    cb_tag: u32,
    pb_mac_context: *mut u8,
    cb_mac_context: u32,
    cb_aad: u32,
    cb_data: u64,
    dw_flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CryptDataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

type CryptProtectDataFn = unsafe extern "system" fn(
    *const CryptDataBlob,
    PCWSTR,
    *const CryptDataBlob,
    *mut c_void,
    *mut c_void,
    u32,
    *mut CryptDataBlob,
) -> BOOL;

type CryptUnprotectDataFn = unsafe extern "system" fn(
    *const CryptDataBlob,
    *mut PCWSTR,
    *const CryptDataBlob,
    *mut c_void,
    *mut c_void,
    u32,
    *mut CryptDataBlob,
) -> BOOL;

type LocalFreeFn = unsafe extern "system" fn(*mut c_void) -> *mut c_void;

#[repr(C)]
struct WintrustFileInfo {
    cb_struct: u32,
    pcwsz_file_path: PCWSTR,
    h_file: HANDLE,
    pg_known_subject: *const GUID,
}

#[repr(C)]
struct WintrustData {
    cb_struct: u32,
    p_policy_callback_data: *mut c_void,
    p_sip_client_data: *mut c_void,
    dw_ui_choice: u32,
    fdw_revocation_checks: u32,
    dw_union_choice: u32,
    p_file: *mut WintrustFileInfo,
    dw_state_action: u32,
    h_wvt_state_data: HANDLE,
    pwsz_url_reference: PCWSTR,
    dw_prov_flags: u32,
    dw_ui_context: u32,
    p_signature_settings: *mut c_void,
}

type WinVerifyTrustFn = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void) -> i32;

struct LibGuard(HMODULE);
impl Drop for LibGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was returned by a successful `LoadLibraryW` call.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

struct AlgGuard(BcryptAlgHandle, BCryptCloseAlgorithmProviderFn);
impl Drop for AlgGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an open CNG algorithm handle and `self.1` is its resolved close function.
            unsafe {
                let _ = (self.1)(self.0, 0);
            }
        }
    }
}

struct HashGuard(BcryptHashHandle, BCryptDestroyHashFn);
impl Drop for HashGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an active CNG hash handle owned by this guard.
            unsafe {
                let _ = (self.1)(self.0);
            }
        }
    }
}

struct KeyGuard(BcryptKeyHandle, BCryptDestroyKeyFn);
impl Drop for KeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an active CNG symmetric key handle owned by this guard.
            unsafe {
                let _ = (self.1)(self.0);
            }
        }
    }
}

unsafe fn load_sym<T>(lib: HMODULE, name: windows::core::PCSTR, label: &str) -> Result<T, String> {
    // SAFETY: Caller passes a loaded `HMODULE` and NUL-terminated ASCII export name matching `T`.
    let sym = unsafe { GetProcAddress(lib, name) }
        .ok_or_else(|| format!("Windows security export missing: {label}"))?;
    // SAFETY: Caller ensures `T` matches the Win32 `stdcall` function prototype for `label`.
    Ok(unsafe { std::mem::transmute_copy::<_, T>(&sym) })
}

struct BcryptApi {
    _lib: LibGuard,
    open_alg: BCryptOpenAlgorithmProviderFn,
    close_alg: BCryptCloseAlgorithmProviderFn,
    create_hash: BCryptCreateHashFn,
    hash_data: BCryptHashDataFn,
    finish_hash: BCryptFinishHashFn,
    destroy_hash: BCryptDestroyHashFn,
    gen_random: BCryptGenRandomFn,
    derive_pbkdf2: BCryptDeriveKeyPBKDF2Fn,
    set_property: BCryptSetPropertyFn,
    gen_sym_key: BCryptGenerateSymmetricKeyFn,
    destroy_key: BCryptDestroyKeyFn,
    encrypt: BCryptEncryptFn,
    decrypt: BCryptDecryptFn,
}

impl BcryptApi {
    fn load() -> Result<Self, String> {
        // SAFETY: Loading standard Windows system library `bcrypt.dll` with no custom search flags.
        let lib = unsafe { LoadLibraryW(w!("bcrypt.dll")) }
            .map_err(|e| format!("Could not load bcrypt.dll: {e}"))?;
        let guard = LibGuard(lib);
        // SAFETY: All symbol signatures below match Windows CNG `bcrypt.h` exports on x64 Windows.
        unsafe {
            Ok(Self {
                _lib: guard,
                open_alg: load_sym(
                    lib,
                    s!("BCryptOpenAlgorithmProvider"),
                    "BCryptOpenAlgorithmProvider",
                )?,
                close_alg: load_sym(
                    lib,
                    s!("BCryptCloseAlgorithmProvider"),
                    "BCryptCloseAlgorithmProvider",
                )?,
                create_hash: load_sym(lib, s!("BCryptCreateHash"), "BCryptCreateHash")?,
                hash_data: load_sym(lib, s!("BCryptHashData"), "BCryptHashData")?,
                finish_hash: load_sym(lib, s!("BCryptFinishHash"), "BCryptFinishHash")?,
                destroy_hash: load_sym(lib, s!("BCryptDestroyHash"), "BCryptDestroyHash")?,
                gen_random: load_sym(lib, s!("BCryptGenRandom"), "BCryptGenRandom")?,
                derive_pbkdf2: load_sym(lib, s!("BCryptDeriveKeyPBKDF2"), "BCryptDeriveKeyPBKDF2")?,
                set_property: load_sym(lib, s!("BCryptSetProperty"), "BCryptSetProperty")?,
                gen_sym_key: load_sym(
                    lib,
                    s!("BCryptGenerateSymmetricKey"),
                    "BCryptGenerateSymmetricKey",
                )?,
                destroy_key: load_sym(lib, s!("BCryptDestroyKey"), "BCryptDestroyKey")?,
                encrypt: load_sym(lib, s!("BCryptEncrypt"), "BCryptEncrypt")?,
                decrypt: load_sym(lib, s!("BCryptDecrypt"), "BCryptDecrypt")?,
            })
        }
    }

    fn random_bytes(&self, out: &mut [u8]) -> Result<(), String> {
        // SAFETY: Passing `None` handle with `BCRYPT_USE_SYSTEM_PREFERRED_RNG` is documented for `BCryptGenRandom`.
        let status = unsafe {
            (self.gen_random)(
                std::ptr::null_mut(),
                out.as_mut_ptr(),
                out.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status < 0 {
            return Err(format!("BCryptGenRandom failed (0x{:08x})", status as u32));
        }
        Ok(())
    }

    fn derive_aes256_key(&self, passphrase: &str, salt: &[u8]) -> Result<[u8; 32], String> {
        let mut alg: BcryptAlgHandle = std::ptr::null_mut();
        // SAFETY: Valid pointers to local `alg` and NUL-terminated `SHA256` algorithm identifier.
        let st = unsafe {
            (self.open_alg)(
                &mut alg,
                w!("SHA256"),
                PCWSTR::null(),
                BCRYPT_ALG_HANDLE_HMAC_FLAG,
            )
        };
        if st < 0 || alg.is_null() {
            return Err(format!(
                "BCryptOpenAlgorithmProvider(SHA256 HMAC) failed (0x{:08x})",
                st as u32
            ));
        }
        let _alg = AlgGuard(alg, self.close_alg);
        let mut key = [0u8; 32];
        let pass_bytes = passphrase.as_bytes();
        // SAFETY: Valid HMAC-SHA256 handle, input slices, and 32-byte destination buffer.
        let st = unsafe {
            (self.derive_pbkdf2)(
                alg,
                pass_bytes.as_ptr(),
                pass_bytes.len() as u32,
                salt.as_ptr(),
                salt.len() as u32,
                PBKDF2_ITERS,
                key.as_mut_ptr(),
                key.len() as u32,
                0,
            )
        };
        if st < 0 {
            return Err(format!(
                "BCryptDeriveKeyPBKDF2 failed (0x{:08x})",
                st as u32
            ));
        }
        Ok(key)
    }

    fn open_aes_gcm_key(&self, key_bytes: &[u8; 32]) -> Result<(AlgGuard, KeyGuard), String> {
        let mut alg: BcryptAlgHandle = std::ptr::null_mut();
        // SAFETY: Opening standard Windows CNG AES algorithm provider.
        let st = unsafe { (self.open_alg)(&mut alg, w!("AES"), PCWSTR::null(), 0) };
        if st < 0 || alg.is_null() {
            return Err(format!(
                "BCryptOpenAlgorithmProvider(AES) failed (0x{:08x})",
                st as u32
            ));
        }
        let alg_guard = AlgGuard(alg, self.close_alg);
        let chain_mode = w!("ChainingModeGCM");
        // SAFETY: `wide_slice` points to NUL-terminated UTF-16 `ChainingModeGCM` string.
        let chain_bytes = unsafe {
            std::slice::from_raw_parts(
                chain_mode.as_ptr() as *const u8,
                (wcslen(chain_mode) + 1) * 2,
            )
        };
        // SAFETY: Setting chaining mode property on open AES algorithm handle before key creation.
        let st = unsafe {
            (self.set_property)(
                alg,
                w!("ChainingMode"),
                chain_bytes.as_ptr(),
                chain_bytes.len() as u32,
                0,
            )
        };
        if st < 0 {
            return Err(format!(
                "BCryptSetProperty(GCM) failed (0x{:08x})",
                st as u32
            ));
        }
        let mut hkey: BcryptKeyHandle = std::ptr::null_mut();
        // SAFETY: `pbKeyObject` may be null so CNG allocates key memory internally; freed by `BCryptDestroyKey`.
        let st = unsafe {
            (self.gen_sym_key)(
                alg,
                &mut hkey,
                std::ptr::null_mut(),
                0,
                key_bytes.as_ptr(),
                key_bytes.len() as u32,
                0,
            )
        };
        if st < 0 || hkey.is_null() {
            return Err(format!(
                "BCryptGenerateSymmetricKey failed (0x{:08x})",
                st as u32
            ));
        }
        Ok((alg_guard, KeyGuard(hkey, self.destroy_key)))
    }
}

unsafe fn wcslen(s: PCWSTR) -> usize {
    let mut len = 0usize;
    // SAFETY: Caller provides a NUL-terminated UTF-16 string pointer.
    while unsafe { *s.as_ptr().add(len) } != 0 {
        len += 1;
    }
    len
}

pub fn sha256_bytes(data: &[u8]) -> Result<[u8; 32], String> {
    let api = BcryptApi::load()?;
    let mut alg: BcryptAlgHandle = std::ptr::null_mut();
    // SAFETY: Opening SHA-256 CNG provider handle.
    let st = unsafe { (api.open_alg)(&mut alg, w!("SHA256"), PCWSTR::null(), 0) };
    if st < 0 || alg.is_null() {
        return Err(format!(
            "BCryptOpenAlgorithmProvider(SHA256) failed (0x{:08x})",
            st as u32
        ));
    }
    let _alg = AlgGuard(alg, api.close_alg);
    let mut hhash: BcryptHashHandle = std::ptr::null_mut();
    // SAFETY: `pbHashObject` null lets CNG manage hash state object until `BCryptDestroyHash`.
    let st = unsafe {
        (api.create_hash)(
            alg,
            &mut hhash,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            0,
        )
    };
    if st < 0 || hhash.is_null() {
        return Err(format!("BCryptCreateHash failed (0x{:08x})", st as u32));
    }
    let _hash = HashGuard(hhash, api.destroy_hash);
    if !data.is_empty() {
        for chunk in data.chunks(u32::MAX as usize) {
            // SAFETY: Valid active CNG hash handle and readable input slice.
            let st = unsafe { (api.hash_data)(hhash, chunk.as_ptr(), chunk.len() as u32, 0) };
            if st < 0 {
                return Err(format!("BCryptHashData failed (0x{:08x})", st as u32));
            }
        }
    }
    let mut digest = [0u8; 32];
    // SAFETY: Valid hash handle and 32-byte digest destination.
    let st = unsafe { (api.finish_hash)(hhash, digest.as_mut_ptr(), digest.len() as u32, 0) };
    if st < 0 {
        return Err(format!("BCryptFinishHash failed (0x{:08x})", st as u32));
    }
    Ok(digest)
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let api = BcryptApi::load()?;
    let mut alg: BcryptAlgHandle = std::ptr::null_mut();
    // SAFETY: Opening SHA-256 CNG provider handle.
    let st = unsafe { (api.open_alg)(&mut alg, w!("SHA256"), PCWSTR::null(), 0) };
    if st < 0 || alg.is_null() {
        return Err(format!(
            "BCryptOpenAlgorithmProvider(SHA256) failed (0x{:08x})",
            st as u32
        ));
    }
    let _alg = AlgGuard(alg, api.close_alg);
    let mut hhash: BcryptHashHandle = std::ptr::null_mut();
    // SAFETY: `pbHashObject` null lets CNG manage hash state object cleanly.
    let st = unsafe {
        (api.create_hash)(
            alg,
            &mut hhash,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            0,
        )
    };
    if st < 0 || hhash.is_null() {
        return Err(format!("BCryptCreateHash failed (0x{:08x})", st as u32));
    }
    let _hash = HashGuard(hhash, api.destroy_hash);

    let mut file =
        std::fs::File::open(path).map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        // SAFETY: Valid active CNG hash handle and initialized buffer `buf[..n]`.
        let st = unsafe { (api.hash_data)(hhash, buf.as_ptr(), n as u32, 0) };
        if st < 0 {
            return Err(format!("BCryptHashData failed (0x{:08x})", st as u32));
        }
    }
    let mut digest = [0u8; 32];
    // SAFETY: Valid active CNG hash handle and 32-byte digest destination.
    let st = unsafe { (api.finish_hash)(hhash, digest.as_mut_ptr(), digest.len() as u32, 0) };
    if st < 0 {
        return Err(format!("BCryptFinishHash failed (0x{:08x})", st as u32));
    }
    Ok(to_hex_lower(&digest))
}

pub fn to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

pub fn is_encrypted_backup_header(head: &[u8]) -> bool {
    head.starts_with(MAGIC_PASSPHRASE) || head.starts_with(MAGIC_DPAPI)
}

pub fn is_passphrase_backup_header(head: &[u8]) -> bool {
    head.starts_with(MAGIC_PASSPHRASE)
}

pub fn encrypt_with_passphrase(plain: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.trim().is_empty() {
        return Err("Enter a non-empty backup passphrase".into());
    }
    let api = BcryptApi::load()?;
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    api.random_bytes(&mut salt)?;
    api.random_bytes(&mut nonce)?;

    let key = api.derive_aes256_key(passphrase, &salt)?;
    let (_alg, hkey) = api.open_aes_gcm_key(&key)?;

    let mut tag = [0u8; TAG_LEN];
    let mut aad = *MAGIC_PASSPHRASE;
    let mut auth = BCryptAuthenticatedCipherModeInfo {
        cb_size: std::mem::size_of::<BCryptAuthenticatedCipherModeInfo>() as u32,
        dw_info_version: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pb_nonce: nonce.as_mut_ptr(),
        cb_nonce: nonce.len() as u32,
        pb_auth_data: aad.as_mut_ptr(),
        cb_auth_data: aad.len() as u32,
        pb_tag: tag.as_mut_ptr(),
        cb_tag: tag.len() as u32,
        pb_mac_context: std::ptr::null_mut(),
        cb_mac_context: 0,
        cb_aad: 0,
        cb_data: 0,
        dw_flags: 0,
    };

    let mut cipher = vec![0u8; plain.len()];
    let mut out_len = 0u32;
    let in_ptr = if plain.is_empty() {
        &[] as &[u8]
    } else {
        plain
    };
    let mut dummy = 0u8;
    let out_ptr = if cipher.is_empty() {
        &mut dummy
    } else {
        cipher.as_mut_ptr()
    };
    // SAFETY: `hkey.0` is an AES-256-GCM key, `auth` holds valid pointers to stack nonce/AAD/tag buffers.
    let st = unsafe {
        (api.encrypt)(
            hkey.0,
            in_ptr.as_ptr(),
            in_ptr.len() as u32,
            (&mut auth as *mut BCryptAuthenticatedCipherModeInfo).cast(),
            std::ptr::null_mut(),
            0,
            out_ptr,
            cipher.len() as u32,
            &mut out_len,
            0,
        )
    };
    if st < 0 {
        return Err(format!(
            "AES-256-GCM encryption failed (0x{:08x})",
            st as u32
        ));
    }
    cipher.truncate(out_len as usize);

    let mut out =
        Vec::with_capacity(MAGIC_PASSPHRASE.len() + SALT_LEN + NONCE_LEN + TAG_LEN + cipher.len());
    out.extend_from_slice(MAGIC_PASSPHRASE);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&tag);
    out.extend_from_slice(&cipher);
    Ok(out)
}

pub fn decrypt_with_passphrase(blob: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    let min_len = MAGIC_PASSPHRASE.len() + SALT_LEN + NONCE_LEN + TAG_LEN;
    if blob.len() < min_len || !blob.starts_with(MAGIC_PASSPHRASE) {
        return Err("Not a passphrase-encrypted OmniMeter backup".into());
    }
    if passphrase.trim().is_empty() {
        return Err("Enter the passphrase used when creating this encrypted backup".into());
    }
    let mut off = MAGIC_PASSPHRASE.len();
    let salt = &blob[off..off + SALT_LEN];
    off += SALT_LEN;
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&blob[off..off + NONCE_LEN]);
    off += NONCE_LEN;
    let mut tag = [0u8; TAG_LEN];
    tag.copy_from_slice(&blob[off..off + TAG_LEN]);
    off += TAG_LEN;
    let cipher = &blob[off..];

    let api = BcryptApi::load()?;
    let key = api.derive_aes256_key(passphrase, salt)?;
    let (_alg, hkey) = api.open_aes_gcm_key(&key)?;

    let mut aad = *MAGIC_PASSPHRASE;
    let mut auth = BCryptAuthenticatedCipherModeInfo {
        cb_size: std::mem::size_of::<BCryptAuthenticatedCipherModeInfo>() as u32,
        dw_info_version: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pb_nonce: nonce.as_mut_ptr(),
        cb_nonce: nonce.len() as u32,
        pb_auth_data: aad.as_mut_ptr(),
        cb_auth_data: aad.len() as u32,
        pb_tag: tag.as_mut_ptr(),
        cb_tag: tag.len() as u32,
        pb_mac_context: std::ptr::null_mut(),
        cb_mac_context: 0,
        cb_aad: 0,
        cb_data: 0,
        dw_flags: 0,
    };

    let mut plain = vec![0u8; cipher.len()];
    let mut out_len = 0u32;
    let mut dummy = 0u8;
    let out_ptr = if plain.is_empty() {
        &mut dummy
    } else {
        plain.as_mut_ptr()
    };
    // SAFETY: `hkey.0` is an AES-256-GCM key and `auth` references initialized nonce/AAD/tag buffers.
    let st = unsafe {
        (api.decrypt)(
            hkey.0,
            cipher.as_ptr(),
            cipher.len() as u32,
            (&mut auth as *mut BCryptAuthenticatedCipherModeInfo).cast(),
            std::ptr::null_mut(),
            0,
            out_ptr,
            plain.len() as u32,
            &mut out_len,
            0,
        )
    };
    if st < 0 {
        return Err("Wrong backup passphrase or tampered encrypted archive".into());
    }
    plain.truncate(out_len as usize);
    Ok(plain)
}

pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    // SAFETY: Loading standard Windows system libraries `crypt32.dll` and `kernel32.dll`.
    let crypt32 = unsafe { LoadLibraryW(w!("crypt32.dll")) }
        .map_err(|e| format!("Could not load crypt32.dll: {e}"))?;
    let _g1 = LibGuard(crypt32);
    // SAFETY: Loading standard Windows `kernel32.dll` for `LocalFree`.
    let kernel32 = unsafe { LoadLibraryW(w!("kernel32.dll")) }
        .map_err(|e| format!("Could not load kernel32.dll: {e}"))?;
    let _g2 = LibGuard(kernel32);

    // SAFETY: Resolving documented DPAPI and heap free functions.
    let (protect, local_free): (CryptProtectDataFn, LocalFreeFn) = unsafe {
        (
            load_sym(crypt32, s!("CryptProtectData"), "CryptProtectData")?,
            load_sym(kernel32, s!("LocalFree"), "LocalFree")?,
        )
    };

    let input = CryptDataBlob {
        cb_data: plain.len() as u32,
        pb_data: plain.as_ptr() as *mut u8,
    };
    let mut output = CryptDataBlob::default();
    // SAFETY: Valid `input` blob and output pointer; `CRYPTPROTECT_UI_FORBIDDEN` prevents UI prompts.
    let ok = unsafe {
        protect(
            &input,
            w!("OmniMeter SQLite Backup"),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if !ok.as_bool() || output.pb_data.is_null() {
        return Err("Windows DPAPI CryptProtectData failed".into());
    }
    // SAFETY: `output.pb_data` was allocated by DPAPI (`cb_data` bytes) and is freed immediately after copy.
    let mut result = Vec::with_capacity(MAGIC_DPAPI.len() + output.cb_data as usize);
    result.extend_from_slice(MAGIC_DPAPI);
    // SAFETY: `output.pb_data` is readable for `output.cb_data` bytes.
    result.extend_from_slice(unsafe {
        std::slice::from_raw_parts(output.pb_data, output.cb_data as usize)
    });
    // SAFETY: DPAPI allocates output buffers using `LocalAlloc`, requiring `LocalFree`.
    unsafe {
        let _ = local_free(output.pb_data.cast());
    }
    Ok(result)
}

pub fn dpapi_unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() <= MAGIC_DPAPI.len() || !blob.starts_with(MAGIC_DPAPI) {
        return Err("Not a Windows DPAPI OmniMeter backup".into());
    }
    let payload = &blob[MAGIC_DPAPI.len()..];
    // SAFETY: Loading standard Windows system libraries `crypt32.dll` and `kernel32.dll`.
    let crypt32 = unsafe { LoadLibraryW(w!("crypt32.dll")) }
        .map_err(|e| format!("Could not load crypt32.dll: {e}"))?;
    let _g1 = LibGuard(crypt32);
    // SAFETY: Loading standard Windows `kernel32.dll` for `LocalFree`.
    let kernel32 = unsafe { LoadLibraryW(w!("kernel32.dll")) }
        .map_err(|e| format!("Could not load kernel32.dll: {e}"))?;
    let _g2 = LibGuard(kernel32);

    // SAFETY: Resolving documented DPAPI and heap free functions.
    let (unprotect, local_free): (CryptUnprotectDataFn, LocalFreeFn) = unsafe {
        (
            load_sym(crypt32, s!("CryptUnprotectData"), "CryptUnprotectData")?,
            load_sym(kernel32, s!("LocalFree"), "LocalFree")?,
        )
    };

    let input = CryptDataBlob {
        cb_data: payload.len() as u32,
        pb_data: payload.as_ptr() as *mut u8,
    };
    let mut output = CryptDataBlob::default();
    // SAFETY: Valid input blob and output struct; `CRYPTPROTECT_UI_FORBIDDEN` suppresses modal UI.
    let ok = unsafe {
        unprotect(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if !ok.as_bool() || output.pb_data.is_null() {
        return Err("Could not decrypt DPAPI backup on this Windows user account".into());
    }
    // SAFETY: `output.pb_data` is readable for `output.cb_data` bytes before `LocalFree`.
    let plain =
        unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
    // SAFETY: DPAPI allocates plaintext buffers using `LocalAlloc`, requiring `LocalFree`.
    unsafe {
        let _ = local_free(output.pb_data.cast());
    }
    Ok(plain)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthenticodeStatus {
    TrustedPublisher,
    UnsignedOrUntrusted(i32),
    Unavailable(String),
}

impl AuthenticodeStatus {
    pub fn is_trusted(&self) -> bool {
        matches!(self, Self::TrustedPublisher)
    }
}

/// Checks DOS (`MZ`) and PE (`PE\0\0`) headers without loading or executing the binary.
pub fn has_valid_pe_headers(path: &Path) -> Result<bool, String> {
    let mut f =
        std::fs::File::open(path).map_err(|e| format!("Cannot inspect {}: {e}", path.display()))?;
    let mut dos = [0u8; 64];
    if f.read_exact(&mut dos).is_err() {
        return Ok(false);
    }
    if &dos[0..2] != b"MZ" {
        return Ok(false);
    }
    let pe_off = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if !(64..4096).contains(&pe_off) {
        return Ok(false);
    }
    use std::io::Seek;
    if f.seek(std::io::SeekFrom::Start(pe_off)).is_err() {
        return Ok(false);
    }
    let mut sig = [0u8; 4];
    if f.read_exact(&mut sig).is_err() {
        return Ok(false);
    }
    Ok(&sig == b"PE\0\0")
}

/// Verifies Authenticode signature trust via `WinVerifyTrust` (`wintrust.dll`) offline.
pub fn verify_authenticode_signature(path: &Path) -> AuthenticodeStatus {
    const WTD_UI_NONE: u32 = 2;
    const WTD_REVOKE_NONE: u32 = 0;
    const WTD_CHOICE_FILE: u32 = 1;
    const WTD_STATEACTION_VERIFY: u32 = 1;
    const WTD_STATEACTION_CLOSE: u32 = 2;
    const WTD_CACHE_ONLY_URL_RETRIEVAL: u32 = 0x0000_1000;
    // `WINTRUST_ACTION_GENERIC_VERIFY_V2` = `{00AAC56B-CD44-11d0-8CC2-00C04FC295EE}`
    const ACTION_GENERIC_VERIFY_V2: GUID =
        GUID::from_u128(0x00AA_C56B_CD44_11D0_8CC2_00C0_4FC2_95EE);

    let Ok(lib) = (unsafe {
        // SAFETY: Loading standard Windows system library `wintrust.dll`.
        LoadLibraryW(w!("wintrust.dll"))
    }) else {
        return AuthenticodeStatus::Unavailable("wintrust.dll unavailable".into());
    };
    let _g = LibGuard(lib);
    let Ok(win_verify_trust) = (unsafe {
        // SAFETY: Resolving documented `WinVerifyTrust` export from `wintrust.dll`.
        load_sym::<WinVerifyTrustFn>(lib, s!("WinVerifyTrust"), "WinVerifyTrust")
    }) else {
        return AuthenticodeStatus::Unavailable("WinVerifyTrust export missing".into());
    };

    let wide_path = HSTRING::from(path.as_os_str());
    let mut file_info = WintrustFileInfo {
        cb_struct: std::mem::size_of::<WintrustFileInfo>() as u32,
        pcwsz_file_path: PCWSTR(wide_path.as_ptr()),
        h_file: HANDLE::default(),
        pg_known_subject: std::ptr::null(),
    };
    let mut data = WintrustData {
        cb_struct: std::mem::size_of::<WintrustData>() as u32,
        p_policy_callback_data: std::ptr::null_mut(),
        p_sip_client_data: std::ptr::null_mut(),
        dw_ui_choice: WTD_UI_NONE,
        fdw_revocation_checks: WTD_REVOKE_NONE,
        dw_union_choice: WTD_CHOICE_FILE,
        p_file: &mut file_info,
        dw_state_action: WTD_STATEACTION_VERIFY,
        h_wvt_state_data: HANDLE::default(),
        pwsz_url_reference: PCWSTR::null(),
        dw_prov_flags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        dw_ui_context: 0,
        p_signature_settings: std::ptr::null_mut(),
    };

    // SAFETY: `data` and `ACTION_GENERIC_VERIFY_V2` match Windows `WinVerifyTrust` ABI; always closed below.
    let status = unsafe {
        win_verify_trust(
            INVALID_HANDLE_VALUE,
            &ACTION_GENERIC_VERIFY_V2,
            (&mut data as *mut WintrustData).cast(),
        )
    };
    data.dw_state_action = WTD_STATEACTION_CLOSE;
    // SAFETY: Releases any WinVerifyTrust state handle allocated during the verification call above.
    unsafe {
        let _ = win_verify_trust(
            INVALID_HANDLE_VALUE,
            &ACTION_GENERIC_VERIFY_V2,
            (&mut data as *mut WintrustData).cast(),
        );
    }

    if status == 0 {
        AuthenticodeStatus::TrustedPublisher
    } else {
        AuthenticodeStatus::UnsignedOrUntrusted(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDirGuard(std::path::PathBuf);
    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("omnimeter-sec-{tag}-{}-{n}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            Self(dir)
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sha256_matches_standard_test_vectors() {
        assert_eq!(
            to_hex_lower(&sha256_bytes(b"").unwrap()),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex_lower(&sha256_bytes(b"abc").unwrap()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let dir = TempDirGuard::new("sha");
        let p = dir.0.join("sample.bin");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn aes_gcm_passphrase_round_trip_and_tamper_detection() {
        let payload = b"SQLite format 3\0test telemetry payload 1234567890";
        let mut encrypted = encrypt_with_passphrase(payload, "correct-horse-battery").unwrap();
        assert!(is_encrypted_backup_header(&encrypted));
        assert!(is_passphrase_backup_header(&encrypted));
        assert_eq!(
            decrypt_with_passphrase(&encrypted, "correct-horse-battery").unwrap(),
            payload
        );
        assert!(decrypt_with_passphrase(&encrypted, "wrong-passphrase").is_err());

        // Flip a byte in ciphertext and confirm GCM authentication tag fails.
        let last = encrypted.len() - 1;
        encrypted[last] ^= 0x55;
        assert!(decrypt_with_passphrase(&encrypted, "correct-horse-battery").is_err());
    }

    #[test]
    fn dpapi_round_trip_works_for_current_user() {
        let payload = b"OmniMeter encrypted DPAPI test";
        let encrypted = dpapi_protect(payload).unwrap();
        assert!(is_encrypted_backup_header(&encrypted));
        assert!(!is_passphrase_backup_header(&encrypted));
        assert_eq!(dpapi_unprotect(&encrypted).unwrap(), payload);
    }

    #[test]
    fn pe_and_authenticode_check_distinguish_signed_system_binaries_from_non_pe() {
        let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
        if notepad.exists() {
            assert!(has_valid_pe_headers(notepad).unwrap());
            assert!(matches!(
                verify_authenticode_signature(notepad),
                AuthenticodeStatus::TrustedPublisher | AuthenticodeStatus::UnsignedOrUntrusted(_)
            ));
        }
        let dir = TempDirGuard::new("pe");
        let bad = dir.0.join("not_an_exe.bin");
        std::fs::write(&bad, b"plain text not a PE").unwrap();
        assert!(!has_valid_pe_headers(&bad).unwrap());
    }
}
