use crate::index;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    ptr, slice,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};

pub(super) const NAME: &str = "Windows DPAPI";
const MAGIC: &[u8] = b"RuShell\x01";
const ENTROPY: &[u8] = b"RuShell.SecretStore.v1";

pub(super) fn available() -> bool {
    true
}

fn path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{:x}.bin", Sha256::digest(key.as_bytes())))
}

fn blob(bytes: &mut [u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| "凭据数据过长")?,
        pbData: bytes.as_mut_ptr(),
    })
}

struct Output(CRYPT_INTEGER_BLOB);

impl Output {
    fn bytes(&mut self) -> &mut [u8] {
        if self.0.pbData.is_null() {
            return &mut [];
        }
        // SAFETY: DPAPI owns one allocation of cbData initialized bytes on
        // success. Output is its sole owner and the slice borrows it exclusively.
        unsafe { slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize) }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if !self.0.pbData.is_null() {
            self.bytes().zeroize();
            // SAFETY: This is the original DPAPI allocation. No slice survives
            // this point, and Output releases it exactly once.
            unsafe { LocalFree(self.0.pbData.cast()) };
        }
    }
}

fn crypt(key: &str, bytes: &mut [u8], protect: bool) -> Result<Output, String> {
    let input = blob(bytes)?;
    // Bind ciphertext to its key so swapping two files fails decryption.
    let mut binding = [ENTROPY, key.as_bytes()].concat();
    let entropy = blob(&mut binding)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Both input slices stay live for the synchronous DPAPI call.
    // All unused optional arguments are null. The output blob is writable,
    // initially empty, and released by Output with LocalFree.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 {
        return Err(if protect {
            "Windows DPAPI 加密凭据失败"
        } else {
            "Windows DPAPI 解密凭据失败"
        }
        .into());
    }
    // Only successful calls transfer an initialized allocation to us.
    Ok(Output(out))
}

pub(super) fn set(dir: &Path, key: &str, secret: &str) -> Result<(), String> {
    let dest = path(dir, key);
    index::regular_file(&dest)?;
    let mut input = Zeroizing::new(secret.as_bytes().to_vec());
    let mut encrypted = crypt(key, &mut input, true)?;
    let data = [MAGIC, encrypted.bytes()].concat();
    index::stage(dir, &data)?
        .persist(dest)
        .map_err(|_| "保存加密凭据失败")?;
    Ok(())
}

pub(super) fn get(dir: &Path, key: &str) -> Result<Option<String>, String> {
    let path = path(dir, key);
    if !index::regular_file(&path)? {
        return Ok(None);
    }
    let mut data = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("读取加密凭据失败".into()),
    };
    if !data.starts_with(MAGIC) || data.len() == MAGIC.len() {
        return Err("凭据文件格式无效".into());
    }
    let mut plain = crypt(key, &mut data[MAGIC.len()..], false)?;
    let secret = std::str::from_utf8(plain.bytes()).map_err(|_| "凭据编码无效")?;
    Ok(Some(secret.to_owned()))
}

pub(super) fn delete(dir: &Path, key: &str) -> Result<(), String> {
    let path = path(dir, key);
    if !index::regular_file(&path)? {
        return Ok(());
    }
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err("删除加密凭据失败".into()),
    }
}
