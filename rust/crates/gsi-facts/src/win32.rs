//! The Win32 calls std doesn't offer: a PE's version resource, the certificates embedded in its Authenticode
//! signature, file attributes (hidden, read-only), running processes and one registry value.
//!
//! `version_info` is copied from blackbird-public's `bb-updates::win32` (a cross-repo dependency isn't worth it for
//! one function); keep the two in step.

use std::path::Path;

/// The strings of a version resource the installer reads (`FileVersionInfo`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionInfo {
    pub product_name: Option<String>,
    pub product_version: Option<String>,
    pub company_name: Option<String>,
    pub legal_copyright: Option<String>,
}

pub const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
pub const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// The file's attributes without following a link, or None when it isn't there.
pub fn attributes(path: &Path) -> Option<u32> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        std::fs::symlink_metadata(path).ok().map(|m| m.file_attributes())
    }
    #[cfg(not(windows))]
    {
        std::fs::symlink_metadata(path).ok().map(|m| u32::from(m.permissions().readonly()))
    }
}

pub fn is_reparse_point(path: &Path) -> bool {
    attributes(path).is_some_and(|a| a & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

pub fn is_hidden(path: &Path) -> bool {
    attributes(path).is_some_and(|a| a & FILE_ATTRIBUTE_HIDDEN != 0)
}

pub fn is_read_only(path: &Path) -> bool {
    attributes(path).is_some_and(|a| a & FILE_ATTRIBUTE_READONLY != 0)
}

/// Clears read-only on a file, if it has it. A file that isn't there is fine.
pub fn clear_read_only(path: &Path) -> std::io::Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(()) };
    let mut perms = meta.permissions();
    if perms.readonly() {
        #[allow(clippy::permissions_set_readonly_false)] // Windows only: this clears FILE_ATTRIBUTE_READONLY.
        perms.set_readonly(false);
        std::fs::set_permissions(path, perms)?;
    }
    Ok(())
}

pub fn set_read_only(path: &Path, on: bool) -> std::io::Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(on);
    std::fs::set_permissions(path, perms)
}

#[cfg(windows)]
pub use imp::{registry_string, running_processes, set_attributes, signer_subjects, version_info};

#[cfg(not(windows))]
pub fn version_info(_path: &Path) -> Option<VersionInfo> {
    None
}
#[cfg(not(windows))]
pub fn signer_subjects(_path: &Path) -> Vec<String> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn running_processes() -> Vec<String> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn registry_string(_hklm: bool, _key: &str, _value: &str) -> Option<String> {
    None
}
#[cfg(not(windows))]
pub fn set_attributes(_path: &Path, _attributes: u32) -> std::io::Result<()> {
    Ok(())
}

/// Marks a folder hidden (the installer backup folders).
pub fn set_hidden(path: &Path) -> std::io::Result<()> {
    match attributes(path) {
        Some(a) if a & FILE_ATTRIBUTE_HIDDEN == 0 => set_attributes(path, a | FILE_ATTRIBUTE_HIDDEN),
        _ => Ok(()),
    }
}

