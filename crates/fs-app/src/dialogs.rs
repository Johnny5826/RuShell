use crate::{
    app::{now_secs, Confirm, RuShellApp},
    credentials::{encode, AfterSave, Form},
    rdp::credential_targets,
};
use fs_core::{format_bytes, SessionConfig};
use std::collections::HashSet;
use std::fs;
fn bytes(kb: u64) -> String {
    format_bytes(kb.saturating_mul(1024))
}
impl RuShellApp {
    fn rdp_sessions_in_folder(&self, id: &str) -> Vec<SessionConfig> {
        let mut folders = vec![id.to_owned()];
        let mut seen = HashSet::new();
        let mut index = 0;
        while let Some(parent) = folders.get(index).cloned() {
            index += 1;
            if !seen.insert(parent.clone()) {
                continue;
            }
            folders.extend(
                self.store
                    .folders()
                    .iter()
                    .filter(|folder| folder.parent_id == parent)
                    .map(|folder| folder.id.clone()),
            );
        }
        self.store
            .sessions()
            .iter()
            .filter(|session| {
                session.is_rdp() && folders.iter().any(|folder| folder == &session.parent_id)
            })
            .cloned()
            .collect()
    }

    fn cleanup_deleted_rdp_sessions(&mut self, removed: &[SessionConfig]) {
        let mut targets = Vec::new();
        for session in removed {
            let still_referenced = self.store.sessions().iter().any(|other| {
                other.is_rdp() && other.host == session.host && other.port == session.port
            });
            if !still_referenced {
                let pair = credential_targets(&session.host, session.port);
                if !targets.contains(&pair) {
                    targets.push(pair);
                }
            }

            let path = crate::rdp::rdp_file_path(&self.paths.root, session);
            if let Err(e) = fs::remove_file(path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    self.notify(format!("清理 .rdp 文件失败 · {e}"));
                }
            }
        }
        for pair in targets {
            if self.credential_store.delete(&pair).is_err() {
                self.notify("会话已删除，但未能清除旧 Windows 凭据，旧凭据可能残留");
            }
        }
    }

    pub fn save_editor(&mut self, form: &Form) -> Result<(), String> {
        let session = form.finish()?;
        let old = &form.original;
        let credentials_changed = !form.demo_rdp
            && old.is_rdp()
            && (!session.is_rdp()
                || old.host != session.host
                || old.port != session.port
                || (crate::rdp::auto_login(old) && !crate::rdp::auto_login(&session))
                || (old.user_name != session.user_name && form.password.is_empty()));
        self.store.upsert_session(session.clone())?;
        self.expanded.insert(session.parent_id.clone());
        self.selected = session.id.clone();
        if credentials_changed
            && self
                .credential_store
                .delete(&credential_targets(&old.host, old.port))
                .is_err()
        {
            self.notify("会话已保存，但未能清除旧 Windows 凭据");
        } else {
            self.notify("会话已保存");
        }
        if let AfterSave::Connect { replace } = form.after_save {
            self.connect_session(session, replace);
        }
        Ok(())
    }
    pub fn submit_password(&mut self) {
        let Some((mut session, text, remember, replace)) = self.password.take() else {
            return;
        };
        if text.is_empty() {
            self.notify("密码不能为空，请输入密码");
            self.password = Some((session, text, remember, replace));
            return;
        }
        session.password = encode(&text);
        if remember {
            if let Err(e) = self.store.upsert_session(session.clone()) {
                self.notify(format!("无法保存密码 · {e}"));
            }
        }
        self.connect_session(session, replace);
    }
    fn question(&self, target: &Confirm) -> String {
        match target {
            Confirm::Quit if self.tabs.iter().any(|t| t.rdp.is_some()) => {
                "关闭窗口、断开所有连接并关闭远程桌面？".to_owned()
            }
            Confirm::Quit => "关闭窗口并断开所有 SSH 连接？".to_owned(),
            Confirm::Close(id) if self.tabs.iter().any(|t| t.id == *id && t.rdp.is_some()) => {
                "关闭当前标签及其远程桌面窗口？".to_owned()
            }
            Confirm::Close(_) => "关闭当前标签并断开 SSH 连接？".to_owned(),
            Confirm::Session(id) => format!(
                "删除会话“{}”？",
                self.store
                    .find_session(id)
                    .map(SessionConfig::display_name)
                    .unwrap_or_default()
            ),
            Confirm::Folder(id) => format!(
                "删除文件夹“{}”及其全部子文件夹和会话？",
                self.store
                    .find_folder(id)
                    .map(|f| f.name.as_str())
                    .unwrap_or("")
            ),
            Confirm::Command(_, _) => "删除这条快捷命令？".to_owned(),
        }
    }
    pub fn confirm_action(&mut self, target: Confirm) {
        let result = match target {
            Confirm::Quit => {
                self.quit = true;
                Ok(())
            }
            Confirm::Close(id) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    self.remove_tab(i);
                }
                Ok(())
            }
            Confirm::Session(id) => {
                let removed = self
                    .store
                    .find_session(&id)
                    .filter(|session| session.is_rdp())
                    .cloned()
                    .into_iter()
                    .collect::<Vec<_>>();
                let result = self.store.delete_session(&id);
                if result.is_ok() {
                    self.cleanup_deleted_rdp_sessions(&removed);
                }
                result
            }
            Confirm::Folder(id) => {
                let removed = self.rdp_sessions_in_folder(&id);
                let result = self.store.delete_folder(&id);
                if result.is_ok() {
                    self.cleanup_deleted_rdp_sessions(&removed);
                }
                result
            }
            Confirm::Command(g, c) => {
                let Some(group) = self.config.quick_commands.get_mut(g) else {
                    return self.notify("快捷命令分组不存在");
                };
                if c >= group.commands.len() {
                    return self.notify("快捷命令不存在");
                }
                group.commands.remove(c);
                self.save();
                Ok(())
            }
        };
        if let Err(e) = result {
            self.notify(format!("操作失败 · {e}"));
        }
    }
}

