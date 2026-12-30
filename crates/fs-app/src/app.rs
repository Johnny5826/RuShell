use crate::background::Background;
use crate::{
    connection::{Status, TerminalTab},
    credentials::Form,
    data_dir::DataDirDialog,
    rdp::{CredentialStore, RdpLauncher, SystemCredentialStore, SystemRdpLauncher},
};
use fs_core::{
    load_builtin_themes, load_config, save_config, AppConfig, AppPaths, FolderConfig, QuickCommand,
    SessionConfig, SessionStore, TerminalTheme,
};
use fs_panels::MonitorData;
use fs_ui_kit::IconCache;
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Default, Debug, PartialEq)]
pub struct AppArgs {
    pub data_dir: Option<PathBuf>,
    pub demo: bool,
    pub demo_rdp: bool,
    pub demo_rdp_edit: bool,
    pub help: bool,
    pub demo_view: Option<String>,
    pub demo_connect: bool,
}
impl AppArgs {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--help" | "-h" => out.help = true,
                "--demo" => out.demo = true,
                "--demo-connect" => out.demo_connect = true,
                "--demo-view" => {
                    let view = args.next().ok_or("--demo-view 缺少页面")?;
                    match view.as_str() {
                        "quick" | "quick-new" | "quick-rdp" | "sessions" | "editor"
                        | "password" => {}
                        "monitor" | "files" | "settings" | "data-dir" | "host-key"
                        | "known-hosts" | "rdp-consent" | "data-security" | "quick-param" => {
                            out.demo = true
                        }
                        "rdp" | "rdp-edit" => {
                            out.demo_rdp = true;
                            out.demo_rdp_edit = view == "rdp-edit";
                        }
                        _ => return Err("未知演示页面，请用 --help 查看用法".into()),
                    }
                    out.demo_view = Some(view);
                }
                "--demo-rdp" => out.demo_rdp = true,
                "--demo-rdp-edit" => {
                    out.demo_rdp = true;
                    out.demo_rdp_edit = true;
                }
                "--data-dir" => {
                    let path = args
                        .next()
                        .filter(|p| !p.is_empty() && !p.starts_with("--"))
                        .ok_or_else(|| format!("{arg} 缺少目录"))?;
                    out.data_dir = Some(path.into());
                }
                _ => return Err("未知参数，请用 --help 查看用法".into()),
            }
        }
        Ok(out)
    }
}
pub fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
pub fn restored_position(
    pos: (f32, f32),
    width: f32,
    monitor: Option<(f32, f32)>,
) -> Option<(f32, f32)> {
    let (w, h) = monitor?;
    (pos != (0., 0.)
        && w.is_finite()
        && h.is_finite()
        && w >= 100.
        && h >= 100.
        && (100. - width..=w - 100.).contains(&pos.0)
        && (-8.0..=h - 100.).contains(&pos.1))
    .then_some(pos)
}
pub enum Confirm {
    Quit,
    Close(u64),
    Session(String),
    Folder(String),
    Command(usize, usize),
    ClearSecrets,
}
pub struct RuShellApp {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub store: SessionStore,
    pub secrets: Box<dyn fs_security::SecretStore>,
    pub pending_host_keys: VecDeque<crate::connection::HostKeyPrompt>,
    pub pending_rdp: Option<crate::rdp::PendingRdp>,
    pub failed_transfers: Vec<crate::files::FailedTransfer>,
    pub known_hosts: Option<Result<Vec<fs_ssh::KnownHostEntry>, String>>,
    pub themes: Vec<TerminalTheme>,
    pub theme_index: usize,
    pub fonts: Vec<String>,
    pub icons: IconCache,
    pub background: Background,
    pub shade: u8,
    pub tabs: Vec<TerminalTab>,
    pub rdp_launcher: Box<dyn RdpLauncher>,
    pub credential_store: Box<dyn CredentialStore>,
    pub active: usize,
    next_id: u64,
    pub drafts: Vec<Form>,
    pub quick_dialog: bool,
    pub focus_terminal: bool,
    pub scroll_to_tab: bool,
    pub show_sessions: bool,
    pub sessions_width: f32,
    pub show_bottom: bool,
    pub send_all: bool,
    pub idle_monitor: MonitorData,
    pub search: String,
    pub selected: String,
    pub expanded: HashSet<String>,
    pub settings: bool,
    pub inventory: Option<crate::security::Inventory>,
    pub data_dir_dialog: Option<DataDirDialog>,
    pub help: bool,
    pub system_info: bool,
    pub editor: Option<Form>,
    pub password: Option<(SessionConfig, String, bool, Option<u64>)>,
    pub folder: Option<FolderConfig>,
    pub quick_input: Option<(String, zeroize::Zeroizing<String>)>,
    pub command_editor: Option<(usize, Option<usize>, QuickCommand)>,
    pub confirm: Option<Confirm>,
    pub quit: bool,
    pub toast: Option<(String, Instant)>,
    dirty: Option<Instant>,
}
impl RuShellApp {
    pub fn load(args: AppArgs) -> Result<Self, String> {
        let demo_rdp = args.demo_rdp || args.demo_rdp_edit;
        let explicit_data_dir = args.data_dir.is_some() || AppPaths::data_dir_from_env().is_some();
        let demo_data_dir =
            if (demo_rdp || args.demo_view.is_some() || args.demo_connect) && !explicit_data_dir {
                let path =
                    std::env::temp_dir().join(format!("rushell-demo-rdp-{}", std::process::id()));
                Some(path)
            } else {
                None
            };
        let data_dir = args.data_dir.as_deref().or(demo_data_dir.as_deref());
        let mut paths = AppPaths::resolve(data_dir);
        if args.demo_view.as_deref() == Some("data-security") {
            // The inventory screenshot must not read or expose the user's actual directory pointer.
            paths =
                AppPaths::resolve_with_anchor(Some(&paths.root), &paths.root.join("demo-anchor"));
        }
        Self::load_from_paths(args, paths)
    }

