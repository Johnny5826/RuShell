use gpui::Focusable;
// Local, network-free GPUI gallery. Use --details, --offline, --image or --narrow.
use fs_core::{CpuTimes, DiskUsage, MemInfo, NetCounters, ProbeSnapshot};
use fs_panels::{
    join_remote, FileAction, FileManagerView, MonitorPanel, MonitorSidebar, RemoteFileItem,
    SidebarAction, TerminalEvent, TerminalStyle, TerminalView, TransferDir, TransferView,
};
use fs_term::{TermEncoding, Terminal};
use fs_ui_kit::{IconCache, Palette, UI_FONT};
use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, Entity, FontWeight, Window, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;
use std::path::Path;

const HOME: &str = "/srv/demo";
const IP: &str = "192.0.2.24";

fn flag(name: &str) -> bool {
    std::env::args().any(|arg| arg == name)
}

fn files(dir: &str) -> Vec<RemoteFileItem> {
    let mut names = vec![
        "archive",
        "logs",
        "public",
        "scripts",
        "access.log",
        "deploy.sh",
        "index.html",
        "服务配置.toml",
        "daily-environment-report-with-a-very-long-name-for-the-preview.txt",
    ];
    if dir != HOME {
        names = vec!["README.md", "status.txt"];
    }
    names
        .iter()
        .enumerate()
        .map(|(i, name)| RemoteFileItem {
            name: name.to_string(),
            path: join_remote(dir, name),
            size: (i as u64 + 1) * 3358,
            is_dir: dir == HOME && i < 4,
            is_symlink: i == 2,
            modified: Some(1_746_400_000 + i as u64 * 2720),
        })
        .collect()
}

fn populate(sidebar: &mut MonitorSidebar, cx: &mut Context<MonitorSidebar>) {
    let (mut user, mut rx, mut tx) = (0, 0, 0);
    for n in 0..=119 {
        let t = n as f64;
        user += (24.
            + 12. * (t * 0.18).sin()
            + 6. * (t * 0.7).cos()
            + if n % 27 == 0 { 45. } else { 0. }) as u64;
        rx += (360_000. + 215_000. * (t * 0.21).sin() + 90_000. * (t * 0.75).sin()) as u64;
        tx += (175_000. + 115_000. * (t * 0.3).cos() + 40_000. * (t * 1.1).sin()) as u64;
        sidebar.update_snapshot(
            ProbeSnapshot {
                hostname: "edge-dev-01".into(),
                kernel: "Linux 6.8.0-52-generic".into(),
                cpu: CpuTimes {
                    user,
                    idle: (n + 1) * 100 - user,
                    ..Default::default()
                },
                mem: MemInfo {
                    total_kb: 8 * 1024 * 1024,
                    available_kb: (4_400_000.
                        + 510_000. * (t * 0.13).cos()
                        + 175_000. * (t * 0.61).cos()
                        - t * 4500.) as u64,
                    swap_total_kb: 2 * 1024 * 1024,
                    swap_free_kb: 1_870_000,
                    ..Default::default()
                },
                net: vec![NetCounters {
                    iface: "eth0".into(),
                    rx_bytes: rx,
                    tx_bytes: tx,
                }],
                disks: [
                    ("/", 80, 29),
                    ("/boot", 1, 0),
                    ("/srv/data", 240, 164),
                    ("/mnt/archive", 500, 456),
                ]
                .into_iter()
                .map(|(path, total, used)| DiskUsage {
                    mount: path.into(),
                    total_kb: total * 1024 * 1024,
                    used_kb: used * 1024 * 1024,
                    avail_kb: (total - used) * 1024 * 1024,
                    ..Default::default()
                })
                .collect(),
                uptime_secs: 756_890. + t,
                load: [0.24, 0.31, 0.29],
            },
            IP,
            t,
            cx,
        );
    }
}

struct Preview {
    sidebar: Entity<MonitorSidebar>,
    monitor: Entity<MonitorPanel>,
    terminal: Entity<TerminalView>,
    files: Entity<FileManagerView>,
    details: bool,
}

