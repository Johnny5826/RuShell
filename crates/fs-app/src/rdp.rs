//! Remote Desktop connection files, Windows integration and tab lifecycle.
use crate::{
    app::{now_secs, RuShellApp},
    connection::{Status, TerminalTab},
    credentials::{saved_password, valid_endpoint},
    files::unique_name,
};
use fs_core::SessionConfig;
use zeroize::Zeroizing;

pub struct PendingRdp {
    pub session: SessionConfig,
    pub replace: Option<u64>,
    pub password: Option<Zeroizing<String>>,
    pub preview: bool,
}
use std::{
    ffi::OsString,
    fs,
    io::Write,
    ops::RangeInclusive,
    path::{Path, PathBuf},
    time::Instant,
};

mod page;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

pub const AUTO_LOGIN: &str = "rdp_auto_login";
pub const DEFAULT_WIDTH: i32 = 1920;
pub const DEFAULT_HEIGHT: i32 = 1080;
pub const WIDTH_RANGE: RangeInclusive<i32> = 640..=7680;
pub const HEIGHT_RANGE: RangeInclusive<i32> = 480..=4320;

pub fn auto_login(s: &SessionConfig) -> bool {
    s.extra
        .get(AUTO_LOGIN)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub(crate) fn dimensions(s: &SessionConfig) -> (i32, i32) {
    fn axis(n: i32, fallback: i32, range: RangeInclusive<i32>) -> i32 {
        if n <= 0 {
            fallback
        } else {
            n.clamp(*range.start(), *range.end())
        }
    }
    (
        axis(s.width, DEFAULT_WIDTH, WIDTH_RANGE),
        axis(s.height, DEFAULT_HEIGHT, HEIGHT_RANGE),
    )
}

pub fn resolution(s: &SessionConfig) -> String {
    if s.fullscreen {
        return "全屏".into();
    }
    let (w, h) = dimensions(s);
    let prefix = if s.custom_size { "自定义 " } else { "" };
    format!("{prefix}{w} × {h}")
}

fn single_line(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
        .collect()
}

pub fn rdp_file_text(session: &SessionConfig) -> String {
    let host = single_line(&session.host);
    let host = if host.contains(':') && !(host.starts_with('[') && host.ends_with(']')) {
        format!("[{host}]")
    } else {
        host
    };
    let user = single_line(&session.user_name);
    let (width, height) = dimensions(session);
    let port = session.port;
    let mode = if session.fullscreen { 2 } else { 1 };
    let drives = if session.drivestoredirect { "*" } else { "" };
    let network = u8::from(session.accelerate);
    let prompt = u8::from(!auto_login(session));
    let clipboard = u8::from(session.drivestoredirect);
    format!(
        "full address:s:{host}:{port}\r\n\
         username:s:{user}\r\n\
         screen mode id:i:{mode}\r\n\
         use multimon:i:0\r\n\
         desktopwidth:i:{width}\r\n\
         desktopheight:i:{height}\r\n\
         session bpp:i:32\r\n\
         compression:i:1\r\n\
         keyboardhook:i:2\r\n\
         displayconnectionbar:i:1\r\n\
         disable wallpaper:i:1\r\n\
         allow font smoothing:i:1\r\n\
         allow desktop composition:i:1\r\n\
         redirectclipboard:i:{clipboard}\r\n\
         redirectprinters:i:0\r\n\
         redirectcomports:i:0\r\n\
         redirectsmartcards:i:0\r\n\
         redirectposdevices:i:0\r\n\
         audiocapturemode:i:0\r\n\
         videoplaybackmode:i:1\r\n\
         authentication level:i:2\r\n\
         promptcredentialonce:i:1\r\n\
         prompt for credentials:i:{prompt}\r\n\
         enablecredsspsupport:i:1\r\n\
         remoteapplicationmode:i:0\r\n\
         negotiate security layer:i:1\r\n\
         drivestoredirect:s:{drives}\r\n\
         networkautodetect:i:{network}\r\n\
         bandwidthautodetect:i:{network}\r\n"
    )
}

pub fn rdp_file_bytes(session: &SessionConfig) -> Vec<u8> {
    std::iter::once(0xfeff)
        .chain(rdp_file_text(session).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn file_name(session: &SessionConfig) -> String {
    let mut id: String = session
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(200)
        .collect();
    if id.is_empty() {
        id.push_str("session");
    }
    // Device names are reserved even with an extension on Windows.
    let upper = id.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        || (upper.len() == 4
            && matches!(&upper[..3], "COM" | "LPT")
            && upper.as_bytes()[3].is_ascii_digit())
    {
        id.insert(0, '_');
    }
    format!("{id}.rdp")
}

pub fn rdp_file_path(root: &Path, session: &SessionConfig) -> PathBuf {
    root.join("rdp").join(file_name(session))
}

fn output_dir(root: &Path, subdir: &str) -> std::io::Result<PathBuf> {
    let dir = root.join(subdir);
    fs::create_dir_all(&dir)?;
    if dir.canonicalize()?.parent() != Some(root.canonicalize()?.as_path()) {
        return Err(std::io::Error::other("远程桌面文件目录超出数据目录"));
    }
    Ok(dir)
}

pub fn write_rdp_file(root: &Path, session: &SessionConfig) -> Result<PathBuf, String> {
    let dir = output_dir(root, "rdp").map_err(|e| e.to_string())?;
    let path = rdp_file_path(root, session);
    // Replace the directory entry atomically, without following existing file links.
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    file.write_all(&rdp_file_bytes(session))
        .map_err(|e| e.to_string())?;
    file.persist(&path).map_err(|e| e.error.to_string())?;
    Ok(path)
}

pub fn export_rdp_file(root: &Path, session: &SessionConfig) -> std::io::Result<PathBuf> {
    let dir = output_dir(root, "downloads")?;
    let name = unique_name(&file_name(session), |name| {
        dir.join(name).symlink_metadata().is_ok()
    });
    let path = dir.join(name);
    // Regenerate from the selected settings, never copy another tab's shared file.
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&rdp_file_bytes(session))?;
    file.persist_noclobber(&path)?;
    Ok(path)
}

pub trait CredentialStore {
    fn store(&mut self, targets: &[String], user: &str, password: &str) -> Result<(), String>;
    fn delete(&mut self, targets: &[String]) -> Result<(), String>;
}

pub struct SystemCredentialStore;

#[cfg(not(windows))]
impl CredentialStore for SystemCredentialStore {
    fn store(&mut self, _: &[String], _: &str, _: &str) -> Result<(), String> {
        Err("当前系统不支持 Windows 凭据管理器".into())
    }

    fn delete(&mut self, _: &[String]) -> Result<(), String> {
        Err("当前系统不支持 Windows 凭据管理器".into())
    }
}

pub fn credential_targets(host: &str, port: u16) -> Vec<String> {
    let host = single_line(host);
    let base = format!("TERMSRV/{host}");
    if port == 3389 {
        vec![base]
    } else {
        vec![base.clone(), format!("{base}:{port}")]
    }
}

fn redact_credential_error(mut error: String, password: Option<&str>) -> String {
    if let Some(password) = password.filter(|password| !password.is_empty()) {
        error = error.replace(password, "[已隐藏]");
    }
    error
}

fn store_credentials(
    session: &SessionConfig,
    password: &str,
    store: &mut dyn CredentialStore,
) -> Result<(), String> {
    let targets = credential_targets(&session.host, session.port);
    store
        .store(&targets, &single_line(&session.user_name), password)
        .map_err(|e| {
            format!(
                "写入凭据失败 · {}，请在 Windows 提示时输入",
                redact_credential_error(e, Some(password))
            )
        })
}

pub trait RdpChild {
    fn try_wait(&mut self) -> Result<Option<u32>, String>;
    fn kill(&mut self) -> Result<(), String>;
}

pub trait RdpLauncher {
    fn launch(&mut self, rdp_file: &Path) -> Result<Box<dyn RdpChild>, String>;
}

pub fn mstsc_command(rdp_file: &Path) -> (OsString, Vec<OsString>) {
    (
        OsString::from("mstsc.exe"),
        vec![rdp_file.as_os_str().to_owned()],
    )
}

pub struct SystemRdpLauncher;

#[cfg(windows)]
impl RdpChild for std::process::Child {
    fn try_wait(&mut self) -> Result<Option<u32>, String> {
        std::process::Child::try_wait(self)
            .map(|s| s.map(|code| code.code().unwrap_or_default() as u32))
            .map_err(|e| e.to_string())
    }

    fn kill(&mut self) -> Result<(), String> {
        std::process::Child::kill(self).map_err(|e| e.to_string())
    }
}

impl RdpLauncher for SystemRdpLauncher {
    fn launch(&mut self, rdp_file: &Path) -> Result<Box<dyn RdpChild>, String> {
        let (program, args) = mstsc_command(rdp_file);
        #[cfg(windows)]
        {
            std::process::Command::new(program)
                .args(args)
                .spawn()
                .map(|c| Box::new(c) as Box<dyn RdpChild>)
                .map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        {
            let _ = (program, args);
            Err("仅 Windows 支持启动远程桌面".into())
        }
    }
}

pub struct DemoRdpLauncher;
struct DemoChild;

impl RdpLauncher for DemoRdpLauncher {
    fn launch(&mut self, _: &Path) -> Result<Box<dyn RdpChild>, String> {
        Ok(Box::new(DemoChild))
    }
}

impl RdpChild for DemoChild {
    fn try_wait(&mut self) -> Result<Option<u32>, String> {
        Ok(None)
    }
    fn kill(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RdpPhase {
    Ready,
    Running,
    Exited(u32),
    Failed,
}

impl RdpPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "正在启动",
            Self::Running => "已启动",
            Self::Exited(_) => "已关闭",
            Self::Failed => "启动失败",
        }
    }
}

pub struct RdpTab {
    pub session: SessionConfig,
    pub phase: RdpPhase,
    pub rdp_file: PathBuf,
    pub child: Option<Box<dyn RdpChild>>,
    pub credential_note: String,
    pub error: Option<String>,
    pub launched_at: Option<Instant>,
    pub wait_error: bool,
}

impl Drop for RdpTab {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
        }
    }
}