use crate::{
    forms::Field,
    view::{AppView, Picker},
    widgets::*,
};
use fs_ui_kit::Palette as P;
use gpui::{prelude::*, *};

impl RuShellApp {
    pub fn dialog_name(&self) -> Option<&'static str> {
        if self.confirm.is_some() {
            Some("确认操作")
        } else if self.data_dir_dialog.is_some() {
            Some("更改数据目录")
        } else if let Some(f) = &self.editor {
            Some(
                if self.store.find_session(&f.session.id).is_some()
                    || self.tabs.iter().any(|t| t.session.id == f.session.id)
                {
                    "编辑会话"
                } else {
                    "新建会话"
                },
            )
        } else if self.password.is_some() {
            Some("输入密码")
        } else if self.quick_dialog_open() {
            Some("新增连接")
        } else if let Some(f) = &self.folder {
            Some(if f.id.is_empty() {
                "新建文件夹"
            } else {
                "重命名文件夹"
            })
        } else if self.command_editor.is_some() {
            Some("快捷命令")
        } else if self.settings {
            Some("设置")
        } else if self.system_info {
            Some("系统信息")
        } else if self.help {
            Some("帮助")
        } else {
            None
        }
    }
    pub fn cancel_dialog(&mut self) {
        if self.confirm.take().is_some()
            || self.data_dir_dialog.take().is_some()
            || self.editor.take().is_some()
            || self.password.take().is_some()
        {
            return;
        }
        if self.quick_dialog_open() {
            self.close_quick_dialog();
            return;
        }
        if self.settings {
            self.save();
        }
        self.folder = None;
        self.command_editor = None;
        self.system_info = false;
        self.help = false;
        self.settings = false;
    }
    pub fn submit_form(&mut self) {
        if let Some(target) = self.confirm.take() {
            self.confirm_action(target);
        } else if let Some(dialog) = self.data_dir_dialog.take() {
            if dialog.preview {
                self.notify("演示模式，数据目录未更改");
            } else {
                match self.switch_data_dir(&dialog.target, dialog.migrate) {
                    Ok(message) => self.notify(message),
                    Err(e) => self.notify(format!("更改数据目录失败 · {e}")),
                }
            }
        } else if let Some(mut form) = self.editor.take() {
            if let Err(err) = self.save_editor(&form) {
                form.error = err;
                self.editor = Some(form);
            }
        } else if self.password.is_some() {
            self.submit_password();
        } else if self.quick_dialog_open() {
            self.submit_quick();
        } else if let Some(f) = self.folder.take() {
            if f.name.trim().is_empty() {
                self.notify("请输入文件夹名称");
                self.folder = Some(f);
                return;
            }
            let result = if f.id.is_empty() {
                self.store.new_folder(&f.parent_id, &f.name)
            } else {
                self.store.upsert_folder(f.clone()).map(|_| f.clone())
            };
            match result {
                Ok(folder) => {
                    self.selected = folder.id;
                    self.expanded.insert(folder.parent_id);
                }
                Err(e) => {
                    self.notify(e);
                    self.folder = Some(f);
                }
            }
        } else if let Some((g, index, mut cmd)) = self.command_editor.take() {
            if cmd.name.trim().is_empty() || cmd.command.trim().is_empty() {
                self.notify("请输入名称和命令");
                self.command_editor = Some((g, index, cmd));
                return;
            }
            let Some(group) = self.config.quick_commands.get_mut(g) else {
                self.notify("快捷命令分组不存在");
                self.command_editor = Some((g, index, cmd));
                return;
            };
            cmd.parent_id = group.id.clone();
            cmd.modified_time = (now_secs() * 1000.) as i64;
            if let Some(i) = index {
                if let Some(existing) = group.commands.get_mut(i) {
                    *existing = cmd;
                } else {
                    self.notify("快捷命令不存在");
                    self.command_editor = Some((g, Some(i), cmd));
                    return;
                }
            } else {
                cmd.id = SessionConfig::gen_id();
                cmd.create_time = cmd.modified_time;
                group.commands.push(cmd);
            }
            self.save();
        } else {
            self.cancel_dialog();
        }
    }
}

