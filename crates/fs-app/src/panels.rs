//! Per-connection views. Replacing a tab drops its subscriptions and its GPUI state.
use crate::{
    connection::{Status, TerminalTab},
    view::AppView,
};
use fs_panels::{
    FileAction, FileManagerView, MonitorPanel, MonitorSidebar, SidebarAction, TerminalEvent,
    TerminalStyle, TerminalView,
};
use fs_ssh::BackendCommand;
use fs_term::Terminal;
use fs_ui_kit::mono_font;
use gpui::{prelude::*, *};

pub struct Panels {
    pub terminal: Entity<TerminalView>,
    pub files: Entity<FileManagerView>,
    pub sidebar: Entity<MonitorSidebar>,
    pub details: Entity<MonitorPanel>,
    style: TerminalStyle,
    local: std::path::PathBuf,
    file_events: Subscription,
    _events: Vec<Subscription>,
}
fn file_binding(
    id: u64,
    files: &Entity<FileManagerView>,
    cx: &mut Context<AppView>,
) -> Subscription {
    cx.subscribe(files, move |view, _, e: &FileAction, cx| {
        if let Some(t) = view.model.tabs.iter_mut().find(|t| t.id == id) {
            t.file_action_with_policy(e.clone(), &view.model.config.transfer_conflict_policy);
            cx.notify();
        }
    })
}
impl Panels {
    fn new(tab: &TerminalTab, style: &TerminalStyle, cx: &mut Context<AppView>) -> Self {
        let id = tab.id;
        let out = &tab.terminal;
        let terminal = cx.new(|cx| {
            TerminalView::new(
                Terminal::new(out.cols, out.rows, 5000, out.encoding),
                style.clone(),
                cx,
            )
        });
        let files = cx.new(|cx| FileManagerView::new(tab.files.local_dir.clone(), cx));
        let sidebar = cx.new(|cx| MonitorSidebar::new(&tab.monitor.cmd_history, cx));
        let details = cx.new(MonitorPanel::new);
        let file_events = file_binding(id, &files, cx);
        let events = vec![
            cx.subscribe(&terminal, move |v, _, event: &TerminalEvent, cx| {
                let Some(tab) = v.model.tabs.iter_mut().find(|t| t.id == id) else {
                    return;
                };
                match event {
                    TerminalEvent::Input(bytes) => {
                        tab.input(bytes.clone());
                    }
                    TerminalEvent::Resize { cols, rows } => {
                        if (*cols, *rows) == (tab.terminal.cols, tab.terminal.rows) {
                            return;
                        }
                        tab.terminal.cols = *cols;
                        tab.terminal.rows = *rows;
                        if !tab.demo && tab.shell_requested {
                            tab.enqueue(BackendCommand::Resize {
                                cols: *cols,
                                rows: *rows,
                            });
                        }
                    }
                }
                cx.notify();
            }),
            cx.subscribe(&sidebar, move |v, _, event: &SidebarAction, cx| {
                if v.model.current().is_some_and(|t| t.id == id) {
                    v.sidebar_action(event, cx);
                }
            }),
        ];
        Self {
            terminal,
            files,
            sidebar,
            details,
            style: style.clone(),
            local: tab.files.local_dir.clone(),
            file_events,
            _events: events,
        }
    }
}
impl AppView {
    pub fn sync_panels(&mut self, cx: &mut Context<Self>) {
        let a = &mut self.model;
        let config = &a.config;
        if self.idle.read(cx).data().cmd_history != config.cmd_history {
            self.idle
                .update(cx, |s, cx| s.set_cmd_history(&config.cmd_history, cx));
        }
        let image = if config.bg_img_enable {
            a.background.get(
                &a.paths.assets_dir,
                &config.bg_img,
                config.bg_img_blur_level,
                a.shade,
            )
        } else {
            None
        };
        let font = mono_font(&config.en_font_name);
        let style = TerminalStyle {
            theme: a.themes[a.theme_index].clone(),
            font_family: font.clone(),
            bold_font_family: font,
            font_size: config.font_size,
            background_image: image,
        };
        for tab in &mut a.tabs {
            if tab.rdp.is_some() {
                continue;
            }
            if tab.panels.is_none() {
                tab.panels = Some(Panels::new(tab, &style, cx));
            }
            let p = tab.panels.as_mut().unwrap();
            let changed = p.style.theme.name != style.theme.name
                || p.style.font_family != style.font_family
                || p.style.font_size != style.font_size
                || p.style.background_image != style.background_image;
            let output = &mut tab.terminal;
            if changed || output.reset || !output.bytes.is_empty() {
                p.terminal.update(cx, |terminal, cx| {
                    if changed {
                        terminal.set_style(style.clone(), cx);
                        p.style = style.clone();
                    }
                    if std::mem::take(&mut output.reset) {
                        terminal.reset(cx);
                    }
                    if !output.bytes.is_empty() {
                        terminal.feed(&output.bytes, cx);
                        output.bytes.clear();
                    }
                });
            }
            let mut delta = std::mem::take(&mut tab.file_changes);
            let f = &tab.files;
            if delta.local && p.files.read(cx).state().local_dir == p.local {
                p.local = f.local_dir.clone();
                p.files = cx.new(|cx| FileManagerView::new(p.local.clone(), cx));
                p.file_events = file_binding(tab.id, &p.files, cx);
                delta.list = f.remote_loaded;
                delta.transfer = true;
                delta.message = true;
            }
            if delta.home.is_some()
                || delta.list
                || delta.transfer
                || delta.message
                || delta.refresh
            {
                p.files.update(cx, |view, cx| {
                    if let Some(home) = delta.home {
                        view.apply_remote_home(&home, cx);
                    }
                    if delta.list {
                        view.apply_remote_list(&f.remote_dir, f.remote_entries.clone(), cx);
                    }
                    if delta.transfer {
                        view.set_transfer(f.transfer.clone(), cx);
                    }
                    if delta.refresh {
                        view.refresh_local(cx);
                    }
                    if delta.message {
                        if let Some(e) = &f.error {
                            view.apply_remote_error(e, cx);
                        } else if let Some(s) = &f.status {
                            view.apply_ok(s, cx);
                        }
                    }
                });
            }
            let data = p.sidebar.read(cx).data();
            let connected = tab.status == Status::Connected;
            let history = data.cmd_history != config.cmd_history;
            let error = data.error != tab.monitor.error;
            if data.connected != connected || history || error || !tab.snapshots.is_empty() {
                p.sidebar.update(cx, |side, cx| {
                    if !connected {
                        side.reset(cx);
                    } else if !side.data().connected {
                        side.set_connected(&tab.session.host, true, cx);
                    }
                    for (snapshot, at) in tab.snapshots.drain(..) {
                        side.update_snapshot(snapshot, &tab.monitor.ip, at, cx);
                    }
                    if history {
                        side.set_cmd_history(&config.cmd_history, cx);
                    }
                    if error {
                        side.set_error(tab.monitor.error.as_deref(), cx);
                    }
                });
                let data = p.sidebar.read(cx).data().clone();
                p.details.update(cx, |panel, cx| panel.update(data, cx));
            }
        }
    }
}
