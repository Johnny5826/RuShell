//! GPUI terminal surface. The emulator owns the viewport and all escape-sequence state.
mod drawing;
mod keys;

use drawing::{Frame, Grid, Line};
use fs_core::{Rgb, TerminalTheme};
use fs_term::{CellColor, Terminal};
use fs_ui_kit::{Palette, DEFAULT_MONO, UI_FONT};
use gpui::{
    canvas, div, prelude::*, px, rgb, App, ClipboardItem, Context, CursorStyle, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta, ScrollEvent, SharedString, Window,
};
use keys::{interpret, Command};
use std::{cell::Cell, rc::Rc, sync::Arc};

#[derive(Clone)]
pub struct TerminalStyle {
    pub theme: TerminalTheme,
    pub font_family: SharedString,
    pub bold_font_family: SharedString,
    pub font_size: f32,
    pub background_image: Option<Arc<RenderImage>>,
}

impl Default for TerminalStyle {
    fn default() -> Self {
        Self {
            theme: TerminalTheme::default_theme(),
            font_family: DEFAULT_MONO.into(),
            bold_font_family: DEFAULT_MONO.into(),
            font_size: 14.,
            background_image: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    Input(Vec<u8>),
    Resize { cols: u16, rows: u16 },
}

fn color(c: Rgb) -> Rgba {
    rgb(u32::from_be_bytes([0, c.0, c.1, c.2]))
}

pub fn resolve_color(
    c: CellColor,
    theme: &TerminalTheme,
    is_fg: bool,
    bold: bool,
    dim: bool,
) -> Rgba {
    let base = match c {
        CellColor::Default if is_fg => theme.foreground,
        CellColor::Default => theme.background,
        CellColor::Rgb(r, g, b) => Rgb(r, g, b),
        CellColor::Indexed(i @ 0..=15) => theme.ansi[i as usize],
        CellColor::Indexed(i @ 16..=231) => {
            let n = i - 16;
            let cv = |x: u8| if x == 0 { 0 } else { 55 + x * 40 };
            Rgb(cv(n / 36), cv(n / 6 % 6), cv(n % 6))
        }
        CellColor::Indexed(i) => {
            let v = 8 + (i - 232) * 10;
            Rgb(v, v, v)
        }
    };
    let channel = |v: u8| {
        let mut v = f32::from(v);
        if is_fg && bold {
            v = (v + (255. - v) * 0.25).round();
        }
        if is_fg && dim {
            v = (v * 0.6).round();
        }
        v as u8
    };
    color(Rgb(channel(base.0), channel(base.1), channel(base.2)))
}

type Position = (u16, u16);
type Selection = (Position, Position);

fn sorted_selection(a: Position, b: Position) -> Selection {
    (a.min(b), a.max(b))
}

pub struct TerminalView {
    terminal: Terminal,
    style: TerminalStyle,
    focus: FocusHandle,
    grid: Rc<Cell<Grid>>,
    lines: Vec<Rc<Line>>,
    dirty: bool,

    selection: Option<Selection>,
    anchor: Option<Position>,
    menu: Option<Point<Pixels>>,
    auto_scroll: bool,
    wheel_remainder: f32,
}

impl EventEmitter<TerminalEvent> for TerminalView {}
impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TerminalView {
    pub fn new(terminal: Terminal, style: TerminalStyle, cx: &mut Context<Self>) -> Self {
        Self {
            auto_scroll: terminal.scrollback_offset() == 0,
            terminal,
            style,
            focus: cx.focus_handle(),
            grid: Default::default(),
            lines: Vec::new(),
            dirty: true,
            selection: None,
            anchor: None,
            menu: None,
            wheel_remainder: 0.,
        }
    }

    pub fn feed(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        self.terminal.feed(bytes);
        self.invalidate(cx);
    }

    pub fn set_style(&mut self, style: TerminalStyle, cx: &mut Context<Self>) {
        self.style = style;
        self.lines.clear();
        self.invalidate(cx);
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.terminal.reset();
        self.menu = None;
        self.clear_selection();
        self.scroll_to_bottom(cx);
    }

    pub fn cols(&self) -> u16 {
        self.terminal.cols()
    }
    pub fn rows(&self) -> u16 {
        self.terminal.rows()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.terminal.scroll_to_bottom();
        self.wheel_remainder = 0.;
        self.invalidate(cx);
    }

    fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.auto_scroll = self.terminal.scrollback_offset() == 0;
        self.dirty = true;
        cx.notify();
    }

    fn resize(&mut self, cx: &mut Context<Self>) {
        let (cols, rows) = self.grid.get().dimensions();
        if (cols, rows) != (self.cols(), self.rows()) {
            self.terminal.resize(cols, rows);
            self.clear_selection();
            self.invalidate(cx);
            cx.emit(TerminalEvent::Resize { cols, rows });
        }
    }

    fn clear_selection(&mut self) {
        self.anchor = None;
        self.selection = None;
    }

    fn cell_at(&self, pos: Point<Pixels>) -> Position {
        let (r, c) = self.grid.get().position(pos);
        let r = r.min(self.rows() - 1);
        let c = c.min(self.cols() - 1);
        (
            r,
            self.lines
                .get(r as usize)
                .map_or(c, |line| line.normalize(c)),
        )
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.menu = None;
        self.clear_selection();
        self.anchor = Some(self.cell_at(event.position));
        cx.notify();
    }

    fn drag(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(anchor) = self.anchor else { return };
        let head = self.cell_at(pos);
        let next =
            (anchor != head || self.selection.is_some()).then(|| sorted_selection(anchor, head));
        if next != self.selection {
            self.selection = next;
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drag(event.position, cx);
        self.anchor = None;
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_delta(event, cx);
        cx.stop_propagation();
    }

    fn scroll_delta(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        // GPUI's Windows backend has already multiplied by the system lines per notch.
        self.wheel_remainder += match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => delta.y / self.grid.get().height.max(px(1.)),
        };
        let lines = self.wheel_remainder.trunc() as isize;
        if lines != 0 {
            self.wheel_remainder -= lines as f32;
            self.terminal.scroll_lines(lines);
            self.clear_selection();
            self.menu = None;
            self.invalidate(cx);
        }
    }

    fn send(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        if self.auto_scroll {
            self.terminal.scroll_to_bottom();
        }
        self.clear_selection();
        cx.emit(TerminalEvent::Input(bytes));
    }

    fn command(&mut self, cmd: Command, cx: &mut Context<Self>) {
        self.menu = None;
        match cmd {
            Command::Copy => {
                if let Some((start, (row, col))) = self.selection {
                    let text = self
                        .terminal
                        .text_range(start, (row, col.saturating_add(1)));
                    if !text.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
            }
            Command::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.send(self.terminal.encode_paste(&text), cx);
                }
            }
            Command::SelectAll => {
                self.selection = Some(((0, 0), (self.rows() - 1, self.cols() - 1)))
            }
            Command::Clear => self.clear_selection(),
            Command::Key(input) => self.send(self.terminal.encode_key(&input), cx),
            Command::Text(text) => self.send(self.terminal.encode_text(&text), cx),
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        if self.menu.is_some() && event.keystroke.key == "escape" {
            self.menu = None;
            cx.notify();
        } else if let Some(cmd) = interpret(&event.keystroke) {
            self.command(cmd, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn context_menu(&self, pos: Point<Pixels>, cx: &Context<Self>) -> impl IntoElement {
        let selected = self.selection.is_some();
        let bounds = self.grid.get().bounds;
        let x = (pos.x - bounds.origin.x)
            .min(bounds.size.width - px(104.))
            .max(px(0.));
        let y = (pos.y - bounds.origin.y)
            .min(bounds.size.height - px(106.))
            .max(px(0.));
        div()
            .absolute()
            .left(x)
            .top(y)
            .w(px(104.))
            .py(px(4.))
            .occlude()
            .font_family(UI_FONT)
            .text_size(px(12.))
            .text_color(Palette::text())
            .bg(Palette::content())
            .border_1()
            .border_color(Palette::border())
            .rounded_sm()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(
                [
                    ("复制", Command::Copy, selected),
                    ("粘贴", Command::Paste, true),
                    ("全选", Command::SelectAll, true),
                    ("清空选区", Command::Clear, selected),
                ]
                .into_iter()
                .map(|(label, cmd, enabled)| {
                    div()
                        .id(label)
                        .h(px(24.))
                        .line_height(px(24.))
                        .px(px(10.))
                        .child(label)
                        .when(!enabled, |d| d.text_color(Palette::muted()))
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(Palette::hover()))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.command(cmd.clone(), cx)
                                    }),
                                )
                        })
                }),
            )
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = Frame::prepare(self, window);
        let grid = self.grid.clone();
        let view = cx.weak_entity();
        let dimensions = (self.cols(), self.rows());
        let surface = canvas(
            move |bounds, window, cx| {
                let layout = Grid {
                    bounds,
                    width: frame.width,
                    height: frame.height,
                };
                grid.set(layout);
                // Only act on the final layout of a frame. Recheck inside resize to coalesce callbacks.
                if bounds.size.width > px(0.)
                    && bounds.size.height > px(0.)
                    && layout.dimensions() != dimensions
                {
                    window.defer(cx, move |_, cx| {
                        let _ = view.update(cx, |v, cx| v.resize(cx));
                    });
                }
                layout
            },
            move |_, layout, window, cx| frame.paint(layout, window, cx),
        )
        .size_full();

        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .key_context("Terminal")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    this.drag(e.position, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    this.focus(window, cx);
                    this.anchor = None;
                    this.menu = Some(e.position);
                    cx.notify();
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.menu.take().is_some() {
                    cx.notify();
                }
            }))
            .child(surface)
            .when_some(self.menu, |d, pos| d.child(self.context_menu(pos, cx)))
    }
}

