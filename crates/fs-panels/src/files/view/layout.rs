use super::{valid_name, Edit, FileManagerView, Side};
use crate::{
    files::format_modified,
    paint::{bar, label, panel, row},
    TransferDir, TransferView,
};
use fs_core::format_bytes;
use fs_ui_kit::Palette;
use gpui::{
    div, prelude::*, px, relative, rgb, uniform_list, ClickEvent, Context, Div, MouseButton, Window,
};

fn button(
    text: &'static str,
    enabled: bool,
    cx: &Context<FileManagerView>,
    on_click: impl Fn(&mut FileManagerView, &mut Window, &mut Context<FileManagerView>) + 'static,
) -> impl IntoElement {
    div()
        .id(text)
        .h(px(22.))
        .min_w_0()
        .px(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .rounded(px(3.))
        .border_color(Palette::border())
        .bg(Palette::content())
        .when(!enabled, |d| d.bg(rgb(0xf0f0f0)).text_color(rgb(0xa4a4a4)))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(Palette::hover()).border_color(rgb(0x95bde3)))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
        })
        .child(label(text))
}

fn icon(dir: bool, symlink: bool) -> Div {
    let base = div().relative().flex_shrink_0().w(px(15.)).h(px(15.));
    let base = if dir {
        base.child(
            div()
                .absolute()
                .top(px(1.))
                .w(px(7.))
                .h(px(5.))
                .rounded(px(1.))
                .bg(rgb(0xd49b32)),
        )
        .child(
            div()
                .absolute()
                .top(px(3.))
                .w_full()
                .h(px(11.))
                .rounded(px(2.))
                .border_1()
                .border_color(rgb(0xdaa23b))
                .bg(rgb(0xffd16a)),
        )
    } else {
        base.child(
            div()
                .absolute()
                .left(px(2.))
                .w(px(11.))
                .h(px(14.))
                .rounded(px(1.))
                .border_1()
                .border_color(rgb(0x819db7))
                .bg(Palette::content())
                .child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .size(px(4.))
                        .bg(rgb(0xbfd8ed)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(2.))
                        .top(px(7.))
                        .w(px(5.))
                        .h(px(1.))
                        .bg(rgb(0xb1cce0)),
                ),
        )
    };
    base.when(symlink, |d| {
        d.child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .size(px(6.))
                .rounded_full()
                .border_1()
                .border_color(Palette::content())
                .bg(Palette::accent()),
        )
    })
}

fn columns(name: Div, size: String, time: String) -> Div {
    row(22.)
        .child(
            name.w(relative(0.56))
                .min_w_0()
                .overflow_hidden()
                .px(px(5.)),
        )
        .child(label(size).w(relative(0.18)).text_right().pr(px(6.)))
        .child(label(time).w(relative(0.26)).pl(px(4.)).pr(px(3.)))
}

fn fraction(t: &TransferView) -> f32 {
    if t.total == 0 {
        if t.active {
            0.
        } else {
            1.
        }
    } else {
        (t.done as f32 / t.total as f32).min(1.)
    }
}

fn progress(t: &TransferView) -> Div {
    let part = fraction(t);
    let direction = match t.direction {
        TransferDir::Upload => "上传 →",
        TransferDir::Download => "← 下载",
    };
    let tint = if t.active {
        Palette::accent()
    } else {
        Palette::success()
    };
    row(22.)
        .flex_1()
        .gap(px(6.))
        .child(label(format!("{direction}  {}", t.name)).flex_1())
        .child(div().w(relative(0.22)).child(bar(part, tint, 6.)))
        .child(
            label(format!(
                "{} / {}",
                format_bytes(t.done),
                format_bytes(t.total)
            ))
            .text_color(Palette::muted()),
        )
        .child(
            label(format!("{:.0}%", part * 100.))
                .text_right()
                .text_color(tint)
                .flex_shrink_0(),
        )
}

