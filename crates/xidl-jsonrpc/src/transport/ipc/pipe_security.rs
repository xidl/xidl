use std::time::Duration;

/// Formats and validates owner-only Windows SDDL security descriptors.
pub(super) struct WindowsPipeSddl;

impl WindowsPipeSddl {
    /// Builds a protected DACL granting `GENERIC_ALL` exclusively to `user_sid`.
    pub(super) fn owner_only(user_sid: &str) -> std::io::Result<String> {
        let sid = user_sid.trim();
        if !Self::is_valid_sid(sid) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("windows ipc SDDL requires a valid user SID: {sid}"),
            ));
        }
        Ok(format!("D:P(A;;GA;;;{sid})"))
    }

    /// Encodes an SDDL string into a NUL-terminated UTF-16 buffer for Win32 APIs.
    pub(super) fn encode_wide(sddl: &str) -> Vec<u16> {
        sddl.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_valid_sid(sid: &str) -> bool {
        let Some(rest) = sid.strip_prefix("S-") else {
            return false;
        };
        let mut parts = rest.split('-');
        let Some(revision) = parts.next() else {
            return false;
        };
        let Some(authority) = parts.next() else {
            return false;
        };
        if revision.is_empty()
            || !revision.bytes().all(|byte| byte.is_ascii_digit())
            || authority.is_empty()
            || !authority.bytes().all(|byte| byte.is_ascii_digit())
        {
            return false;
        }
        let mut sub_authorities = 0usize;
        for part in parts {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return false;
            }
            sub_authorities += 1;
        }
        sub_authorities >= 1
    }
}

/// Bounded retry tracker for transient Windows named-pipe connect races.
pub(super) struct WindowsConnectRetry {
    busy_retries: usize,
    not_found_retries: usize,
}

impl WindowsConnectRetry {
    pub(super) const ERROR_FILE_NOT_FOUND: i32 = 2;
    pub(super) const ERROR_PIPE_BUSY: i32 = 231;
    pub(super) const RETRY_DELAY: Duration = Duration::from_millis(5);
    pub(super) const MAX_BUSY_RETRIES: usize = 200;
    pub(super) const MAX_NOT_FOUND_RETRIES: usize = 20;

    pub(super) const fn new() -> Self {
        Self {
            busy_retries: 0,
            not_found_retries: 0,
        }
    }

    /// Records a connect failure and returns whether the caller should sleep and retry.
    pub(super) fn should_retry(&mut self, raw_os_error: Option<i32>) -> bool {
        match raw_os_error {
            Some(Self::ERROR_PIPE_BUSY) if self.busy_retries < Self::MAX_BUSY_RETRIES => {
                self.busy_retries += 1;
                true
            }
            Some(Self::ERROR_FILE_NOT_FOUND)
                if self.not_found_retries < Self::MAX_NOT_FOUND_RETRIES =>
            {
                self.not_found_retries += 1;
                true
            }
            _ => false,
        }
    }
}