impl Preview {
    fn new(window: &mut Window, cx: &mut Context<Self>, assets: &Path) -> Self {
        let offline = flag("--offline");
        let sidebar = cx.new(|cx| {
            let mut v = MonitorSidebar::new(
                &["df -h".into(), "uptime".into(), "ls -lah /srv/demo".into()],
                cx,
            );
            if !offline {
                populate(&mut v, cx);
            }
            v
        });
        let monitor = cx.new(MonitorPanel::new);
        let data = sidebar.read(cx).data().clone();
        monitor.update(cx, |view, cx| view.update(data, cx));
        let terminal = cx.new(|cx| {
            let mut style = TerminalStyle::default();
            if flag("--image") {
                style.background_image = IconCache::new(assets.join("images")).image("bg1.jpg");
            }
            let mut v = TerminalView::new(Terminal::new(110,24,500,TermEncoding::Utf8),style,cx);
            if !offline {
                v.feed(concat!(
                    "\x1b[1;36mWelcome to edge-dev-01\x1b[0m  ·  Linux 6.8.0  ·  x86_64\r\n",
                    "Last login: Tue Dec 29 10:42:08 2026 from 192.0.2.15\r\n\r\n",
                    "\x1b[1;32mdemo@edge-dev-01\x1b[0m:\x1b[1;34m/srv/demo\x1b[0m$ ls -lh\r\n",
                    "drwxr-xr-x  2 demo  users  4.0K  Dec 28 18:40  \x1b[1;34marchive\x1b[0m\r\n",
                    "drwxr-xr-x  3 demo  users  4.0K  Dec 28 18:40  \x1b[1;34mlogs\x1b[0m\r\n",
                    "-rwxr-xr-x  1 demo  users   20K  Dec 29 09:21  \x1b[32mdeploy.sh\x1b[0m\r\n",
                    "-rw-r--r--  1 demo  users   26K  Dec 29 09:30  服务配置.toml\r\n\r\n",
                    "\x1b[1;32mdemo@edge-dev-01\x1b[0m:\x1b[1;34m/srv/demo\x1b[0m$ ./deploy.sh --check\r\n",
                    "\x1b[30;42m PASS \x1b[0m  配置检查通过  \x1b[4;38;5;81m/srv/demo/logs/check.log\x1b[0m\r\n",
                    "\x1b[38;2;245;181;59m  INFO\x1b[0m  4 services running, 0 pending\r\n\r\n",
                    "\x1b[1;32mdemo@edge-dev-01\x1b[0m:\x1b[1;34m/srv/demo\x1b[0m$ "
                ).as_bytes(),cx);
            }
            v
        });
        window.focus(&terminal.focus_handle(cx), cx);
        let manager = cx.new(|cx| {
            let mut v = FileManagerView::new(Path::new(env!("CARGO_MANIFEST_DIR")).to_owned(), cx);
            if !offline {
                v.apply_remote_home(HOME, cx);
                v.apply_remote_list(HOME, files(HOME), cx);
                v.apply_ok("传输完成", cx);
                v.set_transfer(
                    Some(TransferView {
                        name: "deploy.sh".into(),
                        done: 20148,
                        total: 20148,
                        active: false,
                        direction: TransferDir::Upload,
                    }),
                    cx,
                );
            }
            v
        });
        cx.subscribe(&sidebar, |this: &mut Self, _, event: &SidebarAction, cx| {
            match event {
                SidebarAction::SystemInfo => this.details = true,
                SidebarAction::SendCommand(cmd) => {
                    this.details = false;
                    this.terminal.update(cx, |view, cx| {
                        view.feed(format!("{cmd}\r\n$ ").as_bytes(), cx)
                    });
                }
                SidebarAction::CopyText(s) => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.clone()))
                }
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&manager, |_: &mut Self, manager, event: &FileAction, cx| {
            manager.update(cx, |view, cx| match event {
                FileAction::RemoteListRequest(dir) => view.apply_remote_list(dir, files(dir), cx),
                _ => view.apply_ok("已收到演示操作", cx),
            });
        })
        .detach();
        cx.subscribe(
            &terminal,
            |_: &mut Self, terminal, event: &TerminalEvent, cx| {
                if let TerminalEvent::Input(bytes) = event {
                    let echo: &[u8] = match bytes.as_slice() {
                        b"\r" => b"\r\n$ ",
                        b"\x03" => b"^C\r\n$ ",
                        b"\x7f" => b"\x08 \x08",
                        _ => bytes,
                    };
                    terminal.update(cx, |view, cx| view.feed(echo, cx));
                }
            },
        )
        .detach();
        Self {
            sidebar,
            monitor,
            terminal,
            files: manager,
            details: flag("--details"),
        }
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs =
            div()
                .h(px(32.))
                .flex_shrink_0()
                .w_full()
                .flex()
                .bg(Palette::window())
                .children([("终端", false), ("系统信息", true)].into_iter().map(
                    |(name, details)| {
                        div()
                            .id(name)
                            .px(px(18.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .child(name)
                            .when(self.details == details, |d| {
                                d.bg(Palette::content())
                                    .text_color(Palette::accent())
                                    .border_b_2()
                                    .border_color(Palette::accent())
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.details = details;
                                if !details {
                                    window.focus(&this.terminal.focus_handle(cx), cx);
                                }
                                cx.notify();
                            }))
                    },
                ));
        let content = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(tabs)
            .child(div().flex_1().min_h_0().w_full().child(if self.details {
                self.monitor.clone().into_any_element()
            } else {
                self.terminal.clone().into_any_element()
            }))
            .child(
                div()
                    .h(px(292.))
                    .w_full()
                    .flex_shrink_0()
                    .child(self.files.clone()),
            );
        div()
            .size_full()
            .flex()
            .font_family(UI_FONT)
            .text_size(px(13.))
            .text_color(rgb(0x2b2b2b))
            .child(
                div()
                    .w(px(if flag("--narrow") { 146. } else { 197. }))
                    .flex_shrink_0()
                    .h_full()
                    .border_r_1()
                    .border_color(Palette::border())
                    .child(self.sidebar.clone()),
            )
            .child(content)
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        fs_ui_kit::init(cx, Some(&assets));
        let width = if flag("--narrow") { 600. } else { 1200. };
        let bounds = Bounds::centered(None, size(px(width), px(760.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("fs-panels · GPUI preview");
                cx.new(|cx| Preview::new(window, cx, &assets))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