impl FileManagerView {
    fn path_bar(&self, side: Side, cx: &Context<Self>) -> Div {
        let local = side == Side::Local;
        let enabled = local || self.state.remote_loaded;
        let input = if local { &self.local } else { &self.remote };
        let field = div().flex_1().min_w_0().overflow_hidden();
        let field = if enabled {
            field.child(input.clone())
        } else {
            field
                .h(px(28.))
                .px(px(6.))
                .border_1()
                .border_color(Palette::border())
                .bg(rgb(0xeeeeee))
                .text_color(Palette::muted())
                .flex()
                .items_center()
                .child(label(self.state.remote_dir.clone()))
        };
        row(34.)
            .gap(px(4.))
            .px(px(5.))
            .bg(Palette::panel())
            .child(label(if local {
                "本地文件"
            } else {
                "远程文件"
            }))
            .child(field)
            .child(button(
                "上级",
                enabled && (!local || self.state.local_dir.parent().is_some()),
                cx,
                move |this, _, cx| this.up(side, cx),
            ))
            .child(button("刷新", enabled, cx, move |this, _, cx| {
                if local {
                    this.refresh_local(cx);
                } else {
                    this.navigate(side, this.state.remote_dir.clone(), cx);
                }
            }))
            .child(button("跳转", enabled, cx, move |this, _, cx| {
                let input = if local { &this.local } else { &this.remote };
                this.navigate(side, input.read(cx).value(cx), cx);
            }))
    }

    fn actions(&self, side: Side, cx: &Context<Self>) -> Div {
        let toolbar = row(28.).px(px(5.)).gap(px(4.)).bg(Palette::panel());
        let transfer = self.state.transfer_request(side).is_some();
        if side == Side::Local {
            return toolbar.child(button("上传 →", transfer, cx, move |this, _, cx| {
                this.transfer(side, cx)
            }));
        }
        let loaded = self.state.remote_loaded;
        let selected = loaded && self.state.remote_selected.is_some();
        toolbar
            .child(button("← 下载", transfer, cx, move |this, _, cx| {
                this.transfer(side, cx)
            }))
            .child(button("新建文件夹", loaded, cx, |this, w, cx| {
                this.edit(Edit::Create, w, cx)
            }))
            .child(button("重命名", selected, cx, |this, w, cx| {
                this.edit(Edit::Rename, w, cx)
            }))
            .child(button("删除", selected, cx, |this, w, cx| {
                this.edit(Edit::Delete, w, cx)
            }))
    }

