use super::{auto_login, export_rdp_file, resolution, RdpPhase, RuShellApp};
impl RuShellApp {
    pub(crate) fn edit_rdp_tab(&mut self) {
        let Some(tab) = self.current() else { return };
        let Some(rdp) = &tab.rdp else { return };
        let session = self
            .store
            .find_session(&rdp.session.id)
            .cloned()
            .unwrap_or_else(|| {
                // Do not remember a one-off quick connection password when saving.
                let mut draft = rdp.session.clone();
                draft.password.clear();
                draft
            });
        let mut form = crate::credentials::Form::new(session);
        form.demo_rdp = tab.demo;
        self.editor = Some(form);
    }

    pub fn export_current(&mut self) {
        let Some(rdp) = self.current().and_then(|t| t.rdp.as_ref()) else {
            return;
        };

        let session = self
            .store
            .find_session(&rdp.session.id)
            .cloned()
            .unwrap_or_else(|| rdp.session.clone());
        let result = export_rdp_file(&self.paths.root, &session);
        self.notify(match result {
            Ok(path) => format!("已另存至 {}", path.display()),
            Err(e) => format!("另存失败 · {e}"),
        });
    }
}

use crate::{view::AppView, widgets::*};
use fs_ui_kit::Palette as P;
use gpui::{prelude::*, *};

impl AppView {
    pub fn rdp_page(&self, cx: &mut Context<Self>) -> Div {
        let t = self.model.current().unwrap();
        let r = t.rdp.as_ref().unwrap();
        let s = &r.session;
        let running = r.child.is_some();
        let color = match r.phase {
            RdpPhase::Running => P::success(),
            RdpPhase::Failed => P::error(),
            _ => P::muted(),
        };
        let yes = |b| if b { "开启" } else { "关闭" }.to_owned();
        let mut table = col()
            .flex_none()
            .bg(P::content())
            .border_1()
            .rounded(px(4.))
            .border_color(P::border())
            .child(heading("会话设置").bg(P::panel()).px(px(18.)).py(px(8.)));
        let path = r.rdp_file.display().to_string();
        for (name, value) in [
            (
                "连接类型",
                if t.demo {
                    "Windows 远程（演示模式）"
                } else {
                    "Windows 远程"
                }
                .to_owned(),
            ),
            ("主机", s.host.clone()),
            ("端口", s.port.to_string()),
            ("用户名", s.user_name.clone()),
            ("分辨率", resolution(s)),
            ("驱动器重定向", yes(s.drivestoredirect)),
            ("网络加速", yes(s.accelerate)),
            ("自动登录", yes(auto_login(s))),
            ("凭据状态", r.credential_note.clone()),
            (".rdp 文件", path.clone()),
        ] {
            table = table.child(
                row()
                    .flex_none()
                    .h(px(34.))
                    .px(px(18.))
                    .gap(px(12.))
                    .border_t_1()
                    .border_color(rgb(0xeeeeee))
                    .child(muted(name).w(px(135.)).flex_none())
                    .child(label(value).flex_1())
                    .when(name == ".rdp 文件", |r| {
                        r.child(
                            button("copy-path", "复制")
                                .h(px(23.))
                                .on_click(copy(cx, path.clone())),
                        )
                    }),
            );
        }
        let content=col().w_full().max_w(px(860.)).flex_none().gap(px(12.))
            .child(row().gap(px(10.)).child(heading("Windows 远程桌面").text_size(px(21.)).line_height(px(32.)))
                .when(t.demo,|d|d.child(badge("演示模式"))).child(grow())
                .child(heading(format!("●  {}",r.phase.label())).text_color(color)))
            .child(row().gap(px(12.)).child(heading(s.display_name()).text_size(px(15.))).child(muted(s.addr())))
            .when_some(r.error.clone(),|d,e|d.child(label(e).text_color(color)))
            .child(row().gap(px(9.)).flex_wrap()
                .child(primary("restart",if running{"重新启动"}else{"打开远程桌面"}).on_click(act(cx,|v|v.model.reconnect())))
                .when(running,|d|d.child(button("stop","关闭远程桌面").on_click(act(cx,|v|{v.model.tabs[v.model.active].stop_rdp();}))))
                .child(button("export","另存 .rdp 文件").on_click(act(cx,|v|v.model.export_current())))
                .child(button("edit-rdp","编辑会话设置").on_click(act(cx,|v|v.model.edit_rdp_tab()))))
            .child(table)
            .child(div().text_color(P::muted()).child("Windows 自带的远程桌面连接（mstsc.exe）将在独立窗口中打开。此处显示客户端进程状态。"))
            .child(div().text_color(P::muted()).child("保存会话设置后，点击「重新启动」应用新设置。"));
        div().size_full().bg(P::panel()).child(
            col()
                .id("rdp-page")
                .size_full()
                .overflow_y_scroll()
                .items_center()
                .px(px(22.))
                .py(px(34.))
                .child(content),
        )
    }
}
