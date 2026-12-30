use crate::{
    app::RuShellApp,
    credentials::Form,
    view::{AppView, Picker},
    widgets::*,
};
use fs_core::{AUTH_PASSWORD, AUTH_PUBLICKEY, CONNECTION_RDP, CONNECTION_SSH};
use fs_ui_kit::{Palette as P, TextInput, TextInputEvent};
use gpui::{prelude::*, *};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Search,
    Command,
    Name,
    Host,
    Port,
    User,
    Password,
    KeyPath,
    Passphrase,
    Width,
    Height,
    Note,
    Prompt,
    Folder,
    QuickName,
    QuickText,
    Parameter,
}

struct BoundInput {
    input: Entity<TextInput>,
    hint: &'static str,
    _subscription: Subscription,
}

#[derive(Default)]
pub struct Fields {
    inputs: HashMap<(bool, Field), BoundInput>,
    values: HashMap<(bool, Field), String>,
    visible: Vec<(bool, Field)>,
    modal: bool,
}
impl Fields {
    pub fn start(&mut self) {
        self.visible.clear();
        self.values.clear();
        self.modal = false;
    }
    pub fn begin_modal(&mut self) {
        self.modal = true;
    }
    pub fn finish(&mut self) {
        self.inputs.retain(|key, _| self.visible.contains(key));
    }
    pub fn focused_visible(&self, w: &Window, cx: &App) -> bool {
        self.visible.iter().any(|key| {
            key.0 == self.modal
                && self
                    .inputs
                    .get(key)
                    .is_some_and(|bound| bound.input.focus_handle(cx).is_focused(w))
        })
    }
    pub fn sync_values(&mut self, w: &mut Window, cx: &mut Context<AppView>) {
        let updates: Vec<_> = self.values.drain().collect();
        for (key, value) in updates {
            let Some(bound) = self.inputs.get(&key) else {
                continue;
            };
            if bound.input.read(cx).value(cx) != value {
                bound
                    .input
                    .update(cx, |input, cx| input.set_value_in(value, w, cx));
            }
        }
    }
    pub fn focus(&self, key: Field, w: &mut Window, cx: &mut App) -> bool {
        let Some(f) = self.inputs.get(&(self.modal, key)) else {
            return false;
        };
        w.focus(&f.input.focus_handle(cx), cx);
        true
    }
    pub fn focus_first(&self, fallback: &FocusHandle, w: &mut Window, cx: &mut App) {
        if let Some((_, key)) = self.visible.iter().find(|(modal, _)| *modal == self.modal) {
            if !self.focus(*key, w, cx) {
                w.focus(fallback, cx);
            }
        } else {
            w.focus(fallback, cx);
        }
    }
    pub fn cycle(&self, reverse: bool, w: &mut Window, cx: &mut App) -> bool {
        let fields: Vec<_> = self
            .visible
            .iter()
            .filter(|(m, _)| *m == self.modal)
            .filter_map(|key| self.inputs.get(key))
            .map(|bound| bound.input.focus_handle(cx))
            .collect();
        let Some(i) = fields.iter().position(|f| f.is_focused(w)) else {
            return false;
        };
        let n = fields.len();
        w.focus(&fields[(i + if reverse { n - 1 } else { 1 }) % n], cx);
        true
    }
    pub fn input(
        &mut self,
        field: Field,
        value: &str,
        hint: &'static str,
        cx: &mut Context<AppView>,
    ) -> Entity<TextInput> {
        let key = (self.modal, field);
        self.visible.push(key);
        self.values.insert(key, value.to_owned());
        let bound = self.inputs.entry(key).or_insert_with(|| {
            let masked = matches!(
                field,
                Field::Password | Field::Passphrase | Field::Prompt | Field::Parameter
            );
            let input = cx.new(|cx| TextInput::new(hint, value, masked, cx));
            let sub = cx.subscribe(&input, move |view, _, event: &TextInputEvent, cx| {
                if view.model.modal() != key.0 {
                    return;
                }
                match event {
                    TextInputEvent::Changed(s) => {
                        view.model.change_field(field, s);
                        if field != Field::Search {
                            return;
                        }
                    }
                    TextInputEvent::Submit(_) => {
                        if key.0 {
                            if view.picker.is_none() && !view.model.explicit_consent_required() {
                                view.submit_form(cx);
                            }
                        } else if field == Field::Command {
                            view.model.submit_command();
                        }
                    }
                    TextInputEvent::Cancel => {
                        if key.0 {
                            view.cancel();
                        } else if field == Field::Search {
                            view.model.search.clear();
                        }
                    }
                }
                cx.notify();
            });
            BoundInput {
                input,
                hint,
                _subscription: sub,
            }
        });
        if bound.hint != hint {
            bound.hint = hint;
            bound.input.update(cx, |f, cx| f.set_placeholder(hint, cx));
        }
        bound.input.clone()
    }
}
impl RuShellApp {
    pub fn form_mut(&mut self, edit: bool) -> Option<&mut Form> {
        if edit {
            self.editor.as_mut()
        } else {
            self.active
                .checked_sub(self.tabs.len())
                .and_then(|index| self.drafts.get_mut(index))
        }
    }
    pub(crate) fn change_field(&mut self, field: Field, text: &str) {
        let dest = match field {
            Field::Search => &mut self.search,
            Field::Command => &mut self.tabs[self.active].command,
            Field::Parameter => &mut *self.quick_input.as_mut().unwrap().1,
            Field::Prompt => &mut self.password.as_mut().unwrap().1,
            Field::Folder => &mut self.folder.as_mut().unwrap().name,
            Field::QuickName => &mut self.command_editor.as_mut().unwrap().2.name,
            Field::QuickText => &mut self.command_editor.as_mut().unwrap().2.command,
            _ => {
                // Both forms are modal, but quick connections write to the active draft.
                let edit = self.editor.is_some();
                if !edit && !self.quick_dialog_open() {
                    return;
                }
                let Some(f) = self.form_mut(edit) else {
                    return;
                };
                match field {
                    Field::Name => &mut f.session.name,
                    Field::Host => &mut f.session.host,
                    Field::Port => &mut f.port,
                    Field::User => &mut f.session.user_name,
                    Field::Password => &mut f.password,
                    Field::KeyPath => &mut f.path,
                    Field::Passphrase => &mut f.passphrase,
                    Field::Width => &mut f.width,
                    Field::Height => &mut f.height,
                    Field::Note => &mut f.session.description,
                    _ => unreachable!(),
                }
            }
        };
        if matches!(
            field,
            Field::Passphrase | Field::Prompt | Field::Parameter | Field::Password
        ) {
            zeroize::Zeroize::zeroize(dest);
        }
        text.clone_into(dest);
    }
}

