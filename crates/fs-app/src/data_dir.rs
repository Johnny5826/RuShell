use crate::{app::RuShellApp, credentials::Form};
use fs_core::{config::try_load_config, save_config, write_data_location, AppConfig, SessionStore};
use std::{
    fs,
    io::{self, ErrorKind},
    path::{absolute, Path, PathBuf},
};
use tempfile::NamedTempFile;

pub struct DataDirDialog {
    pub target: PathBuf,
    pub existing: bool,
    pub migrate: bool,
    pub preview: bool,
}

fn at(path: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{} · {e}", path.display())
}

// Resolve the existing prefix as well, so a junction cannot hide a new child of the old root.
fn physical_path(path: &Path) -> Result<PathBuf, String> {
    for parent in path.ancestors() {
        match parent.canonicalize() {
            Ok(real) => return Ok(real.join(path.strip_prefix(parent).unwrap())),
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(at(parent)(e)),
        }
    }
    Err(format!("无法定位目录 {}", path.display()))
}

#[cfg(windows)]
fn system_directory(path: &Path) -> bool {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    if fs::canonicalize(windows).is_ok_and(|dir| path.starts_with(dir)) {
        return true;
    }
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"]
        .into_iter()
        .filter_map(std::env::var_os)
        .any(|p| fs::canonicalize(p).is_ok_and(|dir| path == dir))
}

fn validate(current: &Path, target: &Path) -> Result<PathBuf, String> {
    let target = absolute(target).map_err(at(target))?;
    let real = physical_path(&target)?;
    let current = current.canonicalize().map_err(at(current))?;
    if real == current {
        return Err("当前已是该数据目录".into());
    }
    if real.starts_with(&current) {
        return Err("不能选择当前数据目录的子目录".into());
    }
    if real.parent().is_none() {
        return Err("不能选择磁盘根目录".into());
    }
    #[cfg(windows)]
    if system_directory(&real) {
        return Err("不能选择系统目录".into());
    }
    if ["conn", "rdp", "downloads", "secrets"]
        .iter()
        .any(|dir| current.starts_with(real.join(dir)))
    {
        return Err("目标数据目录与当前目录重叠".into());
    }
    if target.try_exists().map_err(at(&target))? && !target.is_dir() {
        return Err("目标路径不是文件夹".into());
    }
    Ok(target)
}

// Only traverse ordinary entries. Reject links in either tree, including NTFS junctions.
fn entry(path: &Path) -> io::Result<Option<fs::Metadata>> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(format!(
                "数据目录包含重解析点 · {}",
                path.display()
            )));
        }
    }
    if !meta.is_file() && !meta.is_dir() {
        return Err(io::Error::other(format!(
            "不支持链接或特殊文件 · {}",
            path.display()
        )));
    }
    Ok(Some(meta))
}

fn has_data(root: &Path) -> io::Result<bool> {
    let config = entry(&root.join("config.json"))?;
    if config
        .as_ref()
        .is_some_and(|m| !m.is_file() || m.permissions().readonly())
    {
        return Err(io::Error::other("目标配置文件不可写"));
    }
    let mut existing = config.is_some();
    let secrets = root.join("secrets");
    if entry(&secrets)?.is_some() {
        existing |= fs::read_dir(&secrets)?.next().transpose()?.is_some();
    }
    entry(&root.join(fs_core::DATA_MARKER))?;
    entry(&root.join("transfers.json"))?;
    let conn = root.join("conn");
    if entry(&conn)?.is_some() {
        let mut stack = vec![conn];
        while let Some(dir) = stack.pop() {
            for item in fs::read_dir(dir)? {
                let path = item?.path();
                if entry(&path)?.is_some_and(|m| m.is_dir()) {
                    stack.push(path);
                } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    existing |= name.eq_ignore_ascii_case("folder.json")
                        || name.ends_with("_connect_config.json");
                }
            }
        }
    }
    Ok(existing)
}

fn copy_file(source: &Path, dest: &Path) -> io::Result<()> {
    if let Some(meta) = entry(dest)? {
        if !meta.is_file() {
            return Err(io::Error::other(format!(
                "目标不是文件 · {}",
                dest.display()
            )));
        }
        return Ok(());
    }
    let mut temp = NamedTempFile::new_in(dest.parent().unwrap())?;
    io::copy(&mut fs::File::open(source)?, &mut temp)?;
    temp.as_file().sync_all()?;
    match temp.persist_noclobber(dest) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e.error),
    }
}

fn copy_tree(source: &Path, dest: &Path, rdp_only: bool) -> io::Result<()> {
    if entry(source)?.is_none() {
        return Ok(());
    }
    let mut stack = vec![(source.to_owned(), dest.to_owned())];
    while let Some((from, to)) = stack.pop() {
        if entry(&to)?.is_none() {
            fs::create_dir(&to)?;
        } else if !to.is_dir() {
            return Err(io::Error::other(format!("目标不是目录 · {}", to.display())));
        }
        for child in fs::read_dir(from)? {
            let child = child?;
            let path = child.path();
            let dest = to.join(child.file_name());
            if entry(&path)?.is_some_and(|m| m.is_dir()) {
                stack.push((path, dest));
            } else if !rdp_only
                || path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("rdp"))
            {
                copy_file(&path, &dest)?;
            }
        }
    }
    Ok(())
}

