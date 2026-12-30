use super::{
    charts::{network, rates, usage, BLUE, GREEN, RED},
    compact_kb, format_duration, load_text, ratio, MonitorData, SidebarAction, SidebarTab,
};
use crate::paint::{bar, label, panel, row};
use fs_core::{MemInfo, ProbeSnapshot};
use fs_ui_kit::Palette;
use gpui::{div, prelude::*, px, relative, rgb, Context, Div, EventEmitter, FontWeight, Window};

pub struct MonitorSidebar {
    data: MonitorData,
}

impl EventEmitter<SidebarAction> for MonitorSidebar {}

fn metric(title: &'static str, part: f32, value: String, tint: u32) -> Div {
    div()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .py(px(3.))
        .child(
            row(18.)
                .gap(px(4.))
                .child(label(title).flex_shrink_0())
                .child(label(value).text_size(px(11.5)).text_right().flex_1()),
        )
        .child(bar(part, rgb(tint), 5.))
}

fn memory(mem: &MemInfo) -> [Div; 2] {
    let metric_kb = |name, used, total, tint| {
        let part = ratio(used, total);
        metric(
            name,
            part,
            format!(
                "{:.0}%  {}/{}",
                part * 100.,
                compact_kb(used),
                compact_kb(total)
            ),
            tint,
        )
    };
    [
        metric_kb("内存", mem.used_kb(), mem.total_kb, BLUE),
        metric_kb("交换", mem.swap_used_kb(), mem.swap_total_kb, 0xe7983a),
    ]
}

fn kv(key: &'static str, value: String) -> Div {
    row(21.)
        .gap(px(5.))
        .child(label(key).text_color(Palette::muted()).flex_shrink_0())
        .child(label(value).flex_1().text_right())
}

impl MonitorSidebar {
    pub fn new(history: &[String], _: &mut Context<Self>) -> Self {
        let mut data = MonitorData::new();
        data.set_cmd_history(history);
        Self { data }
    }

    pub fn update_snapshot(
        &mut self,
        snapshot: ProbeSnapshot,
        ip: &str,
        now_secs: f64,
        cx: &mut Context<Self>,
    ) {
        self.data.ip = ip.to_owned();
        self.data.error = None;
        self.data.update(snapshot, now_secs);
        cx.notify();
    }

    pub fn set_connected(&mut self, ip: &str, connected: bool, cx: &mut Context<Self>) {
        if !connected || self.data.ip != ip {
            self.data.reset();
        }
        if connected {
            self.data.ip = ip.to_owned();
            self.data.connected = true;
        }
        cx.notify();
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.data.reset();
        cx.notify();
    }

    pub fn set_cmd_history(&mut self, cmds: &[String], cx: &mut Context<Self>) {
        self.data.set_cmd_history(cmds);
        cx.notify();
    }

    pub fn set_error(&mut self, msg: Option<&str>, cx: &mut Context<Self>) {
        self.data.error = msg.map(str::to_owned);
        cx.notify();
    }

