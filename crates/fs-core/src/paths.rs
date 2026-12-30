use crate::config::atomic_write_bytes;
use std::{
    env, fs,
    io::ErrorKind,
    path::{absolute, Path, PathBuf},
};

pub const DATA_MARKER: &str = ".rushell-data";
const LOCATION_FILE: &str = "data-location.txt";

pub fn read_data_location(anchor_dir: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(anchor_dir.join(LOCATION_FILE)).ok()?;
    let value = text.trim();
    let path = Path::new(value);
    (path.is_absolute() && !value.contains(['\0', '\r', '\n'])).then(|| path.to_owned())
}

fn same_directory(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

pub fn write_data_location(anchor_dir: &Path, target: Option<&Path>) -> Result<(), String> {
    let file = anchor_dir.join(LOCATION_FILE);
    if let Some(target) = target {
        let text = target.to_str().ok_or("数据目录路径必须是 UTF-8")?;
        if !target.is_absolute() || text.trim() != text || text.contains(['\0', '\r', '\n']) {
            return Err("数据目录必须是有效的绝对路径".into());
        }
        if !same_directory(anchor_dir, target) {
            return atomic_write_bytes(&file, text.as_bytes())
                .map_err(|e| format!("写入 {} 失败 · {e}", file.display()));
        }
    }
    match fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("删除 {} 失败 · {e}", file.display())),
    }
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub anchor_dir: PathBuf,
    pub location_file: PathBuf,
    pub root: PathBuf,
    pub conn_dir: PathBuf,
    pub config_path: PathBuf,
    pub known_hosts_path: PathBuf,
    pub assets_dir: PathBuf,
    pub download_dir: PathBuf,
}

impl AppPaths {
    pub fn data_dir_from_env() -> Option<PathBuf> {
        env::var_os("RUSHELL_DATA_DIR")
            .filter(|value| !value.to_string_lossy().trim().is_empty())
            .map(PathBuf::from)
    }

    pub fn resolve(data_dir_override: Option<&Path>) -> Self {
        let anchor = dirs::data_dir()
            .map(|p| p.join("rushell"))
            .unwrap_or_else(|| PathBuf::from("data"));
        Self::resolve_with_anchor(data_dir_override, &anchor)
    }

    pub fn resolve_with_anchor(data_dir_override: Option<&Path>, anchor_dir: &Path) -> Self {
        Self::resolve_sources(data_dir_override, Self::data_dir_from_env(), anchor_dir)
    }