impl AppView {
    pub fn connection_form(&mut self, edit: bool, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let f = if edit {
            let Some(form) = a.editor.as_ref() else {
                return div();
            };
            form
        } else {
            let Some(index) = a.active.checked_sub(a.tabs.len()) else {
                return div();
            };
            let Some(form) = a.drafts.get(index) else {
                return div();
            };
            form
        };
        let s = &f.session;
        let rdp = s.is_rdp();
        let mut body = col().gap(px(8.)).flex_none();

        if edit {
            body = body.child(form_row(
                "名称",
                self.fields
                    .input(Field::Name, &s.name, "默认使用主机地址", cx),
            ));
        }
        let types = row()
            .gap(px(5.))
            .child(
                choice(("type-ssh", edit as usize), "SSH", !rdp).on_click(act(cx, move |v| {
                    if let Some(form) = v.model.form_mut(edit) {
                        form.switch_type(CONNECTION_SSH);
                    }
                })),
            )
            .child(
                choice(("type-rdp", edit as usize), "Windows 远程", rdp).on_click(act(
                    cx,
                    move |v| {
                        if let Some(form) = v.model.form_mut(edit) {
                            form.switch_type(CONNECTION_RDP);
                        }
                    },
                )),
            );
        body = body.child(form_row("连接类型", types)).child(form_row(
            "主机 / IP",
            self.fields
                .input(Field::Host, &s.host, "域名或 IP 地址", cx),
        ));
        if edit && rdp {
            body = body.child(
                heading("Windows 远程设置")
                    .mt(px(2.))
                    .text_color(P::accent()),
            );
        }
        body = body
            .child(form_row(
                "端口",
                self.fields
                    .input(Field::Port, &f.port, if rdp { "3389" } else { "22" }, cx),
            ))
            .child(form_row(
                "用户名",
                self.fields.input(
                    Field::User,
                    &s.user_name,
                    if rdp {
                        "Administrator"
                    } else {
                        "请输入用户名"
                    },
                    cx,
                ),
            ));
        let key = s.authentication_type == AUTH_PUBLICKEY;
        if !rdp {
            body = body.child(form_row(
                "认证方式",
                row()
                    .gap(px(5.))
                    .child(
                        choice(("auth-pass", edit as usize), "密码", !key).on_click(act(
                            cx,
                            move |v| {
                                if let Some(form) = v.model.form_mut(edit) {
                                    form.session.authentication_type = AUTH_PASSWORD;
                                }
                            },
                        )),
                    )
                    .child(
                        choice(("auth-key", edit as usize), "私钥", key).on_click(act(
                            cx,
                            move |v| {
                                if let Some(form) = v.model.form_mut(edit) {
                                    form.session.authentication_type = AUTH_PUBLICKEY;
                                }
                            },
                        )),
                    ),
            ));
        }
        if !rdp && key {
            body = body
                .child(form_row(
                    "私钥路径",
                    row()
                        .gap(px(5.))
                        .child(grow().child(self.fields.input(
                            Field::KeyPath,
                            &f.path,
                            "输入私钥文件完整路径",
                            cx,
                        )))
                        .child(
                            button(("browse-key", edit as usize), "浏览").on_click(
                                cx.listener(move |v, _, _, cx| v.browse_key_file(edit, cx)),
                            ),
                        ),
                ))
                .child(form_row(
                    "私钥口令",
                    self.fields.input(
                        Field::Passphrase,
                        &f.passphrase,
                        if edit { "留空保持不变" } else { "可选" },
                        cx,
                    ),
                ));
        } else {
            let hint = if s.is_legacy_encrypted_password() {
                if rdp {
                    "旧密文需重输，留空由 Windows 提示"
                } else {
                    "旧密文需重新输入密码"
                }
            } else if s
                .extra
                .get(crate::credentials::PASSWORD_STORED)
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                "已安全保存，留空保持不变"
            } else if !s.password.is_empty() {
                "已保存，留空保持不变"
            } else if rdp {
                "留空由 Windows 提示输入"
            } else {
                "请输入密码"
            };
            body = body.child(form_row(
                "密码",
                self.fields.input(Field::Password, &f.password, hint, cx),
            ));
        }
        let stored = if key && !rdp {
            crate::credentials::PASSPHRASE_STORED
        } else {
            crate::credentials::PASSWORD_STORED
        };
        let stored_securely = s
            .extra
            .get(stored)
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if edit && (stored_securely || (!key && !s.password.is_empty())) {
            body = body.child(form_row(
                "",
                col()
                    .when(stored_securely, |d| {
                        d.child(muted("已安全保存（Windows DPAPI / macOS 钥匙串）"))
                    })
                    .child(
                        check(
                            "clear-saved",
                            if key {
                                "清除已保存私钥口令"
                            } else {
                                "清除已保存密码"
                            },
                            if key {
                                f.clear_passphrase
                            } else {
                                f.clear_password
                            },
                        )
                        .on_click(act(cx, move |v| {
                            if let Some(f) = v.model.editor.as_mut() {
                                if key {
                                    f.clear_passphrase = !f.clear_passphrase;
                                } else {
                                    f.clear_password = !f.clear_password;
                                }
                            }
                        })),
                    ),
            ));
        }
        if rdp {
            if edit {
                let custom = s.custom_size && !s.fullscreen;
                let mut res = row().gap(px(5.));
                for (mode, name, selected) in [
                    (0, "1920 × 1080", !custom && !s.fullscreen),
                    (1, "自定义", custom),
                    (2, "全屏显示", s.fullscreen),
                ] {
                    res = res.child(choice(("res", mode as usize), name, selected).on_click(act(
                        cx,
                        move |v| {
                            if let Some(form) = v.model.form_mut(true) {
                                form.session.custom_size = mode == 1;
                                form.session.fullscreen = mode == 2;
                            }
                        },
                    )));
                }
                body = body.child(form_row("分辨率", res));
                if custom {
                    body = body.child(form_row(
                        "宽 × 高",
                        row()
                            .gap(px(6.))
                            .child(grow().child(self.fields.input(
                                Field::Width,
                                &f.width,
                                "640–7680",
                                cx,
                            )))
                            .child("×")
                            .child(grow().child(self.fields.input(
                                Field::Height,
                                &f.height,
                                "480–4320",
                                cx,
                            ))),
                    ));
                }
            }
            body = body
                .child(form_row(
                    "",
                    row()
                        .gap(px(14.))
                        .child(
                            check(
                                ("drives", edit as usize),
                                "允许驱动器重定向",
                                s.drivestoredirect,
                            )
                            .on_click(act(cx, move |v| {
                                if let Some(form) = v.model.form_mut(edit) {
                                    form.session.drivestoredirect = !form.session.drivestoredirect;
                                }
                            })),
                        )
                        .when(edit, |r| {
                            r.child(check("accel", "网络加速", s.accelerate).on_click(act(
                                cx,
                                |v| {
                                    if let Some(form) = v.model.form_mut(true) {
                                        form.session.accelerate = !form.session.accelerate;
                                    }
                                },
                            )))
                        }),
                ))
                .child(form_row(
                    "",
                    check(
                        ("login", edit as usize),
                        "自动登录（Windows 凭据管理器）",
                        f.rdp_auto_login,
                    )
                    .on_click(act(cx, move |v| {
                        if let Some(form) = v.model.form_mut(edit) {
                            form.rdp_auto_login = !form.rdp_auto_login;
                        }
                    })),
                ));
            if s.drivestoredirect || f.rdp_auto_login {
                body = body.child(div().text_color(P::warning()).child(
                    "重定向会开放本地磁盘。自动登录可持久保存 Windows 凭据，连接前需授权。",
                ));
            }
        } else if edit {
            body = body.child(form_row(
                "终端编码",
                button("encoding", format!("{}    ▾", s.terminal_encoding))
                    .on_click(act(cx, |v| v.picker = Some(Picker::Encoding))),
            ));
        }
        if edit {
            body = body.child(form_row(
                "备注",
                self.fields.input(Field::Note, &s.description, "可选", cx),
            ));
        } else {
            body = body.child(form_row(
                "",
                check("remember", "记住密码", f.remember).on_click(act(cx, |v| {
                    if let Some(form) = v.model.form_mut(false) {
                        form.remember = !form.remember;
                    }
                })),
            ));
        }
        if !f.error.is_empty() {
            body = body.child(div().text_color(P::error()).child(f.error.clone()));
        }
        body
    }
    fn browse_key_file(&mut self, edit: bool, cx: &mut Context<Self>) {
        let selected = cx.prompt_for_paths(PathPromptOptions {
            directories: false,
            files: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = selected.await {
                if let Some(path) = paths.first() {
                    let _ = this.update(cx, |v, cx| {
                        let path = path.to_string_lossy().to_string();
                        if (edit && v.model.editor.is_some())
                            || (!edit && v.model.quick_dialog_open())
                        {
                            if let Some(form) = v.model.form_mut(edit) {
                                form.path = path;
                            }
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }
}
