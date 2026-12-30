use crate::{
    app::{Confirm, RuShellApp},
    forms::Fields,
    layout::{Drag, Split},
    widgets::*,
};
use fs_panels::{MonitorSidebar, SidebarAction};
use fs_ui_kit::{Palette as P, UI_FONT};
use gpui::{prelude::*, *};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Theme,
    Font,
    Background,
    Encoding,
    HostPolicy,
    TransferPolicy,
}

pub(crate) fn tab_index_after_ctrl_tab(
    active: usize,
    count: usize,
    reverse: bool,
) -> Option<usize> {
    (count > 0).then(|| {
        if reverse {
            (active + count - 1) % count
        } else {
            (active + 1) % count
        }
    })
}
pub struct AppView {
    pub model: RuShellApp,
    pub fields: Fields,
    pub drag: Option<Drag>,
    pub menu: Option<String>,
    pub picker: Option<Picker>,
    pub tab_scroll: ScrollHandle,
    pub idle: Entity<MonitorSidebar>,
    focus: FocusHandle,
    modal: Option<&'static str>,
    _bindings: Vec<Subscription>,
}
impl AppView {
    pub fn new(model: RuShellApp, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| {
                if !this.model.quit && this.model.needs_confirmation() {
                    this.model.confirm = Some(Confirm::Quit);
                    cx.notify();
                    return false;
                }
                this.bounds(window);
                this.model.shutdown();
                true
            })
            .unwrap_or(true)
        });
        let idle = cx.new(|cx| MonitorSidebar::new(&model.config.cmd_history, cx));
        let bindings = vec![
            cx.observe_window_bounds(window, |this, w, _| this.bounds(w)),
            cx.on_app_quit(|this, _| {
                if !this.model.quit {
                    this.model.shutdown();
                }
                async {}
            }),
            cx.subscribe(&idle, |this, _, e: &SidebarAction, cx| {
                this.sidebar_action(e, cx)
            }),
        ];
        cx.spawn(async move |this, cx| {
            let mut ms = 40;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                let Ok(delay) = this.update(cx, |v, cx| {
                    if v.model.tick() {
                        cx.notify();
                    }
                    v.model.poll_delay_ms()
                }) else {
                    break;
                };
                ms = delay;
            }
        })
        .detach();
        Self {
            model,
            fields: Fields::default(),
            drag: None,
            menu: None,
            picker: None,
            tab_scroll: ScrollHandle::new(),
            idle,
            focus,
            modal: None,
            _bindings: bindings,
        }
    }
    fn bounds(&mut self, window: &Window) {
        let l = &mut self.model.config.layout;
        match window.window_bounds() {
            WindowBounds::Windowed(b) if b.size.width >= px(1024.) && b.size.height >= px(640.) => {
                l.window_maxmized = false;
                l.window_bounds_width = b.size.width.into();
                l.window_bounds_height = b.size.height.into();
                l.window_bounds_x = b.origin.x.into();
                l.window_bounds_y = b.origin.y.into();
            }
            WindowBounds::Maximized(_) => l.window_maxmized = true,
            _ => return,
        }
        self.model.changed();
    }
    pub fn sidebar_action(&mut self, e: &SidebarAction, cx: &mut Context<Self>) {
        match e {
            SidebarAction::CopyText(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.model.notify("已复制到剪贴板");
            }
            SidebarAction::SystemInfo => self.model.system_info = true,
            SidebarAction::SendCommand(cmd) => {
                self.model.send_command(cmd, false, true);
            }
            _ => {}
        }
        cx.notify();
    }
    fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = k.key.to_ascii_lowercase();
        if key == "tab" && !m.control && !m.alt {
            if !self.fields.cycle(m.shift, w, cx) {
                return;
            }
        } else if key == "escape" && self.picker.is_some() {
            self.picker = None;
        } else if self.model.modal() {
            if key == "escape" {
                self.cancel();
            } else if key == "enter" && self.focus.is_focused(w) {
                if self.model.explicit_consent_required() {
                    // A keystroke intended for the previous dialog must never grant consent.
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if !self.model.settings || self.model.data_dir_dialog.is_some() {
                    self.submit(w, cx);
                }
            } else {
                return;
            }
        } else if key == "escape" && self.menu.is_some() {
            self.menu = None;
        } else if m.control && !m.alt {
            let a = &mut self.model;
            match key.as_str() {
                "t" if m.shift => a.select_tab(a.tab_count()),
                "w" if m.shift => a.close_tab(a.active),
                "tab" if a.tab_count() > 0 => {
                    let count = a.tab_count();
                    if let Some(index) = tab_index_after_ctrl_tab(a.active, count, m.shift) {
                        a.select_tab(index);
                    }
                }
                _ => return,
            }
        } else if key == "f11" {
            w.toggle_fullscreen();
        } else {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
    }
    pub fn splitter(&self, split: Split, cx: &mut Context<Self>) -> Div {
        let horizontal = split == Split::Bottom;
        div()
            .flex_none()
            .bg(P::border())
            .hover(|s| s.bg(P::accent()))
            .when(horizontal, |d| {
                d.h(px(4.)).w_full().cursor(CursorStyle::ResizeUpDown)
            })
            .when(!horizontal, |d| {
                d.w(px(4.)).h_full().cursor(CursorStyle::ResizeLeftRight)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    v.drag = Some(Drag::new(split, e.position, &v.model));
                    cx.stop_propagation();
                }),
            )
    }
}
impl Render for AppView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_panels(cx);
        self.fields.start();
        let current = self.model.dialog_name();
        let changed = current != self.modal;
        if changed {
            self.picker = None;
            self.menu = None;
            self.drag = None;
        }
        let mut root = col()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(P::window())
            .font_family(UI_FONT)
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(P::text())
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, w, cx| {
                if let Some(drag) = &v.drag {
                    if !e.dragging() {
                        v.drag = None;
                        return;
                    }
                    drag.apply(e.position, w, &mut v.model);
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, _| v.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, _| v.drag = None))
            .child(self.topbar(cx))
            .child(self.body(w, cx))
            .child(self.status_bar(cx));
        if let Some(title) = current {
            self.fields.begin_modal();
            root = root.child(self.dialog(title, w, cx));
        }
        self.fields.sync_values(w, cx);
        self.fields.finish();
        if current.is_some() {
            if changed || !self.fields.focused_visible(w, cx) {
                self.fields.focus_first(&self.focus, w, cx);
            }
        } else if self.model.focus_terminal || changed || self.model.scroll_to_tab {
            if let Some(p) = self.model.current().and_then(|t| t.panels.as_ref()) {
                w.focus(&p.terminal.focus_handle(cx), cx);
            } else {
                w.focus(&self.focus, cx);
            }
            self.model.focus_terminal = false;
        }
        if self.model.scroll_to_tab {
            self.tab_scroll.scroll_to_item(self.model.active);
            self.model.scroll_to_tab = false;
        }
        self.modal = current;
        if let Some((s, _)) = &self.model.toast {
            root = root.child(
                row()
                    .absolute()
                    .bottom(px(62.))
                    .left_0()
                    .w_full()
                    .justify_center()
                    .child(
                        label(s.clone())
                            .max_w(px(720.))
                            .bg(P::text())
                            .text_color(P::content())
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(4.))
                            .shadow_md(),
                    ),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::tab_index_after_ctrl_tab;

    #[test]
    fn ctrl_tab_wraps_in_both_directions() {
        assert_eq!(tab_index_after_ctrl_tab(0, 3, false), Some(1));
        assert_eq!(tab_index_after_ctrl_tab(0, 3, true), Some(2));
        assert_eq!(tab_index_after_ctrl_tab(2, 3, false), Some(0));
        assert_eq!(tab_index_after_ctrl_tab(2, 3, true), Some(1));
        assert_eq!(tab_index_after_ctrl_tab(0, 0, true), None);
    }
}
