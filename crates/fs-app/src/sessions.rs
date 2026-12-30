use crate::{
    app::{Confirm, RuShellApp},
    credentials::{migrate_legacy_credentials, save_form_credentials, Form},
};
use fs_core::{FolderConfig, QuickCommand, SessionConfig, SessionStore, AUTH_PASSWORD};

use std::collections::HashSet;

pub fn substitute_quick_command(template: &str, value: &str) -> String {
    template.replace("{input}", value)
}

pub fn folder_path<'a>(store: &'a SessionStore, mut parent: &'a str) -> String {
    let mut path = vec![];
    let mut seen = HashSet::new();
    while let Some(f) = store.find_folder(parent) {
        if !seen.insert(&f.id) {
            break;
        }
        path.push(f.name.as_str());
        parent = &f.parent_id;
    }
    path.reverse();
    format!("/{}", path.join("/"))
}
pub fn session_tip(s: &SessionConfig) -> String {
    if s.is_rdp() {
        format!("{} · {}", s.connection_type_label(), s.addr())
    } else {
        s.addr()
    }
}

type MenuOption = (&'static str, fn(String) -> Operation);
enum Operation {
    Connect(String),
    Edit(String),
    Duplicate(String),
    Delete(String),
    New(String),
    NewFolder(String),
    Rename(String),
    DeleteFolder(String),
}
struct Entry {
    id: String,
    name: String,
    depth: usize,
    folder: bool,
    rdp: bool,
    open: bool,
    tip: String,
}
fn tree(store: &SessionStore, expanded: &HashSet<String>, search: &str) -> Vec<Entry> {
    let query = search.trim().to_lowercase();
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    // Build an explicit traversal stack so malformed folder cycles cannot recurse.
    let mut stack = vec![("root", 0, false, false)];
    while let Some((parent, depth, matched, leaves)) = stack.pop() {
        if leaves {
            for s in store.sessions_in_folder(parent) {
                if matched
                    || query.is_empty()
                    || [&s.name, &s.host, &s.user_name]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&query))
                {
                    result.push(Entry {
                        id: s.id.clone(),
                        name: s.display_name(),
                        folder: false,
                        rdp: s.is_rdp(),
                        depth,
                        open: false,
                        tip: session_tip(s),
                    });
                }
            }
            continue;
        }
        if !seen.insert(parent) {
            continue;
        }
        let mut include = matched;
        if parent != "root" {
            let Some(f) = store.find_folder(parent) else {
                continue;
            };
            let open = expanded.contains(parent) || !query.is_empty();
            include |= f.name.to_lowercase().contains(&query);
            result.push(Entry {
                id: f.id.clone(),
                name: f.name.clone(),
                depth: depth - 1,
                folder: true,
                rdp: false,
                open,
                tip: f.name.clone(),
            });
            if !open {
                continue;
            }
        }
        stack.push((parent, depth, include, true));
        for f in store.child_folders(parent).into_iter().rev() {
            stack.push((&f.id, depth + 1, include, false));
        }
    }
    if !query.is_empty() {
        let mut keep = HashSet::new();
        for e in &result {
            if !e.folder || e.name.to_lowercase().contains(&query) {
                let mut id = if e.folder {
                    &e.id
                } else {
                    &store.find_session(&e.id).unwrap().parent_id
                };
                while let Some(f) = store.find_folder(id) {
                    if !keep.insert(f.id.clone()) {
                        break;
                    }
                    id = &f.parent_id;
                }
            }
        }
        result.retain(|e| !e.folder || keep.contains(&e.id));
    }
    result
}

impl RuShellApp {
    pub fn reload(&mut self) {
        match SessionStore::load(&self.paths.conn_dir) {
            Ok(mut store) => {
                if !store.warnings.is_empty() {
                    self.notify(format!("{} 个文件读取失败", store.warnings.len()));
                }
                if let Some(error) =
                    migrate_legacy_credentials(&mut store, self.secrets.as_ref()).first()
                {
                    self.notify(error.clone());
                }
                self.store = store;
            }
            Err(e) => self.notify(format!("刷新失败 · {e}")),
        }
    }
    pub fn edit(&mut self, session: SessionConfig) {
        self.editor = Some(Form::new(session));
    }
    fn perform(&mut self, op: Operation) {
        match op {
            Operation::New(parent) => self.edit(SessionConfig::new(&parent, "", "", 22, "")),
            Operation::NewFolder(parent_id) => {
                self.folder = Some(FolderConfig {
                    parent_id,
                    ..Default::default()
                })
            }
            Operation::Rename(id) => self.folder = self.store.find_folder(&id).cloned(),
            Operation::DeleteFolder(id) => self.confirm = Some(Confirm::Folder(id)),
            Operation::Connect(id) => {
                if let Some(s) = self.store.find_session(&id).cloned() {
                    self.connect_session(s, None);
                }
            }
            Operation::Edit(id) => {
                if let Some(s) = self.store.find_session(&id).cloned() {
                    self.edit(s);
                }
            }
            Operation::Duplicate(id) => {
                if let Some(s) = self.store.find_session(&id).cloned() {
                    match self.duplicate_session(s) {
                        Err(e) => self.notify(format!("复制会话失败 · {e}")),
                        Ok(copy) => {
                            self.selected = copy.id;
                            self.notify("已复制会话");
                        }
                    }
                }
            }
            Operation::Delete(id) => self.confirm = Some(Confirm::Session(id)),
        }
    }
    pub fn run_quick_command(&mut self, template: &str) {
        if template.contains("{input}") {
            self.quick_input = Some((template.into(), zeroize::Zeroizing::new(String::new())));
        } else {
            self.send_command(template, false, true);
        }
    }