    pub fn data(&self) -> &MonitorData {
        &self.data
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let sync = self.data.sync_enabled;
        let ip = &self.data.ip;
        let switch = div()
            .id("sync")
            .cursor_pointer()
            .flex()
            .items_center()
            .w(px(32.))
            .h(px(17.))
            .px(px(2.))
            .rounded_full()
            .bg(if sync { rgb(BLUE) } else { rgb(0xbac1c7) })
            .when(sync, |d| d.justify_end())
            .child(div().size(px(13.)).rounded_full().bg(Palette::content()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.data.sync_enabled = !this.data.sync_enabled;
                cx.emit(SidebarAction::ToggleSync(this.data.sync_enabled));
                cx.notify();
            }));
        let copy = label("复制")
            .id("copy-ip")
            .flex_shrink_0()
            .text_color(Palette::muted())
            .when(!ip.is_empty(), |d| {
                d.cursor_pointer()
                    .text_color(Palette::accent())
                    .hover(|s| s.text_color(rgb(0x124f86)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.emit(SidebarAction::CopyText(this.data.ip.clone()))
                    }))
            });
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w_full()
            .px(px(9.))
            .pt(px(5.))
            .gap(px(3.))
            .child(
                row(24.)
                    .justify_between()
                    .child(label("同步状态"))
                    .child(switch),
            )
            .child(
                row(22.)
                    .gap(px(4.))
                    .child(label("IP").text_color(Palette::muted()).flex_shrink_0())
                    .child(
                        label(if ip.is_empty() {
                            "-".to_owned()
                        } else {
                            ip.clone()
                        })
                        .flex_1(),
                    )
                    .child(copy),
            )
            .child(
                row(25.)
                    .id("system")
                    .justify_center()
                    .cursor_pointer()
                    .rounded(px(3.))
                    .bg(Palette::accent_light())
                    .border_1()
                    .border_color(rgb(0xc1daf0))
                    .text_color(Palette::accent())
                    .hover(|s| s.bg(Palette::selection()))
                    .child("系统信息")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarAction::SystemInfo))),
            )
            .children(
                self.data
                    .error
                    .as_ref()
                    .map(|s| label(s.clone()).text_color(Palette::error())),
            )
    }

    fn resources(&self) -> Div {
        let fallback = MemInfo::default();
        let s = self.data.snapshot.as_ref();
        let uptime = s.map_or_else(|| "-".into(), |s| format_duration(s.uptime_secs));
        let load = s.map_or_else(|| "-".into(), load_text);
        let mem = s.map_or(&fallback, |s| &s.mem);
        div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .px(px(9.))
            .py(px(6.))
            .child(kv("运行", uptime))
            .child(kv("负载", load))
            .child(metric(
                "CPU",
                self.data.cpu_usage / 100.,
                format!("{:.0}%", self.data.cpu_usage),
                RED,
            ))
            .children(memory(mem))
    }

    fn history(&self, cx: &Context<Self>) -> Div {
        let current = self.data.sidebar_tab;
        let tabs = [
            ("内存", SidebarTab::Memory, BLUE),
            ("CPU", SidebarTab::Cpu, RED),
            ("命令", SidebarTab::Commands, 0x427ebc),
        ];
        let tabs = row(25.).children(tabs.into_iter().map(|(name, tab, tint)| {
            let color = rgb(tint);
            let mut pale = color;
            pale.a = 0.13;
            row(25.)
                .id(name)
                .flex_1()
                .justify_center()
                .cursor_pointer()
                .child(name)
                .when(tab == current, |d| {
                    d.bg(color).text_color(Palette::content())
                })
                .when(tab != current, |d| {
                    d.bg(pale)
                        .text_color(color)
                        .hover(|s| s.bg(Palette::hover()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.data.sidebar_tab = tab;
                    cx.emit(SidebarAction::SetTab(tab));
                    cx.notify();
                }))
        }));
        let graph = match current {
            SidebarTab::Commands if self.data.cmd_history.is_empty() => div()
                .size_full()
                .flex()
                .justify_center()
                .items_center()
                .text_color(Palette::muted())
                .child("暂无命令记录")
                .into_any_element(),
            SidebarTab::Commands => div()
                .id("commands")
                .size_full()
                .overflow_y_scroll()
                .children(self.data.cmd_history.iter().enumerate().map(|(i, cmd)| {
                    row(22.)
                        .id(i)
                        .px(px(5.))
                        .cursor_pointer()
                        .hover(|s| s.bg(Palette::hover()))
                        .child(label(cmd.replace(['\n', '\r'], " ")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(cmd) = this.data.cmd_history.get(i) {
                                cx.emit(SidebarAction::SendCommand(cmd.clone()));
                            }
                        }))
                }))
                .into_any_element(),
            _ => usage(&self.data, current == SidebarTab::Cpu).into_any_element(),
        };
        div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(tabs)
            .child(div().w_full().h(px(106.)).overflow_hidden().child(graph))
    }

    fn disks(&self) -> Div {
        let cells = |left: String, right: String| {
            row(22.)
                .px(px(7.))
                .text_size(px(11.5))
                .child(label(left).w(relative(0.45)))
                .child(label(right).w(relative(0.55)).text_right())
        };
        let header = cells("路径".into(), "可用/大小".into())
            .bg(rgb(0xeeeeee))
            .border_y_1()
            .border_color(Palette::border());
        div().flex_shrink_0().w_full().child(header).children(
            self.data
                .snapshot
                .iter()
                .flat_map(|s| &s.disks)
                .enumerate()
                .map(|(i, d)| {
                    cells(
                        d.mount.clone(),
                        format!("{}/{}", compact_kb(d.avail_kb), compact_kb(d.total_kb)),
                    )
                    .when(i % 2 == 1, |d| d.bg(Palette::panel()))
                }),
        )
    }
}