impl RuShellApp {
    pub fn request_data_dir(&mut self, target: &Path) {
        let dialog = validate(&self.paths.root, target).and_then(|target| {
            let existing = has_data(&target).map_err(at(&target))?;
            Ok(DataDirDialog {
                target,
                existing,
                migrate: !existing,
                preview: false,
            })
        });
        match dialog {
            Ok(dialog) => {
                self.toast = None;
                self.data_dir_dialog = Some(dialog);
            }
            Err(e) => self.notify(e),
        }
    }

    fn copy_data(&self, target: &Path) -> io::Result<()> {
        let old = &self.paths;
        if entry(&old.known_hosts_path)?.is_some() {
            copy_file(&old.known_hosts_path, &target.join("known_hosts"))?;
        }
        copy_tree(&old.root.join("secrets"), &target.join("secrets"), false)?;
        let transfers = old.root.join("transfers.json");
        if entry(&transfers)?.is_some() {
            copy_file(&transfers, &target.join("transfers.json"))?;
        }
        copy_tree(&old.root.join("rdp"), &target.join("rdp"), true)?;
        copy_tree(&old.conn_dir, &target.join("conn"), false)
    }

    fn migrate_config(&self, target: &Path) -> Result<(), String> {
        let source = &self.paths.config_path;
        let dest = target.join("config.json");
        let mut config = if let Some(pending) = self.pending_config() {
            pending
        } else if entry(source).map_err(at(source))?.is_some() {
            let saved = try_load_config(source).map_err(|e| format!("读取当前配置失败 · {e}"))?;
            // Preserve the original bytes unless the implicit downloads folder has to move.
            if Path::new(&saved.download_path) != self.paths.root.join("downloads") {
                return copy_file(source, &dest).map_err(at(&dest));
            }
            saved
        } else {
            self.config_snapshot()
        };
        if Path::new(&config.download_path) == self.paths.root.join("downloads") {
            config.download_path = target.join("downloads").to_string_lossy().into_owned();
        }
        save_new_config(&dest, &config)
    }

    pub fn switch_data_dir(&mut self, target: &Path, migrate: bool) -> Result<String, String> {
        let target = validate(&self.paths.root, target)?;
        fs::create_dir_all(&target).map_err(at(&target))?;
        let existing = has_data(&target).map_err(at(&target))?;
        let migrate = migrate && !existing;
        let conn = target.join("conn");
        fs::create_dir_all(&conn).map_err(at(&conn))?;
        for dir in [&target, &conn] {
            NamedTempFile::new_in(dir).map_err(at(dir))?;
        }
        if migrate {
            self.copy_data(&target)
                .map_err(|e| format!("复制数据失败 · {e}"))?;
            self.migrate_config(&target)?;
        }
        let mut paths = self.paths.rebase(&target);
        let new_config = !paths
            .config_path
            .try_exists()
            .map_err(at(&paths.config_path))?;
        let mut config = if !new_config {
            try_load_config(&paths.config_path).map_err(|e| format!("读取目标配置失败 · {e}"))?
        } else {
            AppConfig {
                bg_img_enable: false,
                ..Default::default()
            }
        };
        let fallback = Self::prepare_download(&mut paths, &mut config)?;
        paths.ensure_dirs()?;
        let mut store = SessionStore::load(&paths.conn_dir)?;
        #[cfg(not(test))]
        let new_secrets = crate::credentials::open_secrets(&paths.root);
        #[cfg(not(test))]
        let secrets = new_secrets.as_ref();
        #[cfg(test)]
        let secrets = self.secrets.as_ref();
        let migration = crate::credentials::migrate_legacy_credentials(&mut store, secrets);
        if new_config {
            save_new_config(&paths.config_path, &config)?;
        }

        // Commit last. No fallible operation may follow the pointer update.
        write_data_location(&paths.anchor_dir, Some(&target))?;
        self.paths = paths;
        self.store = store;
        #[cfg(not(test))]
        {
            self.secrets = new_secrets;
        }
        self.config = config;
        self.background = Default::default();
        self.apply_settings();
        self.reload_failures();
        self.search.clear();
        self.selected.clear();
        self.drafts = vec![Form::default()];
        self.active = self.active.min(self.tabs.len());
        self.quick_dialog = false;
        self.send_all = false;
        self.data_dir_dialog = None;
        self.scroll_to_tab = true;

        let detail = if existing {
            "已切换到已有数据目录"
        } else if migrate {
            "已复制现有会话与配置"
        } else {
            "未迁移旧数据"
        };
        let mut message = format!("数据目录已更改为 {}，{detail}", target.display());
        if fallback {
            message.push_str("。原下载目录不可用，已使用新目录下的 downloads");
        }
        if let Some(first) = migration.first() {
            message.push_str(&format!("。{} 条凭据警告 · {first}", migration.len()));
        }
        if !self.store.warnings.is_empty() {
            message.push_str(&format!(
                "。有 {} 个会话文件无法读取",
                self.store.warnings.len()
            ));
        }
        Ok(message)
    }
}

fn save_new_config(dest: &Path, config: &AppConfig) -> Result<(), String> {
    let tmp = NamedTempFile::new_in(dest.parent().unwrap())
        .map_err(at(dest))?
        .into_temp_path();
    save_config(&tmp, config)?;
    tmp.persist_noclobber(dest)
        .map_err(|e| format!("保存目标配置失败 · {}", e.error))
}