    pub fn submit_quick_input(&mut self) {
        if let Some((template, value)) = self.quick_input.take() {
            let command = zeroize::Zeroizing::new(substitute_quick_command(&template, &value));
            self.dispatch_command(&command, false, true, false);
        }
    }
    pub fn submit_quick(&mut self) {
        let Some(index) = self.active.checked_sub(self.tabs.len()) else {
            return;
        };
        let Some(form) = self.drafts.get_mut(index) else {
            return;
        };
        let s = match form.finish() {
            Ok(s) => s,
            Err(e) => {
                form.error = e.into();
                return;
            }
        };
        if !s.is_rdp() && s.authentication_type == AUTH_PASSWORD && form.password.is_empty() {
            form.error = "请输入密码".into();
            self.password = Some((s, String::new(), form.remember, None));
            return;
        }
        if form.remember {
            match save_form_credentials(&mut self.store, self.secrets.as_ref(), form, s) {
                Ok(saved) => self.connect_session(saved, None),
                Err(e) => form.error = e,
            }
        } else if s.is_rdp() {
            let password =
                (!form.password.is_empty()).then(|| zeroize::Zeroizing::new(form.password.clone()));
            self.request_rdp_with_password(s, None, password);
        } else {
            let auth = if s.authentication_type == AUTH_PASSWORD {
                fs_ssh::SshAuth::Password(form.password.clone())
            } else {
                fs_ssh::SshAuth::PrivateKey {
                    path: form.path.trim().into(),
                    passphrase: (!form.passphrase.is_empty()).then(|| form.passphrase.clone()),
                }
            };
            self.connect_ssh(s, None, auth, self.host_policy());
        }
    }
}
use crate::{forms::Field, view::AppView, widgets::*};
use fs_ui_kit::Palette as P;
use gpui::{prelude::*, *};