impl TerminalTab {
    fn set_rdp_state(&mut self, phase: RdpPhase, error: Option<String>) {
        let Some(rdp) = &mut self.rdp else { return };
        rdp.phase = phase;
        rdp.error.clone_from(&error);
        self.error = error;
        self.status = match phase {
            RdpPhase::Ready => Status::Connecting,
            RdpPhase::Running => Status::Connected,
            RdpPhase::Exited(_) => Status::Disconnected,
            RdpPhase::Failed => Status::Error,
        };
    }

    pub fn poll_rdp(&mut self) -> bool {
        let Some(rdp) = &mut self.rdp else {
            return false;
        };
        let Some(child) = &mut rdp.child else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => {
                if rdp.wait_error {
                    rdp.wait_error = false;
                    self.set_rdp_state(RdpPhase::Running, None);
                }
                return true;
            }
            Ok(Some(code)) => {
                rdp.wait_error = false;
                rdp.child = None;
                self.set_rdp_state(
                    RdpPhase::Exited(code),
                    Some(format!("远程桌面已关闭（退出码 {code}）")),
                );
            }
            Err(e) => {
                // Keep ownership on a wait error so close/restart can still stop the process.
                rdp.wait_error = true;
                self.set_rdp_state(
                    RdpPhase::Failed,
                    Some(format!("检查远程桌面进程失败 · {e}")),
                );
                return true;
            }
        }
        false
    }

    pub fn stop_rdp(&mut self) -> bool {
        let Some(rdp) = &mut self.rdp else {
            return true;
        };
        let Some(child) = &mut rdp.child else {
            return true;
        };
        if let Err(e) = child.kill() {
            self.set_rdp_state(RdpPhase::Failed, Some(format!("关闭远程桌面失败 · {e}")));
            return false;
        }
        let code = child.try_wait().ok().flatten().unwrap_or_default();
        rdp.child = None;
        self.set_rdp_state(RdpPhase::Exited(code), Some("远程桌面已关闭".into()));
        true
    }
}