    pub(crate) fn load_from_paths(args: AppArgs, mut paths: AppPaths) -> Result<Self, String> {
        paths.ensure_dirs()?;
        let mut store = SessionStore::load(&paths.conn_dir)?;
        let secrets = crate::credentials::open_secrets(&paths.root);
        let migration =
            crate::credentials::migrate_legacy_credentials(&mut store, secrets.as_ref());
        let mut config = load_config(&paths.config_path);
        if !paths.config_path.is_file() {
            config.bg_img_enable = false;
        }
        let fallback = Self::prepare_download(&mut paths, &mut config)?;
        let themes = load_builtin_themes(&paths.assets_dir);
        let mut fonts = std::fs::read_dir(paths.assets_dir.join("fonts"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|f| {
                f.path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf"))
            })
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        fonts.sort();
        let icons = IconCache::new(paths.assets_dir.join("icons"));
        let mut app = Self {
            paths,
            config,
            store,
            secrets,
            pending_host_keys: VecDeque::new(),
            pending_rdp: None,
            failed_transfers: vec![],
            known_hosts: None,
            themes,
            theme_index: 0,
            fonts,
            icons,
            background: Background::default(),
            shade: 0,
            tabs: Vec::new(),
            rdp_launcher: Box::new(SystemRdpLauncher),
            credential_store: Box::new(SystemCredentialStore),
            active: 0,
            next_id: 1,
            drafts: vec![Form::default()],
            quick_dialog: false,
            focus_terminal: true,
            scroll_to_tab: false,
            show_sessions: false,
            sessions_width: 0.0,
            show_bottom: true,
            send_all: false,
            idle_monitor: MonitorData::new(),
            search: String::new(),
            selected: String::new(),
            expanded: HashSet::new(),
            settings: false,
            inventory: None,
            data_dir_dialog: None,
            help: false,
            system_info: false,
            editor: None,
            password: None,
            folder: None,
            quick_input: None,
            command_editor: None,
            confirm: None,
            quit: false,
            toast: None,
            dirty: None,
        };
        app.apply_settings();
        app.reload_failures();
        if fallback {
            app.notify("原下载目录不可用，已使用数据目录下的 downloads。");
        }
        if args.demo {
            app.add_demo(None);
        }
        if args.demo_rdp || args.demo_rdp_edit {
            let session =
                SessionConfig::new_rdp("root", "演示工作站", "192.168.10.20", "Administrator");
            app.connect_rdp_with(session, None, true, false);
            if args.demo_rdp_edit {
                app.edit_rdp_tab();
            }
        }
        if let Some(view) = args.demo_view {
            app.demo_view(&view)?;
        }
        if args.demo_connect {
            let session = SessionConfig::new("root", "SSH 回环测试", "127.0.0.1", 2222, "demo");
            app.connect_ssh(
                session,
                None,
                fs_ssh::SshAuth::Password("demo".into()),
                fs_ssh::HostKeyPolicy::AcceptNew,
            );
        }
        if !app.store.warnings.is_empty() {
            app.notify(format!(
                "有 {} 个会话文件无法读取",
                app.store.warnings.len()
            ));
        }
        if let Some(first) = migration.first() {
            app.notify(format!("{} 条凭据警告 · {first}", migration.len()));
        } else if !app.secrets.available() {
            app.notify("系统凭据存储不可用，无法保存密码或私钥口令");
        }
        Ok(app)
    }
    pub(crate) fn prepare_download(
        paths: &mut AppPaths,
        config: &mut AppConfig,
    ) -> Result<bool, String> {
        let fallback = std::fs::create_dir_all(&paths.download_dir).is_err();
        if fallback {
            paths.download_dir = paths.root.join("downloads");
            std::fs::create_dir_all(&paths.download_dir)
                .map_err(|e| format!("无法创建下载目录 · {e}"))?;
        }
        config.download_path = paths.download_dir.to_string_lossy().into();
        Ok(fallback)
    }

    pub(crate) fn apply_settings(&mut self) {
        self.dirty = None;
        self.expanded = self
            .store
            .folders()
            .iter()
            .filter(|f| matches!(f.parent_id.as_str(), "" | "root"))
            .map(|f| f.id.clone())
            .collect();
        let config = &mut self.config;
        self.theme_index = self
            .themes
            .iter()
            .position(|t| t.name == config.theme)
            .or_else(|| self.themes.iter().position(|t| t.name == "Default"))
            .unwrap_or_default();
        config.theme = self.themes[self.theme_index].name.clone();
        if !self.fonts.contains(&config.en_font_name) {
            config.en_font_name = "DejaVuSansMono.ttf".into();
        }
        if !matches!(
            config.bg_img.as_str(),
            "bg1.jpg" | "bg2.jpg" | "bg3.jpg" | "bg4.jpg" | "bg5.jpg"
        ) {
            config.bg_img = "bg1.jpg".into();
        }
        config.font_size = config.font_size.clamp(8.0, 24.0);
        config.bg_img_blur_level = config.bg_img_blur_level.clamp(0, 10);
        if config.quick_commands.is_empty() {
            config.quick_commands.push(Default::default());
        }
        let l = &mut config.layout;
        l.window_bounds_width = l.window_bounds_width.clamp(1024.0, 16384.0);
        l.window_bounds_height = l.window_bounds_height.clamp(640.0, 8192.0);
        l.left_side_width = if l.left_side_width < 160.0 {
            197.0
        } else {
            l.left_side_width.min(320.0)
        };
        self.show_bottom = l
            .extra
            .get("show_bottom")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        self.sessions_width = (l
            .extra
            .get("sessions_width")
            .and_then(|v| v.as_f64())
            .unwrap_or(230.0) as f32)
            .clamp(200.0, 360.0);
        self.shade = config
            .extra
            .get("bg_shade")
            .and_then(|v| v.as_u64())
            .unwrap_or(20)
            .min(50) as u8;
        self.idle_monitor.set_cmd_history(&config.cmd_history);
        for tab in &mut self.tabs {
            tab.monitor.set_cmd_history(&config.cmd_history);
        }
    }
    pub fn tick(&mut self) -> bool {
        let changed = self.pump_events();
        if self
            .dirty
            .is_some_and(|when| when.elapsed() >= Duration::from_millis(350))
        {
            self.save();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, when)| when.elapsed() >= Duration::from_secs(4))
        {
            self.toast = None;
            return true;
        }
        changed || (self.config.bg_img_enable && self.background.pending())
    }