impl AppView {
    pub fn sessions(&mut self, cx: &mut Context<Self>) -> Div {
        let a = &mut self.model;
        let parent = a
            .store
            .find_folder(&a.selected)
            .map(|f| f.id.clone())
            .unwrap_or_else(|| "root".into());
        let parent2 = parent.clone();
        let title = row()
            .flex_none()
            .h(px(35.))
            .px(px(6.))
            .gap(px(2.))
            .child(heading("会话").flex_1())
            .child(
                icon("new-session", a.icons.icon("computer.png", 16.))
                    .on_click(act(cx, move |v| {
                        v.model.perform(Operation::New(parent.clone()))
                    })),
            )
            .child(
                icon("new-folder", a.icons.icon("folder_new.png", 16.))
                    .on_click(act(cx, move |v| {
                        v.model.perform(Operation::NewFolder(parent2.clone()))
                    })),
            )
            .child(
                icon("refresh", a.icons.icon("refresh.png", 16.))
                    .on_click(act(cx, |v| v.model.reload())),
            );
        let mut list = col()
            .id("tree")
            .flex_1()
            .overflow_y_scroll()
            .bg(P::content());
        let entries = tree(&a.store, &a.expanded, &a.search);
        if entries.is_empty() {
            list = list.child(muted("暂无匹配的会话").p(px(12.)));
        }
        for (index, e) in entries.into_iter().enumerate() {
            let id = e.id.clone();
            let id2 = id.clone();
            let id3 = id.clone();
            let folder = e.folder;
            let opened = self.menu.as_ref() == Some(&id);
            let selected = a.selected == e.id;
            list = list.child(
                item(("tree", index))
                    .w_full()
                    .h(px(29.))
                    .gap(px(5.))
                    .pl(px(5. + (e.depth.min(6) * 12) as f32))
                    .pr(px(3.))
                    .when(selected, |d| d.bg(P::selection()))
                    .child(
                        muted(if folder {
                            if e.open {
                                "▾"
                            } else {
                                "▸"
                            }
                        } else {
                            ""
                        })
                        .w(px(10.))
                        .flex_none(),
                    )
                    .child(
                        a.icons
                            .icon(if folder { "folder.png" } else { "computer.png" }, 16.),
                    )
                    .when(e.rdp, |d| d.child(badge("RDP")))
                    .child(label(e.name).flex_1())
                    .child(
                        icon(("more", index), "⋯")
                            .text_color(P::muted())
                            .size(px(21.))
                            .on_click(act(cx, move |v| {
                                v.model.selected = id2.clone();
                                v.menu = (!opened).then(|| id2.clone());
                            })),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, _, _, cx| {
                            v.model.selected = id3.clone();
                            v.menu = Some(id3.clone());
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |v, ev: &ClickEvent, _, cx| {
                        v.menu = None;
                        v.model.selected = id.clone();
                        if folder {
                            if !v.model.expanded.remove(&id) {
                                v.model.expanded.insert(id.clone());
                            }
                        } else if ev.click_count() == 2 {
                            v.model.perform(Operation::Connect(id.clone()));
                        }
                        cx.notify();
                    })),
            );
            if opened {
                let ops: &[MenuOption] = if folder {
                    &[
                        ("新建会话", Operation::New),
                        ("子文件夹", Operation::NewFolder),
                        ("重命名", Operation::Rename),
                        ("删除", Operation::DeleteFolder),
                    ]
                } else {
                    &[
                        ("打开", Operation::Connect),
                        ("编辑", Operation::Edit),
                        ("复制", Operation::Duplicate),
                        ("删除", Operation::Delete),
                    ]
                };
                let mut menu = row()
                    .px(px(6.))
                    .py(px(4.))
                    .flex_wrap()
                    .gap(px(3.))
                    .bg(P::panel())
                    .flex_none();
                for (i, &(name, op)) in ops.iter().enumerate() {
                    let target = e.id.clone();
                    menu = menu.child(button(("op", i), name).h(px(24.)).px(px(5.)).on_click(act(
                        cx,
                        move |v| {
                            v.menu = None;
                            v.model.perform(op(target.clone()));
                        },
                    )));
                }
                list = list
                    .child(muted(e.tip).text_size(px(12.)).px(px(6.)).flex_none())
                    .child(menu);
            }
        }
        let mut commands = col()
            .id("commands")
            .overflow_y_scroll()
            .flex_none()
            .h(px(a
                .config
                .layout
                .left_side_bottom_height
                .clamp(140., 260.)))
            .bg(P::content());
        for (gi, g) in a.config.quick_commands.iter().enumerate() {
            commands = commands.child(
                row()
                    .h(px(27.))
                    .flex_none()
                    .px(px(6.))
                    .bg(P::panel())
                    .child(
                        heading(if g.name.is_empty() {
                            "默认分组".to_owned()
                        } else {
                            g.name.clone()
                        })
                        .flex_1(),
                    )
                    .child(
                        icon(("add-command", gi), "+")
                            .text_size(px(18.))
                            .on_click(act(cx, move |v| {
                                v.model.command_editor = Some((gi, None, QuickCommand::default()))
                            })),
                    ),
            );
            for (ci, c) in g.commands.iter().enumerate() {
                let id = SharedString::from(format!("cmd-{gi}-{ci}"));
                let cmd = c.command.clone();
                commands = commands.child(
                    item(id.clone())
                        .w_full()
                        .h(px(26.))
                        .pl(px(10.))
                        .pr(px(4.))
                        .gap(px(4.))
                        .child(label(c.name.clone()).flex_1())
                        .child(
                            icon(
                                SharedString::from(format!("edit-{id}")),
                                a.icons.icon("edit.png", 13.),
                            )
                            .size(px(19.))
                            .on_click(act(cx, move |v| {
                                let Some(group) = v.model.config.quick_commands.get(gi) else {
                                    return;
                                };
                                let Some(command) = group.commands.get(ci) else {
                                    return;
                                };
                                v.model.command_editor = Some((gi, Some(ci), command.clone()));
                            })),
                        )
                        .child(
                            icon(SharedString::from(format!("del-{id}")), "×")
                                .size(px(19.))
                                .on_click(act(cx, move |v| {
                                    v.model.confirm = Some(Confirm::Command(gi, ci))
                                })),
                        )
                        .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                            if e.click_count() == 2 {
                                v.model.run_quick_command(&cmd);
                                cx.notify();
                            }
                        })),
                );
            }
        }
        col()
            .w(px(a.sessions_width))
            .h_full()
            .flex_none()
            .bg(P::panel())
            .child(title)
            .child(
                div()
                    .px(px(6.))
                    .pb(px(6.))
                    .flex_none()
                    .child(
                        self.fields
                            .input(Field::Search, &a.search, "搜索会话、主机或用户", cx),
                    ),
            )
            .child(list)
            .child(
                heading("快捷命令")
                    .flex_none()
                    .px(px(8.))
                    .py(px(4.))
                    .border_y_1()
                    .border_color(P::border()),
            )
            .child(commands)
    }

    pub fn quick_page(&mut self, cx: &mut Context<Self>) -> Div {
        let a = &mut self.model;
        let mut sessions = a.store.sessions().iter().collect::<Vec<_>>();
        sessions.sort_by_key(|s| std::cmp::Reverse(s.access_time));
        let header = row()
            .h(px(38.))
            .flex_none()
            .px(px(15.))
            .gap(px(8.))
            .border_y_1()
            .border_color(P::border())
            .bg(P::panel())
            .child(heading("快速连接").flex_1())
            .child(
                primary("quick-new", "新增连接")
                    .h(px(26.))
                    .on_click(act(cx, |v| v.model.open_quick_dialog())),
            );
        let mut list = col().id("quick-page").flex_1().overflow_y_scroll();
        if sessions.is_empty() {
            list = list.child(
                muted("暂无可显示的连接，点击右上角「新增连接」创建")
                    .text_center()
                    .py(px(26.)),
            );
        }
        for (i, s) in sessions.into_iter().enumerate() {
            let id = s.id.clone();
            list = list.child(
                item(("recent", i))
                    .h(px(30.))
                    .px(px(16.))
                    .w_full()
                    .when(id == a.selected, |r| r.bg(P::selection()))
                    .child(
                        row()
                            .gap(px(8.))
                            .w(relative(0.45))
                            .child(a.icons.icon("computer.png", 16.))
                            .when(s.is_rdp(), |r| r.child(badge("RDP")))
                            .child(label(s.display_name()).flex_1()),
                    )
                    .child(muted(folder_path(&a.store, &s.parent_id)).w(relative(0.25)))
                    .child(label(s.user_name.clone()).flex_1())
                    .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                        v.model.selected = id.clone();
                        if e.click_count() == 2 {
                            v.model.perform(Operation::Connect(id.clone()));
                        }
                        cx.notify();
                    })),
            );
        }
        col().size_full().bg(P::content()).child(header).child(list)
    }
}
#[cfg(test)]
mod tests {
    use super::{session_tip, tree, HashSet, SessionConfig, SessionStore};
    #[test]
    fn rdp_badge_and_tip_preserve_search_and_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SessionStore::load(dir.path()).unwrap();
        let s = SessionConfig::new_rdp("root", "Desktop", "192.0.2.7", "demo");
        assert_eq!(session_tip(&s), "Windows 远程 · demo@192.0.2.7:3389");
        store.upsert_session(s).unwrap();
        let ssh = SessionConfig::new("root", "Terminal", "192.0.2.8", 22, "ssh");
        assert_eq!(session_tip(&ssh), ssh.addr());
        store.upsert_session(ssh).unwrap();
        for q in ["desktop", "192.0.2.7", "Demo"] {
            let rows = tree(&store, &HashSet::new(), q);
            assert_eq!(rows.len(), 1);
            assert!(rows[0].rdp);
            assert_eq!(rows[0].name, "Desktop");
            assert_eq!(rows[0].tip, "Windows 远程 · demo@192.0.2.7:3389");
        }
        assert!(!tree(&store, &HashSet::new(), "Terminal")[0].rdp);
    }

    #[test]
    fn tree_search_includes_ancestors_and_matching_descendants() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SessionStore::load(dir.path()).unwrap();
        let f = store.new_folder("root", "Library").unwrap();
        let leaf = store.new_folder(&f.id, "Nested").unwrap();
        store
            .upsert_session(SessionConfig::new(
                &leaf.id,
                "Monitor",
                "192.0.2.1",
                22,
                "demo",
            ))
            .unwrap();
        store
            .upsert_session(SessionConfig::new("root", "Second", "192.0.2.2", 22, "abc"))
            .unwrap();
        let collapsed = HashSet::new();
        assert_eq!(tree(&store, &collapsed, "").len(), 2);
        for query in ["library", "NEST", "moni", "192.0.2.1", "DeMo"] {
            let result = tree(&store, &collapsed, query);
            assert_eq!(result.len(), 3);
            assert_eq!(
                (&result[2].name, result[2].depth),
                (&"Monitor".to_owned(), 2)
            );
        }
        assert!(tree(&store, &collapsed, "unknown").is_empty());
    }
}