#[cfg(windows)]
// allow: the Win32 boundary for this crate. Each block carries a SAFETY comment and only safe values leave the module.
#[allow(unsafe_code)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Security::Cryptography::{
        CERT_CONTEXT, CERT_NAME_RDN_TYPE, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED, CERT_QUERY_FORMAT_FLAG_BINARY,
        CERT_QUERY_OBJECT_FILE, CertCloseStore, CertEnumCertificatesInStore, CertGetNameStringW, CryptMsgClose,
        CryptQueryObject, HCERTSTORE,
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAGS_AND_ATTRIBUTES, GetFileVersionInfoSizeW, GetFileVersionInfoW, SetFileAttributesW, VerQueryValueW,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;

    use super::VersionInfo;

    fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    /// `FileVersionInfo.GetVersionInfo(path)`: the first translation the resource lists, then the code pages .NET
    /// falls back to. None when the file has no version resource.
    pub fn version_info(path: &Path) -> Option<VersionInfo> {
        let name = wide(path.as_os_str());
        // SAFETY: `name` is a NUL-terminated UTF-16 path that outlives the call.
        let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(name.as_ptr()), None) };
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        // SAFETY: `block` has exactly the `size` bytes the call was told about.
        unsafe { GetFileVersionInfoW(PCWSTR(name.as_ptr()), None, size, block.as_mut_ptr().cast::<c_void>()) }.ok()?;

        let mut pages = Vec::new();
        if let Some(bytes) = query(&block, "\\VarFileInfo\\Translation")
            && bytes.len() >= 4
        {
            let language = u16::from_le_bytes([bytes[0], bytes[1]]);
            let code_page = u16::from_le_bytes([bytes[2], bytes[3]]);
            pages.push(format!("{language:04X}{code_page:04X}"));
        }
        pages.extend(["040904B0", "040904E4", "04090000"].map(String::from));
        let string = |key: &str| {
            pages.iter().find_map(|page| query(&block, &format!("\\StringFileInfo\\{page}\\{key}")).map(|b| utf16(&b)))
        };
        Some(VersionInfo {
            product_name: string("ProductName"),
            product_version: string("ProductVersion"),
            company_name: string("CompanyName"),
            legal_copyright: string("LegalCopyright"),
        })
    }

    fn query(block: &[u8], sub_block: &str) -> Option<Vec<u8>> {
        let key = wide(std::ffi::OsStr::new(sub_block));
        let mut pointer: *mut c_void = std::ptr::null_mut();
        let mut length = 0u32;
        // SAFETY: `block` is the buffer GetFileVersionInfoW filled; the out-pointers are ours.
        let found =
            unsafe { VerQueryValueW(block.as_ptr().cast(), PCWSTR(key.as_ptr()), &raw mut pointer, &raw mut length) };
        if !found.as_bool() || pointer.is_null() {
            return None;
        }
        let start = (pointer as usize).checked_sub(block.as_ptr() as usize)?;
        let bytes = if sub_block.starts_with("\\StringFileInfo") { length as usize * 2 } else { length as usize };
        block.get(start..start.checked_add(bytes)?.min(block.len())).map(<[u8]>::to_vec)
    }

    fn utf16(bytes: &[u8]) -> String {
        let units: Vec<u16> =
            bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).take_while(|&u| u != 0).collect();
        String::from_utf16_lossy(&units)
    }

    /// The subject of every certificate embedded in the file's Authenticode signature (the signer and its chain).
    /// Empty for an unsigned file. Nothing is verified or trusted: only the names are read, as
    /// `X509Certificate.CreateFromSignedFile(path).Subject` did.
    pub fn signer_subjects(path: &Path) -> Vec<String> {
        let name = wide(path.as_os_str());
        let mut store = HCERTSTORE::default();
        let mut msg: *mut c_void = std::ptr::null_mut();
        // SAFETY: a file query with out-pointers we own; the store and message are closed below.
        let ok = unsafe {
            CryptQueryObject(
                CERT_QUERY_OBJECT_FILE,
                name.as_ptr().cast(),
                CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
                CERT_QUERY_FORMAT_FLAG_BINARY,
                0,
                None,
                None,
                None,
                Some(&raw mut store),
                Some(&raw mut msg),
                None,
            )
        };
        if ok.is_err() {
            return Vec::new();
        }
        let mut subjects = Vec::new();
        let mut cert: *const CERT_CONTEXT = std::ptr::null();
        loop {
            // SAFETY: enumerating the store CryptQueryObject opened; the previous context is passed back as required.
            cert = unsafe { CertEnumCertificatesInStore(store, Some(cert)) };
            if cert.is_null() {
                break;
            }
            let mut buffer = [0u16; 1024];
            // SAFETY: `cert` is a live context from the enumeration; the buffer length is passed.
            let len = unsafe { CertGetNameStringW(cert, CERT_NAME_RDN_TYPE, 0, None, Some(&mut buffer)) };
            if len > 1 {
                subjects.push(String::from_utf16_lossy(&buffer[..len as usize - 1]));
            }
        }
        // SAFETY: both came from the successful CryptQueryObject above and are closed once.
        unsafe {
            drop(CertCloseStore(Some(store), 0));
            if !msg.is_null() {
                drop(CryptMsgClose(Some(msg.cast_const())));
            }
        }
        subjects
    }

    pub fn set_attributes(path: &Path, attributes: u32) -> std::io::Result<()> {
        let name = wide(path.as_os_str());
        // SAFETY: a NUL-terminated path that outlives the call.
        unsafe { SetFileAttributesW(PCWSTR(name.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
    }

    /// The exe name of every running process, as Task Manager's Details tab lists them.
    pub fn running_processes() -> Vec<String> {
        // SAFETY: a process snapshot; the handle is closed below.
        let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return Vec::new() };
        let mut names = Vec::new();
        let mut entry =
            PROCESSENTRY32W { dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0), ..Default::default() };
        // SAFETY: `entry.dwSize` is set as the API requires; the snapshot handle is live.
        let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) }.is_ok();
        while more {
            names.push(utf16_units(&entry.szExeFile));
            // SAFETY: as above.
            more = unsafe { Process32NextW(snapshot, &raw mut entry) }.is_ok();
        }
        // SAFETY: the snapshot is closed once.
        drop(unsafe { CloseHandle(snapshot) });
        names
    }

    fn utf16_units(units: &[u16]) -> String {
        String::from_utf16_lossy(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())])
    }

    /// A REG_SZ value under HKLM (`hklm`) or HKCU, or None.
    pub fn registry_string(hklm: bool, key: &str, value: &str) -> Option<String> {
        let root = if hklm { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
        let key = wide(std::ffi::OsStr::new(key));
        let value = wide(std::ffi::OsStr::new(value));
        let mut buffer = vec![0u16; 2048];
        let mut bytes = u32::try_from(buffer.len() * 2).ok()?;
        // SAFETY: NUL-terminated names; `bytes` is the buffer's size in bytes.
        let status = unsafe {
            RegGetValueW(
                root,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            )
        };
        if status.is_err() {
            return None;
        }
        buffer.truncate(bytes as usize / 2);
        Some(utf16_units(&buffer)).filter(|s| !s.trim().is_empty())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reads_a_system_exe() {
        let info = version_info(Path::new("C:\\Windows\\System32\\cmd.exe")).unwrap();
        assert!(info.company_name.unwrap_or_default().contains("Microsoft"));
        assert!(version_info(Path::new("C:\\nope\\missing.exe")).is_none());
    }

    #[test]
    fn lists_this_process() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().to_string();
        assert!(running_processes().iter().any(|p| p.eq_ignore_ascii_case(&name)));
    }

    #[test]
    fn hidden_and_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x");
        std::fs::write(&f, b"x").unwrap();
        set_hidden(dir.path()).unwrap();
        assert!(is_hidden(dir.path()));
        set_read_only(&f, true).unwrap();
        assert!(is_read_only(&f));
        clear_read_only(&f).unwrap();
        assert!(!is_read_only(&f));
    }
}