    pub(crate) fn poll_delay_ms(&self) -> u64 {
        if (self.config.bg_img_enable && self.background.pending())
            || self
                .tabs
                .iter()
                .any(|tab| tab.rdp.is_none() && tab.connection.is_some())
        {
            40
        } else if self
            .tabs
            .iter()
            .any(|tab| !tab.demo && tab.rdp.as_ref().is_some_and(|rdp| rdp.child.is_some()))
        {
            200
        } else {
            220
        }
    }
    pub fn needs_confirmation(&self) -> bool {
        self.config.confirm_close
            && self.tabs.iter().any(|t| {
                !t.demo
                    && (matches!(t.status, Status::Connecting | Status::Connected)
                        || t.rdp.as_ref().is_some_and(|r| r.child.is_some()))
            })
    }
    pub fn shutdown(&mut self) {
        for i in (0..self.tabs.len()).rev() {
            self.remove_tab(i);
        }
        self.save();
        self.quit = true;
    }
    pub fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    pub fn current(&self) -> Option<&TerminalTab> {
        self.tabs.get(self.active)
    }
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }
    pub fn changed(&mut self) {
        self.dirty = Some(Instant::now());
    }
    pub(crate) fn pending_config(&self) -> Option<AppConfig> {
        self.dirty.map(|_| self.config_snapshot())
    }
    pub(crate) fn config_snapshot(&self) -> AppConfig {
        let mut config = self.config.clone();
        config
            .layout
            .extra
            .insert("sessions_width".into(), self.sessions_width.into());
        config
            .layout
            .extra
            .insert("show_bottom".into(), self.show_bottom.into());
        config.extra.insert("bg_shade".into(), self.shade.into());
        config
    }
    pub fn save(&mut self) {
        self.config = self.config_snapshot();
        if let Err(e) = save_config(&self.paths.config_path, &self.config) {
            self.notify(format!("保存配置失败 · {e}"));
        }
        self.dirty = None;
    }
    pub fn tab_count(&self) -> usize {
        self.tabs.len() + self.drafts.len()
    }
    pub fn quick_open(&self) -> bool {
        self.active >= self.tabs.len()
    }
    pub fn quick_dialog_open(&self) -> bool {
        self.quick_dialog && self.quick_open()
    }
    pub fn open_quick_dialog(&mut self) {
        if self.modal() {
            return;
        }
        if let Some(form) = self.form_mut(false) {
            *form = Form::default();
            self.selected.clear();
            self.toast = None;
            self.quick_dialog = true;
        }
    }
    pub fn close_quick_dialog(&mut self) {
        if self.quick_dialog {
            self.quick_dialog = false;
            self.password = None;
            if let Some(form) = self.form_mut(false) {
                *form = Form::default();
            }
        }
    }
    pub fn select_tab(&mut self, index: usize) {
        self.close_quick_dialog();
        if index == self.tab_count() {
            self.drafts.push(Form::default());
        }
        self.active = index.min(self.tab_count() - 1);
        self.focus_terminal = self.current().is_some_and(|t| t.rdp.is_none());
        self.scroll_to_tab = true;
    }
    pub fn close_tab(&mut self, index: usize) {
        if let Some(t) = self.tabs.get(index) {
            if self.config.confirm_close
                && !t.demo
                && matches!(t.status, Status::Connected | Status::Connecting)
            {
                self.confirm = Some(Confirm::Close(t.id));
                return;
            }
        }
        self.remove_tab(index);
    }
    pub fn remove_tab(&mut self, index: usize) {
        if index >= self.tab_count() {
            return;
        }
        self.close_quick_dialog();
        if index < self.tabs.len() {
            if self.tabs[index].rdp.is_some() {
                if !self.tabs[index].stop_rdp() {
                    self.select_tab(index);
                    return;
                }
            } else {
                let id = self.tabs[index].id;
                self.pending_host_keys.retain(|p| p.tab_id != id);
                self.tabs[index].end(Status::Disconnected, "已关闭".into());
            }
            self.flush_failures();
            let removed = self.tabs.remove(index);
            if let Some(rdp) = &removed.rdp {
                self.cleanup_rdp_file(&rdp.rdp_file);
            }
        } else {
            self.drafts.remove(index - self.tabs.len());
        }
        let next = if index < self.active {
            self.active - 1
        } else {
            self.active
        };
        self.select_tab(next.min(self.tab_count().saturating_sub(1)));
    }
    pub fn modal(&self) -> bool {
        self.settings
            || !self.pending_host_keys.is_empty()
            || self.pending_rdp.is_some()
            || self.known_hosts.is_some()
            || self.inventory.is_some()
            || self.pending_conflict().is_some()
            || self.data_dir_dialog.is_some()
            || self.help
            || self.system_info
            || self.editor.is_some()
            || self.password.is_some()
            || self.quick_dialog_open()
            || self.folder.is_some()
            || self.quick_input.is_some()
            || self.command_editor.is_some()
            || self.confirm.is_some()
    }
}
