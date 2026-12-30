use super::{
    join_remote, remote_parent, FileAction, FileManagerState, RemoteFileItem, TransferView,
};
use fs_ui_kit::{TextInput, TextInputEvent};

use gpui::{
    prelude::*, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    ScrollStrategy, UniformListScrollHandle, WeakFocusHandle, Window,
};
use std::path::PathBuf;

mod layout;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Local,
    Remote,
}

#[derive(Clone, Copy)]
enum Edit {
    Create,
    Rename,
    Delete,
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\0'])
}

impl FileManagerState {
    fn transfer_request(&self, side: Side) -> Option<FileAction> {
        if !self.remote_loaded {
            return None;
        }
        match side {
            Side::Local => {
                let entry = self.local_entries.get(self.local_selected?)?;
                (!entry.is_dir).then(|| FileAction::UploadRequest {
                    local: entry.path.clone(),
                    remote_dir: self.remote_dir.clone(),
                })
            }
            Side::Remote => {
                let entry = self.remote_entries.get(self.remote_selected?)?;
                (!entry.is_dir).then(|| FileAction::DownloadRequest {
                    remote: entry.path.clone(),
                    local_dir: self.local_dir.clone(),
                })
            }
        }
    }

    fn begin_edit(&mut self, edit: Edit) -> Option<String> {
        self.cancel_edit();
        if !self.remote_loaded {
            return None;
        }
        match edit {
            Edit::Delete => {
                self.pending_delete = self.remote_selected;
                None
            }
            Edit::Create => {
                self.new_folder_input = Some(String::new());
                self.new_folder_input.clone()
            }
            Edit::Rename => {
                let entry = self.remote_entries.get(self.remote_selected?)?;
                self.rename_input = Some(entry.name.clone());
                self.rename_input.clone()
            }
        }
    }

    fn edit_action(&mut self, name: &str) -> Option<FileAction> {
        if !self.remote_loaded {
            return None;
        }
        let action = if let Some(index) = self.pending_delete {
            let entry = self
                .remote_entries
                .get(index)
                .filter(|_| self.remote_selected == Some(index))?;
            FileAction::RemoteDelete {
                path: entry.path.clone(),
                is_dir: entry.is_dir,
            }
        } else if !valid_name(name) {
            return None;
        } else if self.rename_input.is_some() {
            let entry = self.remote_entries.get(self.remote_selected?)?;
            FileAction::RemoteRename {
                from: entry.path.clone(),
                to: join_remote(&remote_parent(&entry.path), name),
            }
        } else if self.new_folder_input.is_some() {
            FileAction::RemoteMkdir {
                path: join_remote(&self.remote_dir, name),
            }
        } else {
            return None;
        };
        self.cancel_edit();
        Some(action)
    }
}

pub struct FileManagerView {
    state: FileManagerState,
    focus: FocusHandle,
    edit_return_focus: Option<WeakFocusHandle>,
    local: Entity<TextInput>,
    remote: Entity<TextInput>,
    editor: Entity<TextInput>,
    local_scroll: UniformListScrollHandle,
    remote_scroll: UniformListScrollHandle,
    watching_focus: bool,
}

impl EventEmitter<FileAction> for FileManagerView {}