impl RuShellApp {
    pub(crate) fn cleanup_rdp_file(&mut self, path: &Path) {
        // Tabs opened before a directory switch still own paths in the old root.
        if path.parent() != Some(self.paths.root.join("rdp").as_path()) {
            return;
        }
        if self
            .tabs
            .iter()
            .filter_map(|tab| tab.rdp.as_ref())
            .any(|rdp| rdp.rdp_file == path)
        {
            return;
        }
        if !path.exists() {
            return;
        }
        // Check the directory again before deleting, just as we do before writing.
        let result = output_dir(&self.paths.root, "rdp").and_then(|_| fs::remove_file(path));
        if let Err(error) = result {
            if error.kind() != std::io::ErrorKind::NotFound {
                self.notify(format!("清理 .rdp 文件失败 · {error}"));
            }
        }
    }

    pub fn request_rdp_connection(&mut self, session: SessionConfig, replace: Option<u64>) {
        let password = if auto_login(&session) {
            match saved_password(&session, self.secrets.as_ref()) {
                Ok(value) => value.map(Zeroizing::new),
                Err(e) => {
                    self.notify(e);
                    return;
                }
            }
        } else {
            None
        };
        self.request_rdp_with_password(session, replace, password);
    }

    pub fn request_rdp_with_password(
        &mut self,
        mut session: SessionConfig,
        replace: Option<u64>,
        password: Option<Zeroizing<String>>,
    ) {
        session.host = single_line(&session.host);
        session.user_name = single_line(&session.user_name);
        if let Err(e) = valid_endpoint(&session) {
            self.notify(e);
            return;
        }
        let password = password.filter(|v| auto_login(&session) && !v.is_empty());
        if session.drivestoredirect || password.is_some() {
            self.pending_rdp = Some(PendingRdp {
                session,
                replace,
                password,
                preview: false,
            });
        } else {
            self.connect_rdp_with(session, replace, false, true);
        }
    }

