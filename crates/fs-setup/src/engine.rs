use crate::{
    integration,
    options::{default_dir, normalize, normalize_literal, within, Options, APP, PRODUCT, VERSION},
    payload::{self, unpack::Entry},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    env, fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));
const MANIFEST: &str = "install.json";
const UNINSTALL: &str = "uninstall.exe";

#[derive(Serialize, Deserialize)]
struct Manifest {
    product: String,
    version: String,
    installed_at: String,
    files: Vec<String>,
}

#[derive(Default)]
pub struct Report {
    pub links: Vec<String>,
    pub warnings: Vec<String>,
    pub deferred: bool,
    pub data_removed: bool,
}

pub fn directory(options: &Options) -> String {
    if let Some(dir) = &options.dir {
        return dir.clone();
    }
    if options.uninstall {
        if let Ok(exe) = env::current_exe() {
            if let Some(parent) = exe.parent() {
                if parent.join(APP).is_file() || parent.join(MANIFEST).is_file() {
                    return parent.to_string_lossy().into_owned();
                }
            }
        }
        if let Some(dir) = integration::location() {
            return dir;
        }
    }
    default_dir()
}

fn entries(bytes: &[u8]) -> io::Result<Vec<Entry<'_>>> {
    let files = payload::unpack::parse(bytes)?;
    if !files.iter().any(|f| f.name == APP && f.size > 0) {
        return Err(io::Error::other(format!(
            "安装负载缺少有效的 {APP}，请先运行 scripts/build_installer.ps1 重新生成安装器"
        )));
    }
    Ok(files)
}