impl Render for MonitorSidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let network = div()
            .w_full()
            .flex_shrink_0()
            .px(px(7.))
            .py(px(5.))
            .child(rates(&self.data))
            .child(network(&self.data, 66.));
        panel()
            .id("monitor-sidebar")
            .overflow_y_scroll()
            .child(self.controls(cx))
            .child(self.resources())
            .child(self.history(cx))
            .child(network)
            .child(self.disks())
    }
}

#[derive(Default)]
pub struct MonitorPanel {
    data: MonitorData,
}

fn card(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .gap(px(4.))
        .p(px(12.))
        .border_1()
        .border_color(rgb(0xdbe2e9))
        .bg(Palette::content())
        .rounded(px(6.))
        .child(
            label(title)
                .text_size(px(14.))
                .line_height(px(21.))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

fn half_card(title: &'static str) -> Div {
    card(title).flex_basis(px(246.)).flex_grow_1().h(px(166.))
}

impl MonitorPanel {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self::default()
    }

    pub fn update(&mut self, data: MonitorData, cx: &mut Context<Self>) {
        self.data = data;
        cx.notify();
    }

    fn host(&self, s: &ProbeSnapshot) -> Div {
        half_card("主机信息")
            .gap_0()
            .child(kv("主机名", s.hostname.clone()))
            .child(kv("内核", s.kernel.clone()))
            .child(kv("IP", self.data.ip.clone()))
            .child(kv("运行时间", format_duration(s.uptime_secs)))
            .child(kv("负载 1·5·15", load_text(s)))
    }

    fn cpu(&self) -> Div {
        half_card("CPU")
            .child(
                label(format!("{:.1}%", self.data.cpu_usage))
                    .text_color(rgb(RED))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(25.))
                    .line_height(px(32.)),
            )
            .child(div().flex_1().min_h_0().child(usage(&self.data, true)))
    }

    fn disk_card(&self, s: &ProbeSnapshot) -> Div {
        card("磁盘")
            .flex_shrink_0()
            .gap(px(1.))
            .child(
                row(24.)
                    .text_color(Palette::muted())
                    .child(label("路径").w(relative(0.25)))
                    .child(label("使用率").w(relative(0.30)))
                    .child(label("已用 / 大小 / 可用").flex_1().text_right()),
            )
            .children(s.disks.iter().enumerate().map(|(i, d)| {
                let part = ratio(d.used_kb, d.total_kb);
                let color = if part >= 0.9 { rgb(RED) } else { rgb(GREEN) };
                row(28.)
                    .when(i % 2 == 1, |d| d.bg(Palette::panel()))
                    .child(label(d.mount.clone()).w(relative(0.25)).pr(px(5.)))
                    .child(
                        div()
                            .w(relative(0.30))
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(div().flex_1().min_w_0().child(bar(part, color, 6.)))
                            .child(
                                label(format!("{:.0}%", part * 100.))
                                    .w(px(36.))
                                    .text_right(),
                            ),
                    )
                    .child(
                        label(format!(
                            "{} / {} / {}",
                            compact_kb(d.used_kb),
                            compact_kb(d.total_kb),
                            compact_kb(d.avail_kb)
                        ))
                        .flex_1()
                        .text_right()
                        .pl(px(4.)),
                    )
            }))
    }
}

impl Render for MonitorPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let base = panel().bg(rgb(0xf2f5f8));
        let Some(s) = &self.data.snapshot else {
            return base
                .justify_center()
                .items_center()
                .text_color(Palette::muted())
                .child("等待监控数据…")
                .into_any_element();
        };
        // Wrap each pair independently so a wide dashboard never leaves a single orphan card.
        let pair = || {
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .flex_shrink_0()
                .gap(px(10.))
        };
        let resources = pair().child(self.host(s)).child(self.cpu());
        let activity = pair()
            .child(
                half_card("内存与交换")
                    .children(memory(&s.mem))
                    .child(div().flex_1().min_h_0().child(usage(&self.data, false))),
            )
            .child(
                half_card("网络")
                    .child(rates(&self.data))
                    .child(network(&self.data, 82.)),
            );
        base.id("monitor-details")
            .overflow_y_scroll()
            .p(px(10.))
            .gap(px(10.))
            .child(resources)
            .child(activity)
            .child(self.disk_card(s))
            .into_any_element()
    }
}
