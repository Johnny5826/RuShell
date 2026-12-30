use crate::{app::RuShellApp, connection::Status, forms::Field, view::AppView, widgets::*};
use fs_ui_kit::Palette as P;
use gpui::{prelude::*, *};

pub fn bottom_height(height: f32, available: f32) -> f32 {
    height.clamp(170.0, (available - 145.0).max(170.0))
}
impl RuShellApp {
    pub fn submit_command(&mut self) {
        let cmd = self.tabs[self.active].command.clone();
        let sent = self.send_command(&cmd, self.send_all, false);
        if sent > 0 && self.config.command_input.clean_after_send_command {
            self.tabs[self.active].command.clear();
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Split {
    Sessions,
    Monitor,
    Bottom,
}
pub struct Drag {
    split: Split,
    start: Point<Pixels>,
    value: f32,
}
impl Drag {
    pub fn new(split: Split, start: Point<Pixels>, a: &RuShellApp) -> Self {
        let value = match split {
            Split::Sessions => a.sessions_width,
            Split::Monitor => a.config.layout.left_side_width,
            Split::Bottom => a.config.layout.center_bottom_height,
        };
        Self {
            split,
            start,
            value,
        }
    }
    pub fn apply(&self, pos: Point<Pixels>, w: &Window, a: &mut RuShellApp) {
        let dx = f32::from(pos.x - self.start.x);
        match self.split {
            Split::Sessions => a.sessions_width = (self.value + dx).clamp(200., 360.),
            Split::Monitor => a.config.layout.left_side_width = (self.value + dx).clamp(160., 320.),
            Split::Bottom => {
                a.config.layout.center_bottom_height = bottom_height(
                    self.value + f32::from(self.start.y - pos.y),
                    f32::from(w.viewport_size().height) - 100.,
                )
            }
        }
        a.changed();
    }
}
fn status(s: Option<Status>) -> (&'static str, Rgba) {
    match s {
        Some(Status::Connected) => ("已连接", P::success()),
        Some(Status::Connecting) => ("连接中", P::warning()),
        Some(Status::Disconnected) => ("已断开", P::muted()),
        Some(Status::Error) => ("连接失败", P::error()),
        None => ("就绪", P::muted()),
    }
}
fn dot(color: Rgba) -> Div {
    div().size(px(8.)).flex_none().rounded_full().bg(color)
}
impl AppView {
    pub fn topbar(&mut self, cx: &mut Context<Self>) -> Div {
        let a = &mut self.model;
        let mut tabs = row()
            .id("tabs")
            .min_w_0()
            .h_full()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll);
        for i in 0..a.tab_count() {
            let tab = a.tabs.get(i);
            let name = tab.map_or_else(|| "新建标签页".into(), |t| t.session.display_name());
            let rdp = tab.is_some_and(|t| t.rdp.is_some());
            let (_, color) = status(tab.map(|t| t.status));
            let active = i == a.active;
            tabs = tabs.child(
                item(("tab", i))
                    .h_full()
                    .max_w(px(215.))
                    .min_w(px(138.))
                    .gap(px(8.))
                    .pl(px(12.))
                    .pr(px(5.))
                    .border_r_1()
                    .border_color(P::border())
                    .relative()
                    .bg(if active { P::content() } else { P::window() })
                    .when(active, |t| {
                        t.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h(px(2.5))
                                .bg(P::accent()),
                        )
                    })
                    .when(rdp, |t| t.child(badge("RDP")))
                    .when(!rdp, |t| t.child(dot(color)))
                    .child(label(name).flex_1())
                    .child(
                        icon(("close", i), "×")
                            .size(px(19.))
                            .text_color(P::muted())
                            .text_size(px(16.))
                            .on_click(act(cx, move |v| v.model.close_tab(i))),
                    )
                    .on_click(act(cx, move |v| v.model.select_tab(i))),
            );
        }
        row()
            .h(px(36.))
            .flex_none()
            .w_full()
            .bg(P::window())
            .border_b_1()
            .border_color(P::border())
            .child(
                icon("sessions", a.icons.icon("folder.png", 19.))
                    .w(px(43.))
                    .h_full()
                    .border_r_1()
                    .border_color(P::border())
                    .when(a.show_sessions, |i| i.bg(P::selection()))
                    .on_click(act(cx, |v| v.model.show_sessions = !v.model.show_sessions)),
            )
            .child(tabs)
            .child(
                icon("add", "+")
                    .w(px(36.))
                    .text_size(px(22.))
                    .text_color(P::muted())
                    .on_click(act(cx, |v| v.model.select_tab(v.model.tab_count()))),
            )
            .child(grow())
            .child(
                icon(
                    "settings",
                    match a.icons.image("gear.png") {
                        Some(gear) => img(gear).size(px(18.)).into_any_element(),
                        None => div().text_size(px(18.)).child("⚙").into_any_element(),
                    },
                )
                .w(px(33.))
                .on_click(act(cx, |v| v.model.settings = true)),
            )
            .child(
                icon("help", "?")
                    .w(px(33.))
                    .text_size(px(17.))
                    .text_color(P::accent())
                    .on_click(act(cx, |v| v.model.help = true)),
            )
    }
    pub fn body(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        let mut body = row()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_stretch()
            .overflow_hidden();
        if self.model.show_sessions {
            body = body
                .child(self.sessions(cx))
                .child(self.splitter(Split::Sessions, cx));
        }
        let rdp = self.model.current().is_some_and(|t| t.rdp.is_some());
        if self.model.config.show_sidebar && !rdp {
            let side = self
                .model
                .current()
                .and_then(|t| t.panels.as_ref())
                .map_or(&self.idle, |p| &p.sidebar);
            body = body
                .child(
                    col()
                        .w(px(self.model.config.layout.left_side_width))
                        .h_full()
                        .flex_none()
                        .overflow_hidden()
                        .bg(P::panel())
                        .child(side.clone()),
                )
                .child(self.splitter(Split::Monitor, cx));
        }
        let page = if rdp {
            self.rdp_page(cx)
        } else if self.model.quick_open() {
            self.quick_page(cx)
        } else {
            self.terminal(w, cx)
        };
        body.child(col().flex_1().overflow_hidden().child(page))
    }
    fn terminal(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let tab = &a.tabs[a.active];
        let p = tab.panels.as_ref().unwrap();
        let mut page = col().size_full().bg(P::content());
        if tab.status != Status::Connected || tab.error.is_some() {
            let (state, color) = status(Some(tab.status));
            page = page.child(
                row()
                    .h(px(34.))
                    .flex_none()
                    .bg(rgb(0xfff6e5))
                    .px(px(10.))
                    .gap(px(10.))
                    .child(
                        label(tab.error.clone().unwrap_or_else(|| state.into()))
                            .text_color(color)
                            .flex_1(),
                    )
                    .when(tab.status != Status::Connecting, |r| {
                        r.child(
                            button("retry", "重连")
                                .h(px(24.))
                                .on_click(act(cx, |v| v.model.reconnect())),
                        )
                    })
                    .child(icon("dismiss-error", "×").on_click(act(cx, |v| {
                        let a = &mut v.model;
                        if a.tabs[a.active].status == Status::Connected {
                            a.tabs[a.active].error = None;
                        } else {
                            a.close_tab(a.active);
                        }
                    }))),
            );
        }
        page = page.child(grow().overflow_hidden().child(p.terminal.clone()));
        if a.show_bottom {
            let h = bottom_height(
                a.config.layout.center_bottom_height,
                f32::from(w.viewport_size().height) - 100.,
            );
            let monitor = tab.show_monitor;
            let mut bar = row()
                .flex_none()
                .h(px(30.))
                .gap(px(3.))
                .bg(P::window())
                .border_b_1()
                .border_color(P::border());
            for (i, name) in ["文件管理", "服务器监控"].into_iter().enumerate() {
                bar = bar.child(
                    item(("bottom", i))
                        .px(px(15.))
                        .h_full()
                        .when(monitor == (i == 1), |s| {
                            s.bg(P::content())
                                .text_color(P::accent())
                                .border_b_2()
                                .border_color(P::accent())
                        })
                        .child(name)
                        .on_click(act(cx, move |v| {
                            v.model.tabs[v.model.active].show_monitor = i == 1
                        })),
                );
            }
            bar = bar.child(grow()).child(
                item("hide-bottom")
                    .px(px(10.))
                    .text_color(P::muted())
                    .child("隐藏面板  ﹀")
                    .on_click(act(cx, |v| {
                        v.model.show_bottom = false;
                        v.model.changed();
                    })),
            );
            page = page.child(self.splitter(Split::Bottom, cx)).child(
                col()
                    .h(px(h))
                    .flex_none()
                    .overflow_hidden()
                    .child(bar)
                    .child(
                        grow()
                            .overflow_hidden()
                            .when(monitor, |r| r.child(p.details.clone()))
                            .when(!monitor, |r| r.child(p.files.clone())),
                    ),
            );
        }
        page.child(
            row()
                .flex_none()
                .h(px(38.))
                .px(px(7.))
                .gap(px(10.))
                .border_t_1()
                .border_color(P::border())
                .bg(P::panel())
                .child(grow().child(self.fields.input(
                    Field::Command,
                    &tab.command,
                    "输入命令，按 Enter 发送",
                    cx,
                )))
                .child(
                    check("broadcast", "发送到所有会话", a.send_all)
                        .on_click(act(cx, |v| v.model.send_all = !v.model.send_all)),
                )
                .child(primary("send", "发送").on_click(act(cx, |v| v.model.submit_command()))),
        )
    }
    pub fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let t = a.current();
        let (state, color) = status(t.map(|t| t.status));
        // RDP exposes the client process state, not the remote login state.
        let state = t
            .and_then(|t| t.rdp.as_ref())
            .map_or(state, |r| r.phase.label());
        let mut bar = row()
            .flex_none()
            .h(px(22.))
            .border_t_1()
            .border_color(P::border())
            .text_size(px(12.))
            .px(px(10.))
            .gap(px(9.))
            .bg(P::window())
            .child(dot(color))
            .child(state);
        let mut info = a.paths.root.display().to_string();
        if let Some(t) = t {
            bar = bar.child(label(t.session.addr()).max_w(px(340.)));
            if t.rdp.is_none() {
                bar = bar.child(muted(format!(
                    "{} × {}    {}",
                    t.terminal.cols, t.terminal.rows, t.session.terminal_encoding
                )));
                if !a.show_bottom {
                    bar = bar.child(
                        item("restore-panel")
                            .text_color(P::accent())
                            .child("显示面板")
                            .on_click(act(cx, |v| {
                                v.model.show_bottom = true;
                                v.model.changed();
                            })),
                    );
                }
                if let Some(f) = &t.files.transfer {
                    info = format!(
                        "{}   {} / {}",
                        f.name,
                        fs_core::format_bytes(f.done),
                        fs_core::format_bytes(f.total)
                    );
                } else if let Some(error) = &t.monitor.error {
                    info = error.clone();
                }
            }
        }
        bar.child(grow()).child(muted(info).max_w(relative(0.48)))
    }
}