#[cfg(all(test, windows))]
mod headless {
    use super::*;
    use fs_term::TermEncoding;
    use gpui::{point, size, Bounds, Keystroke};
    use std::cell::RefCell;

    #[test]
    fn gpui_terminal_resize_input_and_scroll_events() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let events = log.clone();
        gpui_platform::headless().run(move |cx| {
            let entity = cx.new(|cx| {
                TerminalView::new(
                    Terminal::new(80, 24, 300, TermEncoding::Utf8),
                    TerminalStyle::default(),
                    cx,
                )
            });
            cx.subscribe(&entity, move |_, event: &TerminalEvent, _| {
                events.borrow_mut().push(event.clone())
            })
            .detach();
            // Activate the subscription before dispatching the batch of synthetic inputs.
            entity.update(cx, |_, _| {});
            entity.update(cx, |view, cx| {
                view.grid.set(Grid {
                    bounds: Bounds::new(point(px(0.), px(0.)), size(px(972.), px(548.))),
                    width: px(8.),
                    height: px(18.),
                });
                view.resize(cx);
                view.resize(cx);
                assert_eq!((view.cols(), view.rows()), (120, 30));
                for _ in 0..45 {
                    view.feed(b"line\r\n", cx);
                }
                let scroll = |lines| ScrollEvent {
                    delta: ScrollDelta::Lines(point(0., lines)),
                    ..Default::default()
                };
                view.scroll_delta(&scroll(3.), cx);
                assert!(!view.auto_scroll);
                assert_eq!(view.terminal.scrollback_offset(), 3);
                view.feed(b"more\r\n", cx);
                let offset = view.terminal.scrollback_offset();
                assert!(offset >= 3);
                for key in ["ctrl-c", "enter", "tab", "escape"] {
                    view.command(interpret(&Keystroke::parse(key).unwrap()).unwrap(), cx);
                }
                assert_eq!(view.terminal.scrollback_offset(), offset);
                view.scroll_delta(&scroll(-40.), cx);
                assert!(view.auto_scroll);
                view.command(Command::SelectAll, cx);
                assert!(view.selection.is_some());
                view.reset(cx);
                assert!(view.selection.is_none() && view.auto_scroll);
                assert_eq!(view.terminal.scrollback_offset(), 0);
            });
            cx.quit();
        });
        assert_eq!(
            *log.borrow(),
            vec![
                TerminalEvent::Resize {
                    cols: 120,
                    rows: 30
                },
                TerminalEvent::Input(vec![3]),
                TerminalEvent::Input(vec![13]),
                TerminalEvent::Input(vec![9]),
                TerminalEvent::Input(vec![27]),
            ]
        );
    }
}
