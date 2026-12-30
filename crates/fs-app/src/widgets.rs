use crate::view::AppView;
use fs_ui_kit::Palette as P;
use gpui::{prelude::*, *};

pub fn row() -> Div {
    div().flex().flex_row().items_center().min_w_0()
}
pub fn col() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
pub fn grow() -> Div {
    div().flex_1().min_w_0().min_h_0()
}
pub fn label(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}
pub fn muted(text: impl Into<SharedString>) -> Div {
    label(text).text_color(P::muted())
}
pub fn heading(text: impl Into<SharedString>) -> Div {
    label(text).font_weight(FontWeight::SEMIBOLD)
}
pub fn badge(text: impl Into<SharedString>) -> Div {
    label(text)
        .flex_none()
        .rounded(px(3.))
        .px(px(5.))
        .bg(P::accent_light())
        .text_color(P::accent())
        .text_size(px(11.))
        .line_height(px(18.))
}
pub fn act(
    cx: &Context<AppView>,
    f: impl Fn(&mut AppView) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let view = cx.weak_entity();
    move |_, _, cx| {
        cx.stop_propagation();
        let _ = view.update(cx, |this, cx| {
            f(this);
            cx.notify();
        });
    }
}
pub fn item(id: impl Into<ElementId>) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .hover(|s| s.bg(P::hover()))
}
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    item(id)
        .h(px(28.))
        .justify_center()
        .px(px(11.))
        .rounded(px(3.))
        .border_1()
        .border_color(P::border())
        .bg(P::content())
        .whitespace_nowrap()
        .child(text.into())
}
pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .h(px(28.))
        .justify_center()
        .px(px(11.))
        .rounded(px(3.))
        .border_1()
        .whitespace_nowrap()
        .child(text.into())
        .min_w(px(72.))
        .text_color(P::content())
        .bg(P::accent())
        .border_color(P::accent())
        .hover(|s| s.bg(rgb(0x1969af)))
}
pub fn choice(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    button(id, text).when(on, |s| {
        s.border_color(P::accent())
            .bg(P::accent_light())
            .text_color(P::accent())
    })
}
pub fn check(id: impl Into<ElementId>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    item(id)
        .gap(px(6.))
        .h(px(24.))
        .rounded(px(3.))
        .child(
            row()
                .justify_center()
                .size(px(15.))
                .rounded(px(3.))
                .border_1()
                .border_color(P::border())
                .bg(P::content())
                .when(on, |s| {
                    s.bg(P::accent())
                        .border_color(P::accent())
                        .text_color(P::content())
                        .text_size(px(12.))
                        .line_height(px(14.))
                        .child("✓")
                }),
        )
        .child(label(text))
}
pub fn form_row(name: &'static str, el: impl IntoElement) -> Div {
    row()
        .gap(px(10.))
        .min_h(px(28.))
        .flex_none()
        .child(label(name).w(px(94.)).flex_none())
        .child(grow().child(el))
}
pub fn icon(id: impl Into<ElementId>, content: impl IntoElement) -> Stateful<Div> {
    item(id)
        .size(px(26.))
        .rounded(px(3.))
        .justify_center()
        .child(content)
}
pub fn copy(
    cx: &mut Context<AppView>,
    s: String,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let view = cx.weak_entity();
    move |_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(s.clone()));
        let _ = view.update(cx, |v, cx| {
            v.model.notify("已复制到剪贴板");
            cx.notify();
        });
    }
}