impl AppView {
    pub fn cancel(&mut self) {
        if self.picker.take().is_none() {
            self.model.cancel_dialog();
        }
    }
    pub fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.submit_form(cx);
        if self.model.quit {
            self.model.shutdown();
            w.remove_window();
        }
    }
    pub fn submit_form(&mut self, cx: &mut Context<Self>) {
        if self.picker.take().is_none() {
            self.model.submit_form();
            cx.notify();
        }
    }
    pub fn dialog(&mut self, title: &'static str, w: &Window, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let (width, submit, body) =
            if let Some(target) = &a.confirm {
                (386., "确定", div().py(px(8.)).child(a.question(target)))
            } else if let Some(dialog) = &a.data_dir_dialog {
                let directory = |name: &'static str, path: &std::path::Path| {
                    row()
                        .items_start()
                        .gap(px(14.))
                        .child(muted(name).flex_none())
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .text_color(P::accent())
                                .child(path.display().to_string()),
                        )
                };
                let mut body = col()
                    .gap(px(12.))
                    .child(directory("当前目录", &a.paths.root))
                    .child(directory("目标目录", &dialog.target))
                    .child(div().h(px(1.)).bg(P::border()));
                if dialog.existing {
                    body = body.child(div().child(
                        "目标目录已有 RuShell 数据，将直接使用其中的配置与会话，不会覆盖。",
                    ));
                } else {
                    body = body
                        .child(
                            check(
                                "migrate-data",
                                "将现有会话、配置、主机密钥与远程桌面连接文件复制到新目录",
                                dialog.migrate,
                            )
                            .on_click(act(cx, |v| {
                                if let Some(d) = v.model.data_dir_dialog.as_mut() {
                                    d.migrate = !d.migrate;
                                }
                            })),
                        )
                        .child(
                            div()
                                .text_color(P::muted())
                                .child("原目录文件保留，不复制下载内容。取消勾选将使用默认配置。"),
                        );
                }
                (552., "更改", body)
            } else if a.editor.is_some() {
                (508., "保存", self.connection_form(true, cx))
            } else if let Some((session, text, remember, _)) = &a.password {
                let body = col()
                    .gap(px(10.))
                    .child(heading(session.addr()))
                    .when(session.is_legacy_encrypted_password(), |d| {
                        d.child(
                            div()
                                .text_color(P::warning())
                                .child("旧版密码无法直接使用，请重新输入。"),
                        )
                    })
                    .child(self.fields.input(Field::Prompt, text, "请输入密码", cx))
                    .child(
                        check("save-secret", "保存到此会话（仅本地混淆）", *remember).on_click(
                            act(cx, |v| {
                                let p = v.model.password.as_mut().unwrap();
                                p.2 = !p.2;
                            }),
                        ),
                    );
                (386., "连接", body)
            } else if a.quick_dialog_open() {
                (476., "连接", self.connection_form(false, cx))
            } else if let Some(f) = &a.folder {
                (
                    356.,
                    "保存",
                    div().child(self.fields.input(Field::Folder, &f.name, "文件夹名称", cx)),
                )
            } else if let Some((g, _, cmd)) = &a.command_editor {
                let body = col()
                    .gap(px(10.))
                    .child(form_row(
                        "分组",
                        label(a.config.quick_commands[*g].name.clone()),
                    ))
                    .child(form_row(
                        "名称",
                        self.fields
                            .input(Field::QuickName, &cmd.name, "快捷命令名称", cx),
                    ))
                    .child(form_row(
                        "命令",
                        self.fields
                            .input(Field::QuickText, &cmd.command, "输入命令", cx),
                    ));
                (468., "保存", body)
            } else if a.settings {
                (596., "完成", self.settings(cx))
            } else if a.system_info {
                (552., "关闭", self.system_info())
            } else {
                (448., "关闭", help())
            };
        let max = (w.viewport_size().height - px(136.)).max(px(240.));
        let card = col()
            .w(px(width))
            .rounded(px(5.))
            .overflow_hidden()
            .shadow_lg()
            .bg(P::content())
            .border_1()
            .border_color(P::border())
            .child(
                row()
                    .h(px(42.))
                    .flex_none()
                    .bg(P::panel())
                    .border_b_1()
                    .border_color(P::border())
                    .px(px(14.))
                    .child(heading(title).text_size(px(16.)).flex_1())
                    .child(
                        icon("x", "×")
                            .text_size(px(19.))
                            .on_click(act(cx, |v| v.cancel())),
                    ),
            )
            .child(
                col()
                    .id(title)
                    .max_h(max)
                    .overflow_y_scroll()
                    .p(px(18.))
                    .child(body.flex_none()),
            )
            .child(
                row()
                    .justify_end()
                    .gap(px(9.))
                    .h(px(51.))
                    .px(px(16.))
                    .border_t_1()
                    .border_color(P::border())
                    .flex_none()
                    .when(!matches!(submit, "完成" | "关闭"), |d| {
                        d.child(
                            button("cancel", "取消")
                                .w(px(72.))
                                .on_click(act(cx, |v| v.cancel())),
                        )
                    })
                    .child(
                        primary("ok", submit).on_click(cx.listener(move |v, _, w, cx| {
                            if submit == "关闭" {
                                v.cancel();
                            } else {
                                v.submit(w, cx);
                            }
                            cx.notify();
                        })),
                    ),
            );
        row()
            .absolute()
            .inset_0()
            .justify_center()
            .bg(rgba(0x00000028))
            .occlude()
            .child(card)
            .when_some(self.picker, |d, picker| {
                d.child(self.picker_list(picker, cx))
            })
    }
    fn browse_data_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // GPUI 0.3's PathPromptOptions cannot set the initial folder on Windows.
        #[cfg(windows)]
        let selected = rfd::AsyncFileDialog::new()
            .set_title("选择数据目录")
            .set_parent(window)
            .set_directory(&self.model.paths.root)
            .pick_folder();
        #[cfg(not(windows))]
        let selected = {
            let _ = window;
            cx.prompt_for_paths(PathPromptOptions {
                directories: true,
                files: false,
                multiple: false,
                prompt: Some("选择数据目录".into()),
            })
        };
        cx.spawn(async move |this, cx| {
            #[cfg(windows)]
            let path = selected.await.map(|file| file.path().to_owned());
            #[cfg(not(windows))]
            let path = selected
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|paths| paths.into_iter().next());
            if let Some(path) = path {
                let _ = this.update(cx, |v, cx| {
                    if v.model.dialog_name() == Some("设置") {
                        v.model.request_data_dir(&path);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    fn settings(&mut self, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let c = &a.config;
        let path = a.paths.root.display().to_string();
        let mut body = col()
            .gap(px(9.))
            .child(form_row(
                "终端主题",
                row()
                    .gap(px(9.))
                    .child(
                        button("theme", format!("{}   ▾", c.theme))
                            .on_click(act(cx, |v| v.picker = Some(Picker::Theme))),
                    )
                    .child(preview(&a.themes[a.theme_index])),
            ))
            .child(form_row(
                "等宽字体",
                button(
                    "font",
                    format!("{}   ▾", font_display_name(&c.en_font_name)),
                )
                .on_click(act(cx, |v| v.picker = Some(Picker::Font))),
            ))
            .child(form_row(
                "终端字号",
                stepper(0, format!("{} px", c.font_size), cx),
            ))
            .child(
                div()
                    .border_t_1()
                    .border_color(P::border())
                    .pt(px(6.))
                    .child(
                        check("background", "启用终端背景图片", c.bg_img_enable).on_click(act(
                            cx,
                            |v| {
                                v.model.config.bg_img_enable = !v.model.config.bg_img_enable;
                                v.model.changed();
                            },
                        )),
                    ),
            );
        if c.bg_img_enable {
            body = body
                .child(form_row(
                    "背景图片",
                    button("background-file", format!("{}   ▾", c.bg_img))
                        .on_click(act(cx, |v| v.picker = Some(Picker::Background))),
                ))
                .child(form_row(
                    "模糊度",
                    stepper(1, format!("{}", c.bg_img_blur_level), cx),
                ))
                .child(form_row(
                    "附加遮罩",
                    stepper(2, format!("{} %", a.shade), cx),
                ));
        }
        body = body.child(
            row()
                .gap(px(16.))
                .flex_wrap()
                .child(
                    check("show-sidebar", "显示左侧监控栏", c.show_sidebar).on_click(act(
                        cx,
                        |v| {
                            v.model.config.show_sidebar = !v.model.config.show_sidebar;
                            v.model.changed();
                        },
                    )),
                )
                .child(
                    check("show-bottom", "显示底部面板", a.show_bottom).on_click(act(cx, |v| {
                        v.model.show_bottom = !v.model.show_bottom;
                        v.model.changed();
                    })),
                )
                .child(
                    check("confirm", "确认关闭", c.confirm_close).on_click(act(cx, |v| {
                        v.model.config.confirm_close = !v.model.config.confirm_close;
                        v.model.changed();
                    })),
                ),
        );
        body.child(
            row()
                .border_t_1()
                .border_color(P::border())
                .pt(px(9.))
                .gap(px(8.))
                .child(heading("数据目录").flex_none())
                .child(muted(path.clone()).flex_1())
                .child(
                    button("change-data", "更改…")
                        .px(px(8.))
                        .on_click(cx.listener(|v, _, w, cx| v.browse_data_dir(w, cx))),
                )
                .when(a.paths.root != a.paths.anchor_dir, |d| {
                    d.child(
                        button("restore-data", "恢复默认")
                            .px(px(8.))
                            .on_click(act(cx, |v| {
                                let anchor = v.model.paths.anchor_dir.clone();
                                v.model.request_data_dir(&anchor);
                            })),
                    )
                })
                .child(
                    button("copy-data", "复制")
                        .px(px(8.))
                        .on_click(copy(cx, path)),
                ),
        )
        .child(muted(concat!("RuShell 版本 ", env!("CARGO_PKG_VERSION"))))
    }
    fn picker_list(&self, picker: Picker, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let names = match picker {
            Picker::Theme => a.themes.iter().map(|t| t.name.clone()).collect(),
            Picker::Font => a.fonts.clone(),
            Picker::Background => (1..=5).map(|i| format!("bg{i}.jpg")).collect(),
            Picker::Encoding => [
                "UTF-8",
                "GBK",
                "GB18030",
                "Big5",
                "Shift_JIS",
                "EUC-JP",
                "EUC-KR",
                "ISO-8859-1",
            ]
            .map(String::from)
            .to_vec(),
        };
        let mut list = col()
            .id("picker-list")
            .max_h(px(396.))
            .overflow_y_scroll()
            .w(px(358.))
            .p(px(5.))
            .bg(P::content())
            .rounded(px(4.))
            .shadow_lg()
            .occlude();
        for (i, name) in names.into_iter().enumerate() {
            let selected = match picker {
                Picker::Theme => a.theme_index == i,
                Picker::Font => a.config.en_font_name == name,
                Picker::Background => a.config.bg_img == name,
                Picker::Encoding => a
                    .editor
                    .as_ref()
                    .is_some_and(|f| f.session.terminal_encoding == name),
            };
            let display_name = if picker == Picker::Font {
                font_display_name(&name)
            } else {
                &name
            };
            list = list.child(
                item(("option", i))
                    .h(px(28.))
                    .w_full()
                    .px(px(8.))
                    .gap(px(4.))
                    .when(selected, |r| r.bg(P::selection()))
                    .child(label(display_name.to_owned()).flex_1())
                    .when(picker == Picker::Theme, |r| r.child(preview(&a.themes[i])))
                    .on_click(act(cx, move |v| {
                        let a = &mut v.model;
                        match picker {
                            Picker::Theme => {
                                a.theme_index = i;
                                a.config.theme = name.clone();
                            }
                            Picker::Font => a.config.en_font_name = name.clone(),
                            Picker::Background => a.config.bg_img = name.clone(),
                            Picker::Encoding => {
                                if let Some(form) = a.form_mut(true) {
                                    form.session.terminal_encoding = name.clone();
                                }
                            }
                        }
                        if picker != Picker::Encoding {
                            a.changed();
                        }
                        v.picker = None;
                    })),
            );
        }
        row()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000016))
            .justify_center()
            .occlude()
            .child(list.on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.picker = None;
                cx.notify();
            })))
    }
    fn system_info(&self) -> Div {
        let Some(m) = self.model.current().map(|t| &t.monitor) else {
            return muted("尚未连接服务器");
        };
        let Some(s) = &m.snapshot else {
            return muted("等待监控采样");
        };
        let mut d = col().gap(px(4.));
        for (key, value) in [
            ("主机名", m.hostname.clone()),
            ("内核", m.kernel.clone()),
            ("IP 地址", m.ip.clone()),
            ("运行时间", fs_panels::format_duration(s.uptime_secs)),
            (
                "系统负载",
                format!("{:.2}  {:.2}  {:.2}", s.load[0], s.load[1], s.load[2]),
            ),
            ("CPU 使用率", format!("{:.1} %", m.cpu_usage)),
            (
                "内存",
                format!("{} / {}", bytes(s.mem.used_kb()), bytes(s.mem.total_kb)),
            ),
            (
                "交换空间",
                format!(
                    "{} / {}",
                    bytes(s.mem.swap_total_kb.saturating_sub(s.mem.swap_free_kb)),
                    bytes(s.mem.swap_total_kb)
                ),
            ),
        ] {
            d = d.child(form_row(key, label(value)));
        }
        d = d.child(heading("磁盘使用情况").mt(px(8.)));
        for disk in &s.disks {
            d = d.child(
                row()
                    .gap(px(8.))
                    .child(label(disk.filesystem.clone()).flex_1())
                    .child(label(disk.mount.clone()).flex_1())
                    .child(label(format!(
                        "{} / {}",
                        bytes(disk.used_kb),
                        bytes(disk.total_kb)
                    ))),
            );
        }
        d
    }
}