impl Focusable for FileManagerView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileManagerView {
    pub fn new(local_dir: PathBuf, cx: &mut Context<Self>) -> Self {
        let state = FileManagerState::new(local_dir);
        let local =
            cx.new(|cx| TextInput::new("本地路径", state.local_path_input.clone(), false, cx));
        let remote =
            cx.new(|cx| TextInput::new("远程路径", state.remote_path_input.clone(), false, cx));
        let editor = cx.new(|cx| TextInput::new("名称", "", false, cx));
        for (field, side) in [(&local, Side::Local), (&remote, Side::Remote)] {
            cx.subscribe(
                field,
                move |this: &mut Self, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submit(text) => this.navigate(side, text.clone(), cx),
                    TextInputEvent::Cancel => this.restore_path(side, cx),
                    TextInputEvent::Changed(text) => match side {
                        Side::Local => this.state.local_path_input.clone_from(text),
                        Side::Remote => this.state.remote_path_input.clone_from(text),
                    },
                },
            )
            .detach();
        }
        cx.subscribe(&editor, |this: &mut Self, _, event: &TextInputEvent, cx| {
            match event {
                TextInputEvent::Submit(text) => this.confirm(text, cx),
                TextInputEvent::Cancel => this.state.cancel_edit(),
                TextInputEvent::Changed(text) => {
                    if let Some(input) = this
                        .state
                        .rename_input
                        .as_mut()
                        .or(this.state.new_folder_input.as_mut())
                    {
                        input.clone_from(text);
                    }
                }
            }
            cx.notify();
        })
        .detach();
        Self {
            state,
            focus: cx.focus_handle(),
            edit_return_focus: None,
            local,
            remote,
            editor,
            local_scroll: Default::default(),
            remote_scroll: Default::default(),
            watching_focus: false,
        }
    }

    pub fn state(&self) -> &FileManagerState {
        &self.state
    }

    pub fn apply_remote_home(&mut self, home: &str, cx: &mut Context<Self>) {
        self.state.apply_remote_home(home);
        self.remote_scroll
            .scroll_to_item_strict(0, ScrollStrategy::Top);
        self.restore_path(Side::Remote, cx);
    }

    pub fn apply_remote_list(
        &mut self,
        path: &str,
        entries: Vec<RemoteFileItem>,
        cx: &mut Context<Self>,
    ) {
        if self.state.remote_dir != path {
            self.remote_scroll
                .scroll_to_item_strict(0, ScrollStrategy::Top);
        }
        self.state.apply_remote_list(path, entries);
        self.restore_path(Side::Remote, cx);
    }

    pub fn apply_remote_error(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.state.apply_remote_error(msg);
        self.restore_path(Side::Remote, cx);
    }

    pub fn apply_ok(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.state.apply_ok(msg);
        cx.notify();
    }

    pub fn set_transfer(&mut self, transfer: Option<TransferView>, cx: &mut Context<Self>) {
        self.state.set_transfer(transfer);
        cx.notify();
    }

    pub fn refresh_local(&mut self, cx: &mut Context<Self>) {
        self.state.refresh_local();
        self.restore_path(Side::Local, cx);
    }

    fn restore_path(&mut self, side: Side, cx: &mut Context<Self>) {
        let state = &mut self.state;
        let (input, text) = match side {
            Side::Local => {
                state.local_path_input = state.local_dir.to_string_lossy().into_owned();
                (&self.local, &state.local_path_input)
            }
            Side::Remote => {
                state.remote_path_input.clone_from(&state.remote_dir);
                (&self.remote, &state.remote_path_input)
            }
        };
        if input.read(cx).value(cx) != *text {
            input.update(cx, |field, cx| field.set_value(text.clone(), cx));
        }
        cx.notify();
    }

    fn watch_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching_focus {
            return;
        }
        for (field, side) in [(&self.local, Side::Local), (&self.remote, Side::Remote)] {
            cx.on_blur(&field.focus_handle(cx), window, move |this, _, cx| {
                this.restore_path(side, cx);
            })
            .detach();
        }
        self.watching_focus = true;
    }

    fn cd_local(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let previous = self.state.local_dir.clone();
        self.state.cd_local(path);
        if self.state.local_dir != previous {
            self.local_scroll
                .scroll_to_item_strict(0, ScrollStrategy::Top);
        }
        self.restore_path(Side::Local, cx);
    }

    fn navigate(&mut self, side: Side, path: String, cx: &mut Context<Self>) {
        match side {
            Side::Local => self.cd_local(path.into(), cx),
            Side::Remote if self.state.remote_loaded => {
                self.state.cancel_edit();
                self.state.remote_path_input.clone_from(&path);
                self.remote
                    .update(cx, |input, cx| input.set_value(path.clone(), cx));
                cx.emit(FileAction::RemoteListRequest(path));
                cx.notify();
            }
            Side::Remote => {}
        }
    }

    fn up(&mut self, side: Side, cx: &mut Context<Self>) {
        match side {
            Side::Local => {
                if let Some(parent) = self.state.local_dir.parent() {
                    self.cd_local(parent.to_owned(), cx);
                }
            }
            Side::Remote => self.navigate(side, remote_parent(&self.state.remote_dir), cx),
        }
    }

    fn edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.focus_handle(cx);
        if !editor.is_focused(window) {
            let previous = window.focused(cx);
            self.edit_return_focus = Some(previous.as_ref().unwrap_or(&self.focus).downgrade());
        }
        if let Some(name) = self.state.begin_edit(edit) {
            self.editor
                .update(cx, |input, cx| input.set_value(name, cx));
            window.focus(&editor, cx);
        } else if editor.is_focused(window) {
            // Switching directly to delete replaces the text input with buttons.
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn restore_edit_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.rename_input.is_some()
            || self.state.new_folder_input.is_some()
            || self.state.pending_delete.is_some()
        {
            return;
        }
        let Some(previous) = self.edit_return_focus.take() else {
            return;
        };
        // TextInput events and backend updates can close the row without a Window.
        // Check the new frame so a still-live, unmounted input counts as unavailable.
        let panel = self.focus.clone();
        window.defer(cx, move |window, cx| {
            if !panel.is_rendered(window)
                || window.focused(cx).is_some_and(|f| f.is_rendered(window))
            {
                return;
            }
            let target = previous.upgrade().filter(|f| f.is_rendered(window));
            window.focus(target.as_ref().unwrap_or(&panel), cx);
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let m = key.modifiers;
        if !self.focus.is_focused(window) || m.control || m.alt || m.platform {
            return;
        }
        match (key.key.as_str(), m.shift) {
            ("tab", true) => window.focus_prev(cx),
            ("tab" | "enter", false) => window.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn confirm(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(action) = self.state.edit_action(name) {
            cx.emit(action);
        }
        cx.notify();
    }

    fn transfer(&self, side: Side, cx: &mut Context<Self>) {
        if let Some(action) = self.state.transfer_request(side) {
            cx.emit(action);
        }
    }

    fn select(&mut self, side: Side, index: usize, double: bool, cx: &mut Context<Self>) {
        match side {
            Side::Remote => {
                self.state.cancel_edit();
                let Some(entry) = self.state.remote_entries.get(index) else {
                    return;
                };
                self.state.remote_selected = Some(index);
                if double && entry.is_dir {
                    self.navigate(side, entry.path.clone(), cx);
                } else if double {
                    self.transfer(side, cx);
                }
            }
            Side::Local => {
                let Some(entry) = self.state.local_entries.get(index) else {
                    return;
                };
                self.state.local_selected = Some(index);
                if double && entry.is_dir {
                    self.cd_local(entry.path.clone(), cx);
                } else if double {
                    self.transfer(side, cx);
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> FileManagerState {
        let mut state = FileManagerState::new(std::env::current_dir().unwrap());
        state.apply_remote_list(
            "/opt",
            vec![RemoteFileItem {
                name: "old.txt".into(),
                path: "/opt/old.txt".into(),
                size: 100,
                modified: None,
                is_dir: false,
                is_symlink: false,
            }],
        );
        state.remote_selected = Some(0);
        state
    }

    #[test]
    fn inline_edit_validates_names_and_preserves_source() {
        let mut s = state();
        assert_eq!(s.begin_edit(Edit::Rename).as_deref(), Some("old.txt"));
        for name in ["", "  ", ".", "..", "../file", "x\0"] {
            assert!(s.edit_action(name).is_none());
        }
        assert!(
            matches!(s.edit_action("新名称"), Some(FileAction::RemoteRename{from,to}) if from=="/opt/old.txt" && to=="/opt/新名称")
        );
        assert!(s.edit_action("duplicate").is_none());
        s.begin_edit(Edit::Create);
        assert!(
            matches!(s.edit_action("dir"), Some(FileAction::RemoteMkdir{path}) if path=="/opt/dir")
        );
    }

    #[test]
    fn deletion_requires_fresh_confirmation() {
        let mut s = state();
        s.begin_edit(Edit::Delete);
        s.cancel_edit();
        assert!(s.edit_action("").is_none());
        s.begin_edit(Edit::Delete);
        s.apply_remote_list("/opt", s.remote_entries.clone());
        assert!(s.edit_action("").is_none());
        s.begin_edit(Edit::Delete);
        assert!(
            matches!(s.edit_action(""), Some(FileAction::RemoteDelete{path,is_dir:false}) if path=="/opt/old.txt")
        );
        assert!(s.edit_action("").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn closing_inline_edits_restores_only_unavailable_focus() {
        use gpui::{AnyWindowHandle, AsyncApp, Keystroke, WindowHandle, WindowOptions};
        use std::{cell::RefCell, panic, rc::Rc};

        fn check(view: WindowHandle<FileManagerView>, cx: &mut AsyncApp) {
            let window = AnyWindowHandle::from(view);
            let draw = |cx: &mut AsyncApp| {
                window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
            };
            let edit = |cx: &mut AsyncApp, operation| {
                view.update(cx, |v, w, cx| v.edit(operation, w, cx))
                    .unwrap();
                draw(cx);
            };
            let press = |cx: &mut AsyncApp, key: &'static str| {
                let stroke = Keystroke::parse(key).unwrap();
                window
                    .update(cx, |_, w, cx| w.dispatch_keystroke(stroke, cx))
                    .unwrap();
                draw(cx);
            };
            let focused = |cx: &mut AsyncApp, target: &FocusHandle| {
                window
                    .update(cx, |_, w, _| target.is_focused(w) && target.is_rendered(w))
                    .unwrap()
            };
            let (panel, editor, local, remote) = view
                .update(cx, |v, w, cx| {
                    v.state = state();
                    w.blur(cx);
                    (
                        v.focus_handle(cx),
                        v.editor.focus_handle(cx),
                        v.local.focus_handle(cx),
                        v.remote.focus_handle(cx),
                    )
                })
                .unwrap();

            edit(cx, Edit::Create);
            press(cx, "enter"); // An empty name must keep the editor active.
            assert!(focused(cx, &editor));
            press(cx, "escape");
            assert!(focused(cx, &panel));
            press(cx, "tab");
            assert!(focused(cx, &local));

            edit(cx, Edit::Rename);
            press(cx, "enter");
            assert!(focused(cx, &local));
            edit(cx, Edit::Create);
            press(cx, "a");
            assert!(focused(cx, &editor));
            press(cx, "enter");
            assert!(focused(cx, &local));

            edit(cx, Edit::Rename);
            view.update(cx, |v, _, cx| v.navigate(Side::Remote, "/opt".into(), cx))
                .unwrap();
            draw(cx);
            assert!(focused(cx, &local));

            for confirm in [false, true] {
                edit(cx, Edit::Rename);
                edit(cx, Edit::Delete);
                assert!(focused(cx, &panel));
                view.update(cx, |v, w, cx| {
                    w.blur(cx);
                    if confirm {
                        v.confirm("", cx);
                    } else {
                        v.state.cancel_edit();
                        cx.notify();
                    }
                })
                .unwrap();
                draw(cx);
                assert!(focused(cx, &local));
            }

            edit(cx, Edit::Create);
            view.update(cx, |v, w, cx| {
                w.focus(&remote, cx);
                v.apply_remote_list("/next", Vec::new(), cx);
            })
            .unwrap();
            draw(cx);
            assert!(focused(cx, &remote));

            edit(cx, Edit::Create);
            view.update(cx, |v, _, cx| v.apply_remote_home("/", cx))
                .unwrap();
            draw(cx);
            assert!(focused(cx, &panel)); // The old remote path is hidden, too.
            press(cx, "enter");
            assert!(focused(cx, &local));
        }

        // Inspect a real dispatch tree without showing or activating a desktop window.
        let outcome = Rc::new(RefCell::new(None));
        let result = outcome.clone();
        gpui_platform::application().run(move |cx| {
            fs_ui_kit::init(cx, None);
            let options = WindowOptions {
                show: false,
                focus: false,
                ..Default::default()
            };
            let opening = cx.open_window(options, |_, cx| {
                cx.new(|cx| FileManagerView::new(std::env::current_dir().unwrap(), cx))
            });
            cx.spawn(async move |cx| {
                let opened = opening.await;
                // Quit the event loop even on failure and rethrow on the test thread.
                *result.borrow_mut() = Some(panic::catch_unwind(panic::AssertUnwindSafe(|| {
                    check(opened.unwrap(), cx)
                })));
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        if let Err(error) = outcome.take().expect("GPUI window did not run") {
            panic::resume_unwind(error);
        }
    }

    #[test]
    fn transfer_requests_require_a_selected_file_and_connection() {
        let mut s = state();
        assert!(
            matches!(s.transfer_request(Side::Remote), Some(FileAction::DownloadRequest { remote, local_dir }) if remote=="/opt/old.txt" && local_dir==s.local_dir)
        );
        s.local_entries.push(crate::LocalEntry {
            path: "file".into(),
            name: "file".into(),
            size: 0,
            is_dir: false,
            modified: None,
        });
        s.local_selected = Some(s.local_entries.len() - 1);
        assert!(
            matches!(s.transfer_request(Side::Local), Some(FileAction::UploadRequest { remote_dir, .. }) if remote_dir=="/opt")
        );
        s.remote_entries[0].is_dir = true;
        assert!(s.transfer_request(Side::Remote).is_none());
        s.apply_remote_home("/");
        assert!(s.transfer_request(Side::Local).is_none());
        s.begin_edit(Edit::Create);
        assert!(s.edit_action("dir").is_none());
    }
}
