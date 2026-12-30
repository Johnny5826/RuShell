mod app;
mod background;
mod connection;
mod credentials;
mod data_dir;
mod demo;
mod dialogs;
mod files;
mod forms;
mod layout;
mod panels;
mod rdp;
mod security;
mod sessions;
#[cfg(test)]
mod tests;
mod view;
mod widgets;

use app::{restored_position, AppArgs, RuShellApp};
use gpui::*;
use view::AppView;

fn initial_bounds(model: &RuShellApp, cx: &App) -> WindowBounds {
    let l = &model.config.layout;
    let width = l.window_bounds_width;
    let height = l.window_bounds_height;
    let pos = (l.window_bounds_x, l.window_bounds_y);
    let display = cx.displays().into_iter().find(|d| {
        let b = d.bounds();
        let (x, y) = (pos.0 - f32::from(b.origin.x), pos.1 - f32::from(b.origin.y));
        pos != (0., 0.)
            && ((x, y) == (0., 0.)
                || restored_position(
                    (x, y),
                    width,
                    Some((b.size.width.into(), b.size.height.into())),
                )
                .is_some())
    });
    let screen = display
        .clone()
        .or_else(|| cx.primary_display())
        .map(|d| d.bounds().size);
    let mut extent = size(px(width), px(height));
    if let Some(screen) = screen {
        extent.width = extent.width.min((screen.width - px(20.)).max(px(1024.)));
        extent.height = extent.height.min((screen.height - px(80.)).max(px(640.)));
    }
    let bounds = if display.is_some() {
        Bounds::new(point(px(pos.0), px(pos.1)), extent)
    } else {
        Bounds::centered(None, extent, cx)
    };
    if l.window_maxmized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = AppArgs::parse(std::env::args().skip(1))?;
    if args.help {
        println!(
            r"RuShell {} (Rust / GPUI)

RuShell [--data-dir DIR] [--demo] [--demo-rdp] [--demo-rdp-edit] [--demo-view PAGE] [--demo-connect] [--help]

  --data-dir DIR    指定数据目录，优先级高于 RUSHELL_DATA_DIR 和设置，Windows 默认使用 %APPDATA%\rushell
  --demo            离线 SSH 终端演示
  --demo-rdp        Windows 远程演示，不启动 mstsc，不写系统凭据
  --demo-rdp-edit   同时打开 Windows 远程设置
  --demo-view PAGE  quick | quick-new | quick-rdp | sessions | settings | data-dir | editor | password | rdp | rdp-edit | monitor | files
                    host-key | rdp-consent | known-hosts | data-security | quick-param
  --demo-connect    连接本机 127.0.0.1:2222 的 mock_server，仅本次回环测试自动接受新主机

--demo-view、--demo-connect 与 RDP 演示在未指定数据目录时使用独立临时目录。演示标签之外打开的真实会话仍使用系统服务。",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let model = RuShellApp::load(args)?;
    gpui_platform::application().run(move |cx: &mut App| {
        fs_ui_kit::init(cx, Some(&model.paths.assets_dir));
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(initial_bounds(&model, cx)),
            window_min_size: Some(size(px(1024.), px(640.))),
            titlebar: Some(TitlebarOptions {
                title: Some("RuShell".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| AppView::new(model, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}
