//! Layout primitives shared by the file and monitoring panels.
use fs_ui_kit::{Palette, UI_FONT};
use gpui::{div, prelude::*, px, relative, rgb, Div, Rgba, SharedString};

pub fn panel() -> Div {
    div()
        .size_full()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .font_family(UI_FONT)
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(Palette::text())
        .bg(Palette::content())
}

pub fn row(height: f32) -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .h(px(height))
        .flex_shrink_0()
        .overflow_hidden()
}

pub fn label(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}

pub fn bar(fraction: f32, color: Rgba, height: f32) -> Div {
    div()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(0xe2e7ec))
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0., 1.)))
                .rounded_full()
                .bg(color),
        )
}
