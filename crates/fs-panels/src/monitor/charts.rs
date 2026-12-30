use super::{format_rate, MonitorData};
use crate::paint::{label, row};
use fs_ui_kit::Palette;
use gpui::{
    canvas, div, fill, point, prelude::*, px, rgb, size, Bounds, Div, PathBuilder, Pixels, Rgba,
    Window,
};

pub const GREEN: u32 = 0x3da45e;
pub const RED: u32 = 0xd9534f;
pub const BLUE: u32 = 0x2c81cd;

struct Series {
    values: Vec<f64>,
    color: Rgba,
    area: bool,
}

fn trace(window: &mut Window, bounds: Bounds<Pixels>, series: &Series, peak: f64) {
    let values = &series.values;
    if values.is_empty() {
        return;
    }
    let n = values.len().saturating_sub(1).max(1);
    let at = |i: usize| {
        let level = (values[i] / peak).clamp(0., 1.) as f32;
        point(
            bounds.left() + bounds.size.width * (i as f32 / n as f32),
            bounds.bottom() - bounds.size.height * level,
        )
    };
    if values.len() == 1 {
        window.paint_quad(fill(Bounds::new(at(0), size(px(2.), px(2.))), series.color));
        return;
    }
    let mut path = PathBuilder::stroke(px(1.5));
    path.move_to(at(0));
    let mut area = series.area.then(PathBuilder::fill);
    if let Some(a) = &mut area {
        a.move_to(bounds.bottom_left());
        a.line_to(at(0));
    }
    for i in 1..=n {
        let p = at(i);
        path.line_to(p);
        if let Some(a) = &mut area {
            a.line_to(p);
        }
    }
    if let Some(mut a) = area {
        a.line_to(bounds.bottom_right());
        a.close();
        if let Ok(area) = a.build() {
            window.paint_path(
                area,
                Rgba {
                    a: 0.19,
                    ..series.color
                },
            );
        }
    }
    if let Ok(line) = path.build() {
        window.paint_path(line, series.color);
    }
}

fn plot(series: Vec<Series>, peak: f64) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if bounds.size.width < px(2.) || bounds.size.height < px(2.) {
                return;
            }
            let b = Bounds::new(
                bounds.origin + point(px(1.), px(1.)),
                size(bounds.size.width - px(2.), bounds.size.height - px(2.)),
            );
            for i in 0..=4 {
                let y = b.top() + b.size.height * (i as f32 / 4.);
                window.paint_quad(fill(
                    Bounds::new(point(b.left(), y), size(b.size.width, px(1.))),
                    rgb(0xdfe6ec),
                ));
            }
            for i in 0..=6 {
                let x = b.left() + b.size.width * (i as f32 / 6.);
                window.paint_quad(fill(
                    Bounds::new(point(x, b.top()), size(px(1.), b.size.height)),
                    rgb(0xe8eef1),
                ));
            }
            for s in &series {
                trace(window, b, s, peak);
            }
        },
    )
    .size_full()
}

pub fn usage(data: &MonitorData, cpu: bool) -> Div {
    let history = if cpu {
        &data.cpu_history
    } else {
        &data.mem_history
    };
    let series = Series {
        values: history.iter().copied().map(f64::from).collect(),
        color: rgb(if cpu { RED } else { GREEN }),
        area: true,
    };
    div()
        .size_full()
        .overflow_hidden()
        .bg(rgb(if cpu { 0xfff8f7 } else { 0xf6fcf7 }))
        .child(plot(vec![series], 100.))
}

pub fn rates(data: &MonitorData) -> Div {
    row(24.)
        .text_size(px(11.5))
        .gap(px(3.))
        .child(
            label(format!("↓ {}", format_rate(data.net_rx_rate)))
                .flex_1()
                .text_color(rgb(BLUE)),
        )
        .child(
            label(format!("↑ {}", format_rate(data.net_tx_rate)))
                .flex_1()
                .text_right()
                .text_color(rgb(GREEN)),
        )
}

fn scale(max: f64) -> f64 {
    if !max.is_finite() || max <= 1. {
        return 1.;
    }
    let base = 10f64.powf(max.log10().floor());
    let multiple = max / base;
    if multiple <= 1. {
        base
    } else if multiple <= 2. {
        2. * base
    } else if multiple <= 5. {
        5. * base
    } else {
        10. * base
    }
}

fn tick(value: f64) -> String {
    if value < 1. {
        return "0".into();
    }
    format_rate(value)
        .trim_end_matches("B/s")
        .replace(".0 ", "")
        .replace(' ', "")
}

pub fn network(data: &MonitorData, height: f32) -> Div {
    let max = data
        .net_rx_history
        .iter()
        .chain(&data.net_tx_history)
        .copied()
        .fold(0., f64::max);
    let peak = scale(max);
    let series = vec![
        Series {
            values: data.net_rx_history.iter().copied().collect(),
            color: rgb(BLUE),
            area: false,
        },
        Series {
            values: data.net_tx_history.iter().copied().collect(),
            color: rgb(GREEN),
            area: false,
        },
    ];
    row(height)
        .gap(px(3.))
        .child(
            div()
                .w(px(39.))
                .flex_shrink_0()
                .h_full()
                .flex()
                .flex_col()
                .justify_between()
                .text_size(px(10.))
                .line_height(px(12.))
                .text_color(Palette::muted())
                .text_right()
                .children([peak, peak / 2., 0.].map(|n| label(tick(n)))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .py(px(5.))
                .overflow_hidden()
                .child(plot(series, peak)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn network_axis_bounds_both_series_and_formats_compact_labels() {
        for value in [0., 1., 9., 99., 100., 251., 10240., 1e10] {
            assert!(scale(value) >= value && scale(value).is_finite());
        }
        assert_eq!(tick(1024.), "1K");
        assert_eq!(tick(0.), "0");
        assert_eq!(tick(1536.), "1.5K");
    }
}