    pub fn approve_rdp(&mut self, allow_persist: bool) {
        if let Some(pending) = self.pending_rdp.take() {
            if pending.preview {
                self.notify("授权演示结束，未启动远程桌面");
                return;
            }
            self.launch_rdp(pending, false, allow_persist);
        }
    }

    pub(crate) fn connect_rdp_with(
        &mut self,
        session: SessionConfig,
        replace: Option<u64>,
        demo: bool,
        allow_persist: bool,
    ) {
        self.launch_rdp(
            PendingRdp {
                session,
                replace,
                password: None,
                preview: false,
            },
            demo,
            allow_persist,
        );
    }

    // Keep the approved password bound to this request. Never re-read it after consent.
    fn launch_rdp(&mut self, pending: PendingRdp, demo: bool, allow_persist: bool) {
        let PendingRdp {
            mut session,
            replace,
            password,
            ..
        } = pending;
        let password = password.filter(|_| allow_persist && !demo && auto_login(&session));
        session.host = single_line(&session.host);
        session.user_name = single_line(&session.user_name);
        if let Err(e) = valid_endpoint(&session) {
            self.notify(e);
            return;
        }
        if let Some(previous) = self.tabs.iter_mut().find(|t| Some(t.id) == replace) {
            if !previous.stop_rdp() {
                return;
            }
        }
        let id = replace.unwrap_or_else(|| self.id());
        let mut tab = TerminalTab::new(id, session.clone(), &self.paths.download_dir, &[]);
        tab.demo = demo;
        let mut rdp = RdpTab {
            rdp_file: rdp_file_path(&self.paths.root, &session),
            session,
            phase: RdpPhase::Ready,
            child: None,
            credential_note: "尚未写入系统凭据".into(),
            error: None,
            launched_at: None,
            wait_error: false,
        };
        let mut launch_settings = rdp.session.clone();
        if password.is_none() {
            // A one-time connection must ask for input even if Windows already has TERMSRV.
            launch_settings
                .extra
                .insert(AUTO_LOGIN.into(), false.into());
        }
        let launch = write_rdp_file(&self.paths.root, &launch_settings)
            .map_err(|e| format!("无法保存 .rdp 文件 · {e}"))
            .and_then(|path| {
                rdp.credential_note = if demo {
                    "演示模式：未写入系统凭据".into()
                } else if let Some(password) = password.as_ref() {
                    match store_credentials(&rdp.session, password, self.credential_store.as_mut())
                    {
                        Ok(()) => "已写入 Windows 凭据管理器".into(),
                        Err(note) => {
                            // A stale same-name credential may still exist after a failed write.
                            launch_settings
                                .extra
                                .insert(AUTO_LOGIN.into(), false.into());
                            write_rdp_file(&self.paths.root, &launch_settings)
                                .map_err(|e| format!("无法要求 Windows 重新输入凭据 · {e}"))?;
                            note
                        }
                    }
                } else if rdp.session.is_legacy_encrypted_password() {
                    "旧密文不可用，将由 Windows 提示输入".into()
                } else if !allow_persist {
                    "仅本次连接，未写入 Windows 凭据".into()
                } else {
                    "未保存 Windows 凭据，将由 Windows 提示输入".into()
                };
                if demo {
                    DemoRdpLauncher.launch(&path)
                } else {
                    self.rdp_launcher.launch(&path)
                }
            });
        match launch {
            Ok(child) => {
                rdp.child = Some(child);
                rdp.launched_at = Some(Instant::now());
                if !tab.demo {
                    if let Some(mut saved) = self.store.find_session(&rdp.session.id).cloned() {
                        // Never persist the tab's one-off password when updating recents.
                        saved.access_time = (now_secs() * 1000.0) as i64;
                        tab.session.access_time = saved.access_time;
                        rdp.session.access_time = saved.access_time;
                        if let Err(e) = self.store.upsert_session(saved) {
                            self.notify(format!("无法保存最近访问时间 · {e}"));
                        }
                    }
                }
                tab.rdp = Some(rdp);
                tab.set_rdp_state(RdpPhase::Running, None);
            }
            Err(e) => {
                tab.rdp = Some(rdp);
                tab.set_rdp_state(RdpPhase::Failed, Some(format!("启动远程桌面失败 · {e}")));
            }
        }
        self.activate(tab, replace);
    }
}