#[cfg(windows)]
mod win32 {
    use super::WindowsPipeSddl;
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use tokio::net::windows::named_pipe::NamedPipeServer;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INSUFFICIENT_BUFFER, HANDLE, HLOCAL, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    };
    use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::core::PWSTR;

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was opened by `OpenProcessToken` and is uniquely owned here.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    struct LocalMem(HLOCAL);

    impl Drop for LocalMem {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by a Win32 `LocalAlloc`-backed API.
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }

    /// Owned Win32 security descriptor freed via `LocalFree` on drop.
    pub(in super::super) struct OwnerOnlySecurityDescriptor {
        raw: PSECURITY_DESCRIPTOR,
    }

    impl OwnerOnlySecurityDescriptor {
        pub(in super::super) fn from_wide_sddl(sddl_wide: &[u16]) -> std::io::Result<Self> {
            let mut raw: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            // SAFETY: `sddl_wide` is a valid NUL-terminated UTF-16 buffer and `raw` is writable.
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl_wide.as_ptr(),
                    SDDL_REVISION_1,
                    &mut raw,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || raw.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self { raw })
        }

        pub(in super::super) fn security_attributes(&mut self) -> SECURITY_ATTRIBUTES {
            SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: self.raw,
                bInheritHandle: 0,
            }
        }
    }

    impl Drop for OwnerOnlySecurityDescriptor {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `self.raw` was allocated by
                // `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
                unsafe {
                    LocalFree(self.raw);
                }
            }
        }
    }

    /// Win32 helpers for owner-only named-pipe DACLs and peer process identity.
    pub(in super::super) struct WindowsPipeSecurity;

    impl WindowsPipeSecurity {
        pub(in super::super) fn current_user_sddl_wide() -> std::io::Result<Vec<u16>> {
            let sid = Self::current_user_sid()?;
            let sddl = WindowsPipeSddl::owner_only(&sid)?;
            Ok(WindowsPipeSddl::encode_wide(&sddl))
        }

        pub(in super::super) fn current_user_sid() -> std::io::Result<String> {
            let mut token: HANDLE = std::ptr::null_mut();
            // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `token` is an out-pointer.
            let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
            if opened == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let token = OwnedHandle(token);

            let mut required: u32 = 0;
            // SAFETY: Probing required buffer size with null buffer and zero length.
            let probe = unsafe {
                GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut required)
            };
            if probe != 0 {
                return Err(std::io::Error::other(
                    "windows ipc token query unexpectedly succeeded with empty buffer",
                ));
            }
            let probe_err = std::io::Error::last_os_error();
            if probe_err.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
                || (required as usize) < std::mem::size_of::<TOKEN_USER>()
            {
                return Err(probe_err);
            }

            let words = (required as usize).div_ceil(std::mem::size_of::<usize>());
            let mut buffer = vec![0usize; words];
            let byte_len = (buffer.len() * std::mem::size_of::<usize>()) as u32;
            // SAFETY: `buffer` is pointer-aligned and at least `required` bytes long.
            let ok = unsafe {
                GetTokenInformation(
                    token.0,
                    TokenUser,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    byte_len,
                    &mut required,
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }

            // SAFETY: `buffer` was populated by `GetTokenInformation(..., TokenUser, ...)`
            // with at least `size_of::<TOKEN_USER>()` bytes and pointer alignment.
            let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
            if sid.is_null() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "windows ipc token user returned null SID",
                ));
            }

            let mut wide_sid: PWSTR = std::ptr::null_mut();
            // SAFETY: `sid` points into `buffer` which remains alive for this call.
            if unsafe { ConvertSidToStringSidW(sid, &mut wide_sid) } == 0 || wide_sid.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let _sid_mem = LocalMem(wide_sid.cast::<c_void>());
            Self::wide_ptr_to_string(wide_sid)
        }

        pub(in super::super) fn client_pid(pipe: &NamedPipeServer) -> Option<u32> {
            let mut pid: u32 = 0;
            // SAFETY: `pipe` owns a valid named-pipe handle and `pid` is a valid out-pointer.
            let ok = unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle().cast(), &mut pid) };
            if ok != 0 { Some(pid) } else { None }
        }

        pub(in super::super) fn wide_ptr_to_string(ptr: PWSTR) -> std::io::Result<String> {
            let mut len = 0usize;
            // SAFETY: `ptr` is a NUL-terminated UTF-16 string returned by a Win32 API.
            while unsafe { *ptr.add(len) } != 0 {
                len += 1;
            }
            // SAFETY: `ptr` is valid for `len` `u16` elements.
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            String::from_utf16(slice).map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "windows ipc Win32 string is not valid UTF-16",
                )
            })
        }

        #[cfg(test)]
        pub(in super::super) fn query_handle_dacl_sddl(
            handle: std::os::windows::io::RawHandle,
        ) -> std::io::Result<String> {
            use windows_sys::Win32::Security::Authorization::{
                ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo,
                SE_KERNEL_OBJECT,
            };
            use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;

            let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
            // SAFETY: `handle` is a valid kernel handle; `sd` receives a LocalAlloc descriptor.
            let status = unsafe {
                GetSecurityInfo(
                    handle.cast(),
                    SE_KERNEL_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut sd,
                )
            };
            if status != 0 || sd.is_null() {
                return Err(std::io::Error::from_raw_os_error(status as i32));
            }
            let _sd_mem = LocalMem(sd);

            let mut sddl_ptr: PWSTR = std::ptr::null_mut();
            // SAFETY: `sd` is a valid security descriptor owned by `_sd_mem`.
            let ok = unsafe {
                ConvertSecurityDescriptorToStringSecurityDescriptorW(
                    sd,
                    SDDL_REVISION_1,
                    DACL_SECURITY_INFORMATION,
                    &mut sddl_ptr,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || sddl_ptr.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let _sddl_mem = LocalMem(sddl_ptr.cast::<c_void>());
            Self::wide_ptr_to_string(sddl_ptr)
        }
    }
}

#[cfg(windows)]
pub(super) use win32::{OwnerOnlySecurityDescriptor, WindowsPipeSecurity};
