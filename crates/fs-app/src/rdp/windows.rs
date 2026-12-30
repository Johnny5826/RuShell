//! Minimal WinCred ABI from wincred.h. Avoid passing passwords on a command line.
use super::{CredentialStore, SystemCredentialStore};
use std::ptr::null_mut;

const CRED_TYPE_GENERIC: u32 = 1;
const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
const CRED_MAX_CREDENTIAL_BLOB_SIZE: usize = 2560;
const ERROR_NOT_FOUND: i32 = 1168;

#[repr(C)]
struct CredentialW {
    flags: u32,
    kind: u32,
    target_name: *mut u16,
    comment: *mut u16,
    last_written: [u32; 2], // FILETIME
    blob_size: u32,
    blob: *mut u8,
    persist: u32,
    attribute_count: u32,
    attributes: *mut std::ffi::c_void,
    target_alias: *mut u16,
    user_name: *mut u16,
}

// Windows SDK CREDENTIALW has seven DWORDs (including FILETIME) plus six pointers.
const _: () = assert!(
    size_of::<CredentialW>()
        == if cfg!(target_pointer_width = "64") {
            80
        } else {
            52
        }
);

#[link(name = "advapi32")]
unsafe extern "system" {
    fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
    fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
}

fn wide(text: &str) -> Result<Vec<u16>, String> {
    if text.contains('\0') {
        return Err("凭据字段包含无效字符".into());
    }
    Ok(text.encode_utf16().chain([0]).collect())
}

fn password_blob(password: &str) -> Result<zeroize::Zeroizing<Vec<u16>>, String> {
    // WinCred expects a byte count excluding the UTF-16 terminator.
    let words = zeroize::Zeroizing::new(password.encode_utf16().collect::<Vec<_>>());
    if words.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE / size_of::<u16>() {
        return Err("密码超过 Windows 凭据长度限制".into());
    }
    Ok(words)
}

impl CredentialStore for SystemCredentialStore {
    fn store(&mut self, targets: &[String], user: &str, password: &str) -> Result<(), String> {
        let mut user = wide(user)?;
        let mut blob = password_blob(password)?;
        for (index, target) in targets.iter().enumerate() {
            let mut name = wide(target)?;
            let credential = CredentialW {
                flags: 0,
                kind: CRED_TYPE_GENERIC,
                target_name: name.as_mut_ptr(),
                comment: null_mut(),
                last_written: [0; 2],
                blob_size: size_of_val(blob.as_slice()) as u32,
                blob: blob.as_mut_ptr().cast(),
                persist: CRED_PERSIST_LOCAL_MACHINE,
                attribute_count: 0,
                attributes: null_mut(),
                target_alias: null_mut(),
                user_name: user.as_mut_ptr(),
            };
            // SAFETY: CredentialW has the C layout of CREDENTIALW. Both strings
            // are NUL-terminated and all three buffers outlive this synchronous
            // call. Windows targets use little-endian UTF-16 code units.
            if unsafe { CredWriteW(&credential, 0) } == 0 {
                let reason = std::io::Error::last_os_error();
                return Err(if index == 0 {
                    reason.to_string()
                } else {
                    format!("已有 {index} 项写入成功 · {reason}")
                });
            }
        }
        Ok(())
    }

    fn delete(&mut self, targets: &[String]) -> Result<(), String> {
        for target in targets {
            let name = wide(target)?;
            // SAFETY: `name` is NUL-terminated and remains alive for this synchronous call.
            if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
                let reason = std::io::Error::last_os_error();
                if reason.raw_os_error() == Some(ERROR_NOT_FOUND) {
                    continue;
                }
                return Err(reason.to_string());
            }
        }
        Ok(())
    }
}

#[test]
fn wincred_layout_and_utf16_without_system_writes() {
    use std::mem::offset_of;
    if cfg!(target_pointer_width = "64") {
        assert_eq!(offset_of!(CredentialW, blob_size), 32);
        assert_eq!(offset_of!(CredentialW, blob), 40);
        assert_eq!(offset_of!(CredentialW, user_name), 72);
    }
    assert_eq!(wide("示例").unwrap(), [0x793a, 0x4f8b, 0]);
    assert!(wide("de\0mo").is_err());
    assert_eq!(password_blob("示例").unwrap().as_slice(), [0x793a, 0x4f8b]);
    assert!(password_blob(&"a".repeat(1280)).is_ok());
    assert!(password_blob(&"a".repeat(1281)).is_err());
}
