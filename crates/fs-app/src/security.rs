use crate::{app::RuShellApp, view::AppView, widgets::*};
use fs_core::config::*;
use fs_ssh::KnownHostEntry;
use fs_ui_kit::Palette as P;
use gpui::{prelude::*, *};

pub const HOST_POLICIES: [(&str, &str); 3] = [
    (HOST_KEY_ASK, "询问确认（推荐）"),
    (HOST_KEY_STRICT, "严格（仅接受已知主机）"),
    (HOST_KEY_ACCEPT_NEW, "自动接受新主机（不推荐）"),
];
pub const TRANSFER_POLICIES: [(&str, &str); 3] = [
    (TRANSFER_RENAME, "自动重命名（推荐）"),
    (TRANSFER_ASK, "每次询问"),
    (TRANSFER_OVERWRITE, "覆盖已有文件"),
];
pub fn policy_label(options: &[(&str, &'static str)], value: &str) -> &'static str {
    options
        .iter()
        .find(|p| p.0 == value)
        .unwrap_or(&options[0])
        .1
}

impl RuShellApp {
    pub fn explicit_consent_required(&self) -> bool {
        !self.pending_host_keys.is_empty()
            || self.pending_rdp.is_some()
            || self.pending_conflict().is_some()
    }

    pub fn read_known_hosts(&self) -> Result<Vec<KnownHostEntry>, String> {
        let path = &self.paths.known_hosts_path;
        let entries = fs_ssh::list_known_hosts(path)?;
        // The backend tolerates malformed lines. Surface them before presenting an incomplete list.
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let count = text
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .count();
                if count != entries.len() {
                    return Err("已知主机文件包含无效记录，请检查 known_hosts".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("读取已知主机文件失败 · {e}")),
        }
        Ok(entries)
    }
    pub fn show_known_hosts(&mut self) {
        self.known_hosts = Some(self.read_known_hosts());
    }
    pub fn forget_host(&mut self, entry: &KnownHostEntry) {
        match fs_ssh::remove_known_host(
            &self.paths.known_hosts_path,
            &entry.host,
            entry.port,
            &entry.key_type,
            &entry.fingerprint,
        ) {
            Ok(true) => self.notify("已删除主机密钥"),
            Ok(false) => self.notify("记录已更改或不存在"),
            Err(e) => self.notify(format!("删除主机密钥失败 · {e}")),
        }
        self.show_known_hosts();
    }
}

impl AppView {
    pub fn known_hosts_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut body = col()
            .gap(px(10.))
            .child(muted("删除后再次连接将按当前主机密钥策略处理。"));
        match &self.model.known_hosts {
            Some(Err(e)) => body.child(div().text_color(P::error()).child(e.clone())),
            Some(Ok(entries)) if !entries.is_empty() => {
                for (i, entry) in entries.iter().cloned().enumerate() {
                    body = body.child(
                        row()
                            .gap(px(8.))
                            .py(px(7.))
                            .border_t_1()
                            .border_color(P::border())
                            .child(
                                col()
                                    .flex_1()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                                        "{}:{}  ·  {}",
                                        entry.host, entry.port, entry.key_type
                                    )))
                                    .child(
                                        div()
                                            .font_family("Consolas")
                                            .child(entry.fingerprint.clone()),
                                    ),
                            )
                            .child(
                                button(("copy-host", i), "复制")
                                    .on_click(copy(cx, entry.fingerprint.clone())),
                            )
                            .child(
                                button(("remove-host", i), "删除")
                                    .text_color(P::error())
                                    .on_click(act(cx, move |v| v.model.forget_host(&entry))),
                            ),
                    );
                }
                body
            }
            _ => body.child(muted("暂无已知主机").py(px(14.))),
        }
    }

    pub fn host_key_panel(&self, cx: &mut Context<Self>) -> Div {
        let prompt = self.model.pending_host_keys.front().unwrap();
        col()
            .gap(px(12.))
            .child(
                div()
                    .text_color(P::warning())
                    .child("首次连接无法自动验证服务器身份，请通过可信渠道核对指纹。"),
            )
            .child(form_row(
                "主机",
                div().child(format!("{}:{}", prompt.host, prompt.port)),
            ))
            .child(form_row("算法", label(prompt.key_type.clone())))
            .child(heading("SHA-256 指纹"))
            .child(
                row()
                    .bg(P::panel())
                    .rounded(px(4.))
                    .p(px(9.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .font_family("Consolas")
                            .text_size(px(14.))
                            .child(prompt.fingerprint.clone()),
                    )
                    .child(
                        button("copy-fingerprint", "复制指纹")
                            .on_click(copy(cx, prompt.fingerprint.clone())),
                    ),
            )
            .child(
                check(
                    "remember-host",
                    "记住此主机（接受后保存到 known_hosts）",
                    prompt.remember,
                )
                .on_click(act(cx, |v| {
                    if let Some(p) = v.model.pending_host_keys.front_mut() {
                        p.remember = !p.remember;
                    }
                })),
            )
    }

    pub fn rdp_consent_panel(&self) -> Div {
        let pending = self.model.pending_rdp.as_ref().unwrap();
        let s = &pending.session;
        let targets = crate::rdp::credential_targets(&s.host, s.port).join("、");
        col().gap(px(12.))
            .child(form_row("主机",div().child(format!("{}:{}",s.host,s.port))))
            .child(form_row("用户",div().child(s.user_name.clone())))
            .when(s.drivestoredirect, |d|d.child(div().text_color(P::error())
                .child("已启用驱动器重定向：远端主机可访问本机磁盘及剪贴板。")))
            .when(pending.password.is_some(),|d|d
                .child(div().child("自动登录会把该密码持久保存到当前用户的 Windows 凭据管理器，同名凭据会被覆盖。"))
                .child(div().bg(P::panel()).p(px(8.)).font_family("Consolas").child(targets))
                .child(div().child("关闭自动登录、更改主机或删除会话时会尝试清理。选择「仅本次连接」不会写入 Windows 凭据。")))
    }
}