pub(crate) fn font_display_name(filename: &str) -> &str {
    let stem = match filename.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("ttf") => stem,
        _ => filename,
    };
    match stem {
        "Consola" => "Consolas",
        "Inconsolatat" => "Inconsolata",
        _ => stem,
    }
}

fn preview(theme: &fs_core::TerminalTheme) -> Div {
    let mut strip = row().rounded(px(2.)).overflow_hidden();
    for c in std::iter::once(&theme.background).chain(theme.ansi.iter().take(8)) {
        strip = strip.child(
            div()
                .w(px(13.))
                .h(px(16.))
                .bg(rgb(u32::from_be_bytes([0, c.0, c.1, c.2]))),
        );
    }
    strip
}
fn stepper(which: usize, value: String, cx: &mut Context<AppView>) -> Div {
    let step = |direction: i32| {
        act(cx, move |v| {
            let a = &mut v.model;
            match which {
                0 => a.config.font_size = (a.config.font_size + direction as f32).clamp(8., 24.),
                1 => {
                    a.config.bg_img_blur_level =
                        (a.config.bg_img_blur_level + direction).clamp(0, 10)
                }
                _ => a.shade = (a.shade as i32 + direction * 5).clamp(0, 50) as u8,
            }
            a.changed();
        })
    };
    row()
        .child(button(("minus", which), "−").on_click(step(-1)))
        .child(label(value).w(px(76.)).text_center())
        .child(button(("plus", which), "+").on_click(step(1)))
}
fn help() -> Div {
    let mut d = col().gap(px(8.)).child(heading("RuShell · 快捷键"));
    for (key, desc) in [
        ("Ctrl + Shift + T", "新建标签页"),
        ("Ctrl + Shift + W", "关闭当前标签"),
        ("Ctrl + Tab", "下一个会话"),
        ("Ctrl + Shift + Tab", "上一个会话"),
        ("Ctrl + Shift + C", "复制终端选区"),
        ("Ctrl + V / Ctrl + Shift + V", "粘贴到终端"),
        ("Ctrl + W", "发送给 Shell"),
        ("F11", "切换全屏"),
    ] {
        d = d.child(row().child(muted(key).w(px(200.))).child(desc));
    }
    d.child(
        div()
            .text_color(P::muted())
            .mt(px(8.))
            .child("点击左上角文件夹管理会话。双击连接，右键编辑。拖动面板边缘可调整大小。"),
    )
}