// Reject junctions and symbolic links at every existing level, including the leaf.
// Otherwise even a well-formed "assets/..." entry could escape the install directory.
fn check_path(path: &Path) -> io::Result<()> {
    for part in path.ancestors() {
        match fs::symlink_metadata(part) {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err(io::Error::other(format!(
                    "路径包含重解析点 {}",
                    part.display()
                )));
            }
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn validate_root(dir: &Path) -> io::Result<()> {
    check_path(dir)?;
    // Protect an existing Java client and its subdirectories regardless of drive or brand.
    for part in dir.ancestors() {
        if let Some(name) = part.file_name() {
            let mut jar = name.to_owned();
            jar.push(".jar");
            if part.join(jar).is_file() {
                return Err(io::Error::other(
                    "不能选择已有 Java 客户端的安装目录或子目录",
                ));
            }
        }
    }
    for part in dir.ancestors() {
        if part.try_exists()? {
            if !part.is_dir() {
                return Err(io::Error::other("目标不是文件夹"));
            }
            let canonical = fs::canonicalize(part)?;
            let resolved = canonical.to_string_lossy();
            let actual = resolved.strip_prefix(r"\\?\").unwrap_or(&resolved);
            if actual.to_lowercase() != part.to_string_lossy().to_lowercase() {
                return Err(io::Error::other("请使用实际目录全名，不能使用路径别名"));
            }
            return Ok(());
        }
    }
    Err(io::Error::other("目标磁盘不存在"))
}

fn atomic_write(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("无效文件路径"))?;
    check_path(path)?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut())?;
    // Explorer and other Windows services can briefly hold newly installed
    // executables open. Keep the actual file intact until replacement succeeds.
    let mut temp = temp.into_temp_path();
    for attempt in 0..=12 {
        match temp.persist(path) {
            Ok(()) => return Ok(()),
            Err(err) if attempt < 12 && matches!(err.error.raw_os_error(), Some(5 | 32)) => {
                temp = err.path;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(err) => return Err(err.error),
        }
    }
    unreachable!()
}

fn install(
    options: &Options,
    dir: &Path,
    files: &[Entry<'_>],
    progress: &mut impl FnMut(f32, &str),
) -> io::Result<Report> {
    let exe = env::current_exe()?;
    let uninstaller = dir.join(UNINSTALL);
    let manifest = dir.join(MANIFEST);
    for name in files.iter().map(|f| f.name).chain([UNINSTALL, MANIFEST]) {
        let path = dir.join(name);
        check_path(&path)?;
        if path.is_dir()
            || path
                .to_string_lossy()
                .eq_ignore_ascii_case(&exe.to_string_lossy())
        {
            return Err(io::Error::other(format!("安装路径冲突 {}", path.display())));
        }
    }
    fs::create_dir_all(dir)?;
    drop(NamedTempFile::new_in(dir)?);
    let exe_size = exe.metadata()?.len();
    let total = exe_size + files.iter().map(|f| f.size).sum::<u64>();
    let mut done = 0;
    for file in files {
        progress(0.90 * done as f32 / total as f32, file.name);
        atomic_write(&dir.join(file.name), |out| file.extract(out)).map_err(|e| {
            io::Error::other(format!(
                "写入 {} 失败，请关闭正在运行的程序后重试。{e}",
                file.name
            ))
        })?;
        done += file.size;
    }
    progress(0.90 * done as f32 / total as f32, UNINSTALL);
    atomic_write(&uninstaller, |out| {
        io::copy(&mut fs::File::open(&exe)?, out)?;
        Ok(())
    })?;
    progress(0.91, MANIFEST);
    let (installed_at, date) = integration::dates();
    let record = Manifest {
        product: PRODUCT.into(),
        version: VERSION.into(),
        installed_at,
        files: files.iter().map(|f| f.name.to_string()).collect(),
    };
    atomic_write(&manifest, |out| {
        serde_json::to_writer_pretty(out, &record)?;
        Ok(())
    })?;
    progress(0.94, "注册 Windows 卸载入口");
    integration::register(
        &dir.to_string_lossy(),
        total + manifest.metadata()?.len(),
        &date,
    )?;
    progress(0.97, "正在设置快捷方式");
    let mut report = Report::default();
    report.links = integration::shortcuts(options, dir, &mut report.warnings);
    Ok(report)
}

fn verify_manifest(record: &Manifest, files: &[Entry<'_>]) -> io::Result<()> {
    // Never interpret paths supplied by install.json as deletion instructions.
    if record.product != PRODUCT
        || record.version != VERSION
        || !record
            .files
            .iter()
            .map(String::as_str)
            .eq(files.iter().map(|f| f.name))
    {
        return Err(io::Error::other(
            "安装清单与安装包不匹配，请使用安装目录内的卸载程序",
        ));
    }
    Ok(())
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn remove_empty(dir: &Path) -> io::Result<()> {
    match fs::remove_dir(dir) {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

fn personal_directories() -> Vec<PathBuf> {
    let mut dirs: Vec<_> = [
        dirs::home_dir(),
        dirs::data_dir(),
        dirs::data_local_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::audio_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::public_dir(),
    ]
    .into_iter()
    .flatten()
    .collect();
    // Also protect the conventional paths if a known folder was redirected.
    if let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from) {
        for name in [
            "Desktop",
            "Documents",
            "Downloads",
            "Music",
            "Pictures",
            "Videos",
        ] {
            dirs.push(profile.join(name));
        }
    }
    dirs
}

fn data_directory(
    custom: Option<&Path>,
    default: Option<&Path>,
    install: &Path,
    exe: &Path,
    personal: &[PathBuf],
) -> io::Result<PathBuf> {
    let raw = custom
        .filter(|p| !p.as_os_str().to_string_lossy().trim().is_empty())
        .or(default)
        .ok_or_else(|| io::Error::other("无法确定用户数据目录"))?;
    let path = normalize_literal(
        raw.to_str()
            .ok_or_else(|| io::Error::other("用户数据路径编码无效"))?,
    )
    .map_err(io::Error::other)?;
    let root = PathBuf::from(&path);
    // validate_root checks every existing component for reparse points, then
    // rejects aliases whose canonical name differs from the normalized path.
    validate_root(&root)?;
    let meta = fs::symlink_metadata(&root)?;
    if !meta.is_dir()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || root.parent().is_none()
    {
        return Err(io::Error::other("用户数据路径必须是非根目录的普通文件夹"));
    }
    let contains = |other: &Path| {
        let full = other.canonicalize().unwrap_or_else(|_| other.to_owned());
        let full = full.to_string_lossy();
        within(full.strip_prefix(r"\\?\").unwrap_or(&full), &path)
    };
    if contains(install)
        || within(&path, &install.to_string_lossy())
        || contains(exe)
        || personal.iter().any(|dir| contains(dir))
        || root.join(".git").try_exists()?
        || root.join("Cargo.toml").try_exists()?
    {
        return Err(io::Error::other(
            "用户数据目录与程序、个人文件夹或项目目录冲突",
        ));
    }
    // A redirected default must never grant a marker exemption to its target.
    let is_default = default
        .and_then(Path::to_str)
        .and_then(|p| normalize_literal(p).ok())
        .is_some_and(|p| p.to_lowercase() == path.to_lowercase());
    if !is_default {
        let marker = fs::symlink_metadata(root.join(".rushell-data"));
        if !marker.is_ok_and(|m| {
            m.is_file() && m.len() > 0 && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
        }) {
            return Err(io::Error::other(
                "目录缺少 RuShell 数据标记 .rushell-data，已跳过删除",
            ));
        }
    }
    Ok(root)
}

fn purge_data(report: &mut Report, target: io::Result<PathBuf>) {
    match target {
        Err(e) => report.warnings.push(format!("已跳过用户数据清理，{e}")),
        Ok(root) => match fs::remove_dir_all(root) {
            Ok(()) => report.data_removed = true,
            Err(e) => report.warnings.push(format!("用户数据清理失败，{e}")),
        },
    }
}

fn uninstall(
    options: &Options,
    dir: &Path,
    files: &[Entry<'_>],
    progress: &mut impl FnMut(f32, &str),
) -> io::Result<Report> {
    let manifest = dir.join(MANIFEST);
    let uninstaller = dir.join(UNINSTALL);
    let current = env::current_exe()?;
    let running_here =
        current.to_string_lossy().to_lowercase() == uninstaller.to_string_lossy().to_lowercase();
    for name in files.iter().map(|f| f.name).chain([MANIFEST, UNINSTALL]) {
        check_path(&dir.join(name))?;
    }
    if manifest.try_exists()? {
        let record: Manifest = serde_json::from_reader(fs::File::open(&manifest)?)?;
        verify_manifest(&record, files)?;
    } else if !(dir.join(APP).is_file()
        && uninstaller.is_file()
        && integration::location()
            .is_some_and(|s| s.to_lowercase() == dir.to_string_lossy().to_lowercase()))
    {
        return Err(io::Error::other("未找到此目录的 RuShell 安装记录"));
    }
    // Fail before removing support files if the client is still running.
    remove_file(&dir.join(APP)).map_err(|e| io::Error::other(format!("请先退出 RuShell。{e}")))?;
    let mut parents = BTreeSet::new();
    for (i, entry) in files.iter().enumerate() {
        progress(0.80 * i as f32 / files.len() as f32, entry.name);
        let path = dir.join(entry.name);
        if entry.name != APP {
            remove_file(&path)?;
        }
        for ancestor in path.ancestors().skip(1).take_while(|&p| p != dir) {
            parents.insert(ancestor.to_owned());
        }
    }
    for sub in parents.iter().rev() {
        remove_empty(sub)?;
    }
    let mut report = Report::default();
    if options.purge_data {
        progress(0.84, "正在删除用户数据");
        let custom = env::var_os("RUSHELL_DATA_DIR").map(PathBuf::from);
        let default = env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("rushell"));
        let target = data_directory(
            custom.as_deref(),
            default.as_deref(),
            dir,
            &current,
            &personal_directories(),
        );
        purge_data(&mut report, target);
    }
    progress(0.89, "正在移除快捷方式");
    report.links = integration::shortcuts(options, dir, &mut report.warnings);
    progress(0.97, "正在移除卸载入口");
    integration::unregister(&dir.to_string_lossy())?;
    if running_here {
        integration::schedule_cleanup(dir)?;
        report.deferred = true;
    } else {
        remove_file(&uninstaller)?;
    }
    remove_file(&manifest)?;
    if !running_here {
        remove_empty(dir)?;
    }
    Ok(report)
}

pub fn execute(
    options: &Options,
    directory: &str,
    mut progress: impl FnMut(f32, &str),
) -> Result<Report, String> {
    let dir = PathBuf::from(normalize(directory)?);
    progress(0.0, "检查安装目录与文件清单");
    let files = entries(PAYLOAD).map_err(|e| e.to_string())?;
    validate_root(&dir).map_err(|e| e.to_string())?;
    let result = if options.uninstall {
        uninstall(options, &dir, &files, &mut progress)
    } else {
        install(options, &dir, &files, &mut progress)
    };
    progress(1.0, "完成");
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guarded_path(root: &Path, default: Option<&Path>, temp: &Path) -> io::Result<PathBuf> {
        data_directory(
            Some(root),
            default,
            &temp.join("apps/RuShell"),
            &temp.join("tools/setup.exe"),
            &[temp.join("personal/Documents")],
        )
    }

    #[test]
    fn system_paths_and_relative_paths_are_rejected_before_removal() {
        for raw in [
            r"C:\",
            "C:",
            r"C:\Windows",
            r"C:\Windows\System32",
            r"C:\Program Files",
            r"C:\Program Files (x86)\Example",
            "relative",
            r"..\data",
            r"%APPDATA%\rushell",
            r"\\server\share\data",
        ] {
            assert!(normalize_literal(raw).is_err());
        }
        for key in [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
        ] {
            if let Ok(value) = env::var(key) {
                assert!(normalize_literal(&value).is_err(), "{key}");
            }
        }
    }

    #[test]
    fn marker_cannot_override_install_exe_personal_or_project_protection() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        for name in [
            "apps",
            "apps/RuShell",
            "apps/RuShell/subdir",
            "tools",
            "personal",
            "personal/Documents",
            "project",
            "repository",
        ] {
            let dir = base.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(".rushell-data"), b"RuShell data directory\n").unwrap();
            if name == "project" {
                fs::write(dir.join("Cargo.toml"), b"").unwrap();
            }
            if name == "repository" {
                fs::create_dir(dir.join(".git")).unwrap();
            }
            assert!(guarded_path(&dir, Some(&dir), base).is_err(), "{name}");
        }
        let path = base.join("missing");
        assert!(guarded_path(&path, Some(&path), base).is_err());
        fs::write(&path, b"file").unwrap();
        assert!(guarded_path(&path, Some(&path), base).is_err());
    }

    #[test]
    fn custom_data_needs_an_ordinary_nonempty_marker_and_failure_only_warns() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("custom");
        let default = temp.path().join("other");
        fs::create_dir(&root).unwrap();
        let resolve = || guarded_path(&root, Some(&default), temp.path());
        assert!(resolve().is_err());
        fs::write(root.join("config.json"), b"{}").unwrap();
        fs::create_dir(root.join("conn")).unwrap();
        let mut report = Report::default();
        purge_data(&mut report, resolve());
        assert!(!report.data_removed);
        assert!(report.warnings[0].contains("目录缺少 RuShell 数据标记 .rushell-data，已跳过删除"));
        assert!(root.join("config.json").is_file());
        let marker = root.join(".rushell-data");
        fs::create_dir(&marker).unwrap();
        assert!(resolve().is_err());
        fs::remove_dir(&marker).unwrap();
        fs::write(&marker, b"").unwrap();
        assert!(resolve().is_err());
        fs::write(&marker, b"RuShell data directory\n").unwrap();
        let mut success = Report::default();
        purge_data(&mut success, resolve());
        assert!(success.data_removed);
        assert!(success.warnings.is_empty());
        assert!(!root.exists());
    }

    #[test]
    fn only_normalized_default_directory_is_exempt_even_with_custom_override() {
        let temp = tempfile::tempdir().unwrap();
        let default = temp.path().join("rushell");
        let neighbour = temp.path().join("rushell-other");
        fs::create_dir(&default).unwrap();
        fs::create_dir(&neighbour).unwrap();
        fs::write(default.join("legacy"), b"old").unwrap();
        assert!(guarded_path(&neighbour, Some(&default), temp.path()).is_err());
        let alias = temp.path().join("RuShell");
        assert!(guarded_path(&alias, Some(&default), temp.path()).is_ok());
        for custom in [None, Some(Path::new("  "))] {
            let result = data_directory(
                custom,
                Some(&default),
                &temp.path().join("app"),
                &temp.path().join("setup.exe"),
                &[],
            )
            .unwrap();
            assert_eq!(result, default);
        }
        let mut report = Report::default();
        purge_data(
            &mut report,
            guarded_path(&default, Some(&default), temp.path()),
        );
        assert!(report.data_removed);
        assert!(!default.exists());
        assert!(neighbour.exists());
    }

    #[test]
    fn redirected_root_ancestor_and_marker_are_refused() {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let real = base.join("real");
        let link = base.join("link");
        fs::create_dir_all(real.join("data")).unwrap();
        fs::write(real.join("data/.rushell-data"), b"RuShell data directory\n").unwrap();
        if let Err(e) = symlink_dir(&real, &link) {
            if e.raw_os_error() == Some(1314) {
                return;
            } // Missing SeCreateSymbolicLinkPrivilege.
            panic!("symlink_dir failed: {e}");
        }
        assert!(guarded_path(&link, Some(&link), base).is_err());
        assert!(guarded_path(&link.join("data"), None, base).is_err());
        symlink_file(real.join("data/.rushell-data"), real.join(".rushell-data")).unwrap();
        assert!(guarded_path(&real, None, base).is_err());
        assert!(real.join("data/.rushell-data").exists());
    }

    #[test]
    fn existing_java_client_is_protected_without_reserving_a_drive_path() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path().join("Client");
        fs::create_dir(&client).unwrap();
        fs::write(client.join("Client.jar"), b"jar").unwrap();
        assert!(validate_root(&client).is_err());
        assert!(validate_root(&client.join("subdir")).is_err());
        assert!(validate_root(&temp.path().join("RuShell")).is_ok());
    }

    #[test]
    fn payload_requires_the_rushell_client() {
        for files in [
            vec![],
            vec![Ok(("Other.exe".into(), vec![1]))],
            vec![Ok(("RuShell.exe".into(), vec![]))],
        ] {
            let bytes = payload::pack::encode(files).unwrap();
            let message = entries(&bytes).err().unwrap().to_string();
            assert!(message.contains("RuShell.exe"));
            assert!(message.contains("scripts/build_installer.ps1"));
        }
    }

    #[test]
    fn manifest_cannot_add_or_substitute_paths() {
        let bytes = payload::pack::encode([Ok((APP.into(), vec![1]))]).unwrap();
        let files = entries(&bytes).unwrap();
        let mut m = Manifest {
            product: PRODUCT.into(),
            version: VERSION.into(),
            installed_at: String::new(),
            files: vec![APP.to_string()],
        };
        assert!(verify_manifest(&m, &files).is_ok());
        m.product = "Other Client".into();
        assert!(verify_manifest(&m, &files).is_err());
        m.product = PRODUCT.into();
        for name in ["../outside", "notes.txt", "D:/Windows/system32/x"] {
            m.files = vec![name.to_owned()];
            assert!(verify_manifest(&m, &files).is_err());
        }
    }
}