pub struct Inventory {
    pointer: String,
    secrets: String,
    hosts: String,
}

fn count<T>(items: Result<Vec<T>, String>) -> String {
    items
        .map(|v| format!("{} 条", v.len()))
        .unwrap_or_else(|e| format!("读取失败 · {e}"))
}

impl RuShellApp {
    pub fn show_inventory(&mut self) {
        let pointer = match std::fs::read_to_string(&self.paths.location_file) {
            Ok(value) => format!("指向 {}", value.trim()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "未设置（指针文件不存在）".into(),
            Err(e) => format!("读取失败 · {e}"),
        };
        self.inventory = Some(Inventory {
            pointer,
            secrets: count(self.secrets.list_keys()),
            hosts: count(self.read_known_hosts()),
        });
    }

    pub fn clear_secrets(&mut self) -> Result<(), String> {
        use crate::credentials::{mark, passphrase_key, password_key};
        let keys = self.secrets.list_keys()?;
        let mut failed = std::collections::HashSet::new();
        let mut errors = vec![];
        for key in keys {
            if let Err(e) = self.secrets.delete(&key) {
                failed.insert(key);
                errors.push(e);
            }
        }
        // Clear local markers and old fsv1 records too, so restarting cannot resurrect a secret.
        for session in self.store.sessions().to_vec() {
            let mut clean = session.clone();
            if !failed.contains(&password_key(&session.id)) {
                mark(&mut clean, false, false);
            }
            if !failed.contains(&passphrase_key(&session.id)) {
                mark(&mut clean, true, false);
            }
            if clean != session {
                if let Err(e) = self.store.upsert_session(clean) {
                    errors.push(e);
                }
            }
        }
        for tab in &mut self.tabs {
            mark(&mut tab.session, false, false);
            mark(&mut tab.session, true, false);
            if let Some(rdp) = &mut tab.rdp {
                mark(&mut rdp.session, false, false);
            }
        }
        self.show_inventory();
        if let Some(first) = errors.first() {
            return Err(format!("{} 项凭据或会话清理失败 · {first}", errors.len()));
        }
        self.notify("已清除本数据目录中的会话凭据");
        Ok(())
    }
}

impl AppView {
    pub fn inventory_panel(&self, cx: &mut Context<Self>) -> Div {
        let a = &self.model;
        let inventory = a.inventory.as_ref().unwrap();
        let paths = &a.paths;
        let mut panel = col().gap(px(9.)).child(
            heading(concat!("RuShell 版本 ", env!("CARGO_PKG_VERSION"))).text_color(P::accent()),
        );
        for (i, (name, path)) in [
            ("当前数据目录", paths.root.clone()),
            ("目录指针文件", paths.location_file.clone()),
            ("配置文件", paths.config_path.clone()),
            ("会话目录", paths.conn_dir.clone()),
            ("凭据文件目录", paths.root.join("secrets")),
            ("已知主机", paths.known_hosts_path.clone()),
            ("下载目录", paths.download_dir.clone()),
            ("RDP 文件目录", paths.root.join("rdp")),
            ("失败传输记录", paths.root.join("transfers.json")),
        ]
        .into_iter()
        .enumerate()
        {
            let text = path.display().to_string();
            panel = panel.child(
                row()
                    .gap(px(9.))
                    .child(muted(name).w(px(106.)).flex_none())
                    .child(div().flex_1().min_w_0().child(text.clone()))
                    .child(button(("copy-location", i), "复制").on_click(copy(cx, text))),
            );
            if i == 1 {
                panel = panel.child(
                    div()
                        .pl(px(115.))
                        .text_color(P::muted())
                        .child(inventory.pointer.clone()),
                );
            }
        }
        panel = panel
            .child(div().h(px(1.)).bg(P::border()))
            .child(
                row()
                    .gap(px(8.))
                    .child(div().flex_1().child(format!(
                        "凭据存储  ·  {}  ·  {}",
                        a.secrets.backend_name(),
                        inventory.secrets
                    )))
                    .child(
                        button("erase-secrets", "清除全部凭据")
                            .text_color(P::error())
                            .on_click(act(cx, |v| {
                                v.model.confirm = Some(crate::app::Confirm::ClearSecrets)
                            })),
                    ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .child(format!("已知主机  ·  {}", inventory.hosts)),
                    )
                    .child(
                        button("manage-hosts", "管理已知主机")
                            .on_click(act(cx, |v| v.model.show_known_hosts())),
                    ),
            )
            .child(
                row()
                    .child(
                        label(format!(
                            "命令历史  ·  {}  ·  {} 条",
                            if a.config.save_command_history {
                                "开启"
                            } else {
                                "关闭"
                            },
                            a.config.cmd_history.len()
                        ))
                        .flex_1(),
                    )
                    .child(
                        button("erase-history", "清空命令历史")
                            .on_click(act(cx, |v| v.model.clear_history())),
                    ),
            )
            .child(
                row()
                    .child(
                        heading(format!("失败传输  ·  {} 条", a.failed_transfers.len())).flex_1(),
                    )
                    .child(
                        button("erase-failures", "清除记录")
                            .on_click(act(cx, |v| v.model.clear_failures())),
                    ),
            );
        for item in &a.failed_transfers {
            let direction = if item.direction == "upload" {
                "上传"
            } else {
                "下载"
            };
            panel = panel.child(
                div()
                    .p(px(8.))
                    .bg(P::panel())
                    .child(div().child(format!(
                        "{}  ·  {}  ·  {}",
                        direction,
                        item.local.display(),
                        item.remote
                    )))
                    .child(div().text_color(P::error()).child(item.error.clone())),
            );
        }
        panel.child(div().border_t_1().border_color(P::border()).pt(px(8.)).text_color(P::muted())
            .child("卸载默认保留数据。--purge-data 仅清理默认目录或带 .rushell-data 标记的指定目录，不跟随 data-location.txt。自定义目录需手动清理。"))
    }
}