    fn resolve_sources(
        data_dir_override: Option<&Path>,
        env_dir: Option<PathBuf>,
        anchor_dir: &Path,
    ) -> Self {
        let anchor_dir = absolute(anchor_dir).unwrap_or_else(|_| anchor_dir.to_owned());
        let root = data_dir_override
            .map(Path::to_path_buf)
            .or(env_dir)
            .or_else(|| read_data_location(&anchor_dir))
            .unwrap_or_else(|| anchor_dir.clone());
        let exe_assets = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("assets")))
            .filter(|p| p.is_dir());
        let env_assets = env::var_os("RUSHELL_ASSETS_DIR")
            .filter(|value| !value.to_string_lossy().trim().is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        let manifest_assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let cwd_assets = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let assets_dir = [
            exe_assets,
            env_assets,
            Some(manifest_assets),
            Some(cwd_assets.join("assets")),
        ]
        .into_iter()
        .flatten()
        .find(|path| path.is_dir())
        .unwrap_or_else(|| PathBuf::from("assets"));
        Self::for_root(
            &root,
            anchor_dir.join(LOCATION_FILE),
            anchor_dir,
            assets_dir,
        )
    }

    pub fn rebase(&self, root: &Path) -> Self {
        Self::for_root(
            root,
            self.location_file.clone(),
            self.anchor_dir.clone(),
            self.assets_dir.clone(),
        )
    }

    fn for_root(
        root: &Path,
        location_file: PathBuf,
        anchor_dir: PathBuf,
        assets_dir: PathBuf,
    ) -> Self {
        let root = absolute(root).unwrap_or_else(|_| root.to_owned());
        let config_path = root.join("config.json");
        // Resolving paths alone must not write a backup or infer a system Downloads folder.
        #[derive(serde::Deserialize)]
        struct Download {
            download_path: String,
        }
        let download_dir = fs::read(&config_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Download>(&bytes).ok())
            .filter(|d| !d.download_path.trim().is_empty())
            .map(|d| PathBuf::from(d.download_path))
            .unwrap_or_else(|| root.join("downloads"));
        Self {
            anchor_dir,
            location_file,
            conn_dir: root.join("conn"),
            known_hosts_path: root.join("known_hosts"),
            root,
            config_path,
            assets_dir,
            download_dir,
        }
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        for dir in [&self.root, &self.conn_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {}", dir.display(), e))?;
        }
        // A broken credentials backend must not block startup. The system store
        // performs its own validation and reports an unavailable backend to the UI.
        let _ = fs::create_dir_all(self.root.join("secrets"));
        let marker = self.root.join(DATA_MARKER);
        match fs::File::create_new(&marker) {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(b"RuShell data directory\n")
                    .map_err(|e| e.to_string())?;
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists && marker.is_file() => {}
            Err(e) => return Err(format!("{}: {e}", marker.display())),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn unavailable_secret_directory_does_not_prevent_loading_sessions() {
        let root = tempdir().unwrap();
        let paths = AppPaths::resolve_with_anchor(Some(root.path()), root.path());
        fs::write(root.path().join("secrets"), "unavailable").unwrap();
        paths.ensure_dirs().unwrap();
        assert!(paths.conn_dir.is_dir() && paths.root.join(DATA_MARKER).is_file());
        assert_eq!(
            fs::read(root.path().join("secrets")).unwrap(),
            b"unavailable"
        );
    }

    #[test]
    fn location_file_ignores_invalid_text_and_removal_is_idempotent() {
        let temp = tempdir().unwrap();
        let anchor = temp.path().join("anchor");
        let file = anchor.join(LOCATION_FILE);
        let target = temp.path().join("工作 目录");
        assert_eq!(read_data_location(&anchor), None);
        write_data_location(&anchor, None).unwrap();
        write_data_location(&anchor, Some(&target)).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), target.to_str().unwrap());
        assert!(write_data_location(&anchor, Some(Path::new("relative"))).is_err());
        assert_eq!(read_data_location(&anchor), Some(target.clone()));
        let next = temp.path().join("new");
        write_data_location(&anchor, Some(&next)).unwrap();
        assert_eq!(read_data_location(&anchor), Some(next));
        assert_eq!(fs::read_dir(&anchor).unwrap().count(), 1);
        fs::write(&file, format!("  {}\r\n", target.display())).unwrap();
        assert_eq!(read_data_location(&anchor), Some(target));
        for invalid in [b"".as_slice(), b" \r\n", b"relative", b"\xff\xfe"] {
            fs::write(&file, invalid).unwrap();
            assert_eq!(read_data_location(&anchor), None);
        }
        write_data_location(&anchor, Some(&anchor)).unwrap();
        assert!(!file.exists());
        write_data_location(&anchor, None).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(write_data_location(&anchor, Some(temp.path())).is_err());
        assert!(file.is_dir());
        assert_eq!(fs::read_dir(&anchor).unwrap().count(), 1);
    }

    #[test]
    fn resolution_prefers_argument_then_environment_then_pointer_then_anchor() {
        let temp = tempdir().unwrap();
        let anchor = temp.path().join("anchor");
        let selected = temp.path().join("selected");
        let env = temp.path().join("env");
        let arg = temp.path().join("arg");
        let resolve = |arg, env| AppPaths::resolve_sources(arg, env, &anchor).root;
        assert_eq!(resolve(None, None), anchor);
        write_data_location(&anchor, Some(&selected)).unwrap();
        assert_eq!(resolve(None, None), selected);
        assert_eq!(resolve(None, Some(env.clone())), env);
        assert_eq!(resolve(Some(&arg), Some(env)), arg);
        write_data_location(&anchor, None).unwrap();
        assert_eq!(resolve(None, None), anchor);
    }

    #[test]
    fn rebase_preserves_anchor_and_assets_and_reads_only_target_download_setting() {
        let temp = tempdir().unwrap();
        let anchor = temp.path().join("anchor");
        let paths = AppPaths::resolve_with_anchor(Some(&anchor), &anchor);
        let root = temp.path().join("target");
        fs::create_dir(&root).unwrap();
        let config = root.join("config.json");
        for text in [r#"{}"#, r#"{"download_path":" "}"#] {
            fs::write(&config, text).unwrap();
            assert_eq!(paths.rebase(&root).download_dir, root.join("downloads"));
        }
        let downloads = temp.path().join("custom");
        fs::write(
            &config,
            serde_json::json!({"download_path": downloads}).to_string(),
        )
        .unwrap();
        let next = paths.rebase(&root);
        assert_eq!(next.anchor_dir, anchor);
        assert_eq!(next.location_file, anchor.join(LOCATION_FILE));
        assert_eq!(next.assets_dir, paths.assets_dir);
        assert_eq!(next.conn_dir, root.join("conn"));
        assert_eq!(next.config_path, config);
        assert_eq!(next.known_hosts_path, root.join("known_hosts"));
        assert_eq!(next.download_dir, downloads);
    }
}