    fn edit_row(&self, cx: &Context<Self>) -> Option<Div> {
        let s = &self.state;
        let toolbar = row(34.).px(px(5.)).gap(px(5.)).bg(Palette::accent_light());
        let toolbar = if let Some(i) = s.pending_delete {
            let item = s.remote_entries.get(i)?;
            toolbar
                .child(
                    label(format!("删除 {}？", item.name))
                        .flex_1()
                        .text_color(Palette::error()),
                )
                .child(button("确认删除", true, cx, |this, _, cx| {
                    this.confirm("", cx)
                }))
        } else {
            let name = s.rename_input.as_ref().or(s.new_folder_input.as_ref())?;
            toolbar
                .child(label(if s.rename_input.is_some() {
                    "新名称"
                } else {
                    "新文件夹"
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(self.editor.clone()),
                )
                .child(button("确定", valid_name(name), cx, |this, _, cx| {
                    let text = this.editor.read(cx).value(cx);
                    this.confirm(&text, cx);
                }))
        };
        Some(toolbar.child(button("取消", true, cx, |this, _, cx| {
            this.state.cancel_edit();
            cx.notify();
        })))
    }

    fn entry(&self, side: Side, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let (name, dir, link, bytes, modified, selected) = match side {
            Side::Local => {
                let e = &s.local_entries[index];
                (
                    &e.name,
                    e.is_dir,
                    false,
                    e.size,
                    e.modified,
                    s.local_selected,
                )
            }
            Side::Remote => {
                let e = &s.remote_entries[index];
                (
                    &e.name,
                    e.is_dir,
                    e.is_symlink,
                    e.size,
                    e.modified,
                    s.remote_selected,
                )
            }
        };
        let first = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(icon(dir, link))
            .child(label(name.replace(['\n', '\r'], " ")).flex_1());
        let bytes = if dir {
            String::new()
        } else {
            format_bytes(bytes)
        };
        columns(first, bytes, format_modified(modified))
            .id(index)
            .when(selected == Some(index), |d| d.bg(Palette::selection()))
            .when(selected != Some(index), |d| {
                d.hover(|s| s.bg(Palette::hover()))
            })
            .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                this.select(side, index, e.click_count() == 2, cx);
            }))
    }

    fn pane(&self, side: Side, cx: &Context<Self>) -> impl IntoElement {
        let local = side == Side::Local;
        let (count, handle) = if local {
            (self.state.local_entries.len(), &self.local_scroll)
        } else {
            (self.state.remote_entries.len(), &self.remote_scroll)
        };
        let loaded = local || self.state.remote_loaded;
        let list = if loaded && count > 0 {
            uniform_list(
                if local { "disk-list" } else { "sftp-list" },
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter(|i| {
                            *i < if local {
                                this.state.local_entries.len()
                            } else {
                                this.state.remote_entries.len()
                            }
                        })
                        .map(|i| this.entry(side, i, cx))
                        .collect()
                }),
            )
            .track_scroll(handle)
            .size_full()
            .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(Palette::muted())
                .child(label(if loaded {
                    "（空）"
                } else {
                    "连接后显示远程文件"
                }))
                .into_any_element()
        };
        div()
            .id(if local { "local" } else { "remote" })
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .overflow_hidden()
            .child(self.path_bar(side, cx))
            .child(self.actions(side, cx))
            .when(!local, |d| d.children(self.edit_row(cx)))
            .child(
                columns(label("名称"), "大小".into(), "修改时间".into())
                    .border_y_1()
                    .border_color(Palette::border())
                    .bg(rgb(0xeeeeee)),
            )
            .child(
                div()
                    .min_h_0()
                    .w_full()
                    .flex_1()
                    .overflow_hidden()
                    .child(list),
            )
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let s = &self.state;
        let footer = row(25.)
            .px(px(6.))
            .gap(px(6.))
            .border_t_1()
            .border_color(Palette::border())
            .bg(Palette::panel())
            .text_size(px(11.5));
        let footer = if let Some(err) = &s.error {
            footer
                .child(label(err.clone()).flex_1().text_color(Palette::error()))
                .child(button("×", true, cx, |this, _, cx| {
                    this.state.error = None;
                    cx.notify();
                }))
        } else if let Some(status) = &s.status {
            footer.child(
                label(status.clone())
                    .flex_1()
                    .text_color(Palette::success()),
            )
        } else {
            footer
        };
        footer.children(s.transfer.as_ref().map(progress))
    }
}

impl Render for FileManagerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch_focus(window, cx);
        self.restore_edit_focus(window, cx);
        panel()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.pane(Side::Local, cx))
                    .child(
                        div()
                            .w(px(1.))
                            .h_full()
                            .flex_shrink_0()
                            .bg(Palette::border()),
                    )
                    .child(self.pane(Side::Remote, cx)),
            )
            .child(self.footer(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_empty_and_oversized_transfers_have_bounded_progress() {
        let mut t = TransferView {
            name: "file".into(),
            done: 0,
            total: 0,
            direction: TransferDir::Download,
            active: true,
        };
        assert_eq!(fraction(&t), 0.);
        t.active = false;
        assert_eq!(fraction(&t), 1.);
        t.total = 5;
        t.done = 7;
        assert_eq!(fraction(&t), 1.);
    }
}
