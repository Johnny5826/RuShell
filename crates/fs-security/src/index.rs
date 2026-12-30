//! Only identifiers go into index.json. The credential backend remains authoritative.
use crate::validate_key;
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub(super) fn init(dir: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .recursive(true)
        .create(dir)
        .map_err(|_| "无法创建凭据目录")?;
    check_dir(dir)?;
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|_| "无法限制凭据目录权限")?;
        let path = dir.join("index.json");
        if regular_file(&path)? {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                .map_err(|_| "无法限制凭据索引权限")?;
        }
    }
    Ok(())
}

fn redirected(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(target_os = "macos")]
    {
        meta.is_symlink()
    }
}

pub(super) fn check_dir(dir: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(dir).map_err(|_| "无法读取凭据目录")?;
    if !meta.is_dir() || redirected(&meta) {
        return Err("凭据目录必须是普通目录".into());
    }
    Ok(())
}

pub(super) fn regular_file(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !redirected(&meta) => Ok(true),
        Ok(_) => Err("凭据文件必须是普通文件".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err("无法检查凭据文件".into()),
    }
}

pub(super) fn read(dir: &Path) -> Result<BTreeSet<String>, String> {
    let path = dir.join("index.json");
    if !regular_file(&path)? {
        return Ok(BTreeSet::new());
    }
    let bytes = fs::read(path).map_err(|_| "读取凭据索引失败")?;
    // A missing or damaged list must not prevent retrieval by a known key.
    let values = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).unwrap_or_default();
    Ok(values
        .into_iter()
        .filter_map(|value| match value {
            serde_json::Value::String(key) if validate_key(&key).is_ok() => Some(key),
            _ => None,
        })
        .collect())
}

pub(super) fn stage(dir: &Path, bytes: &[u8]) -> Result<NamedTempFile, String> {
    // NamedTempFile creates files with mode 0600 on Unix.
    let mut temp = NamedTempFile::new_in(dir).map_err(|_| "创建凭据临时文件失败")?;
    temp.write_all(bytes)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|_| "写入凭据临时文件失败")?;
    Ok(temp)
}

pub(super) fn update(
    dir: &Path,
    key: &str,
    insert: bool,
    change: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    check_dir(dir)?;
    // Lock a stable inode, since replacing index.json changes its file identity.
    let lock_path = dir.join("index.lock");
    regular_file(&lock_path)?;
    let mut options = OpenOptions::new();
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let lock = options
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)
        .map_err(|_| "打开凭据索引锁失败")?;
    lock.lock().map_err(|_| "锁定凭据索引失败")?;

    let mut keys = read(dir)?;
    let changed = if insert {
        keys.insert(key.to_owned())
    } else {
        keys.remove(key)
    };
    if !changed {
        return change();
    }
    let bytes = serde_json::to_vec(&keys).map_err(|_| "生成凭据索引失败")?;
    let pending = stage(dir, &bytes)?;
    change()?;
    pending
        .persist(dir.join("index.json"))
        .map_err(|_| "凭据已变更，但更新索引失败")?;
    Ok(())
}
