use super::{color, resolve_color, Position, Selection, TerminalStyle, TerminalView};
use fs_term::{CellColor, CellData};
use gpui::{
    fill, font, outline, point, px, rgba, size, App, BorderStyle, Bounds, FontStyle, FontWeight,
    ObjectFit, Pixels, Point, Rgba, ShapedLine, TextAlign, TextRun, Window,
};
use std::rc::Rc;

const PAD_X: f32 = 6.;
const PAD_Y: f32 = 4.;

#[derive(Default, Clone, Copy)]
pub(super) struct Grid {
    pub bounds: Bounds<Pixels>,
    pub width: Pixels,
    pub height: Pixels,
}

impl Grid {
    pub fn dimensions(self) -> (u16, u16) {
        let cols = (self.bounds.size.width - px(2. * PAD_X)) / self.width.max(px(1.));
        let rows = (self.bounds.size.height - px(2. * PAD_Y)) / self.height.max(px(1.));
        ((cols.floor() as u16).max(2), (rows.floor() as u16).max(1))
    }

    fn origin(self) -> Point<Pixels> {
        self.bounds.origin + point(px(PAD_X), px(PAD_Y))
    }

    pub fn position(self, pos: Point<Pixels>) -> Position {
        let offset = pos - self.origin();
        let (cols, rows) = self.dimensions();
        let col = (offset.x / self.width.max(px(1.))) as u16;
        let row = (offset.y / self.height.max(px(1.))) as u16;
        (row.min(rows - 1), col.min(cols - 1))
    }

    fn rect(self, row: usize, col: usize, span: usize) -> Bounds<Pixels> {
        Bounds::new(
            self.origin() + point(self.width * col as f32, self.height * row as f32),
            size(self.width * span as f32, self.height),
        )
    }
}

fn normalize(cells: &[CellData], col: u16) -> u16 {
    if cells.get(col as usize).is_some_and(|c| c.wide_continuation) {
        col.saturating_sub(1)
    } else {
        col
    }
}

fn colors(cell: &CellData, style: &TerminalStyle) -> (Rgba, Option<Rgba>) {
    let fg = resolve_color(cell.fg, &style.theme, true, cell.bold, cell.dim);
    let bg = resolve_color(cell.bg, &style.theme, false, false, false);
    if cell.inverse {
        (bg, Some(fg))
    } else {
        (fg, (cell.bg != CellColor::Default).then_some(bg))
    }
}

fn shape(
    text: &str,
    cell: &CellData,
    fg: Rgba,
    style: &TerminalStyle,
    width: Option<Pixels>,
    window: &Window,
) -> ShapedLine {
    let mut face = if cell.bold {
        font(style.bold_font_family.clone())
    } else {
        font(style.font_family.clone())
    };
    if cell.bold {
        face.weight = FontWeight::BOLD;
    }
    if cell.italic {
        face.style = FontStyle::Italic;
    }
    let run = TextRun {
        len: text.len(),
        font: face,
        color: fg.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(
        text.to_owned().into(),
        px(style.font_size.max(1.)),
        &[run],
        width,
    )
}

struct Glyphs {
    x: Pixels,
    text: ShapedLine,
}

/// Cache by the emulator's exact row contents. Moving the selection never re-shapes text.
pub(super) struct Line {
    cells: Vec<CellData>,
    glyphs: Vec<Glyphs>,
    backgrounds: Vec<(usize, usize, Rgba)>,
    underlines: Vec<(usize, usize, Rgba)>,
    cursor: Option<u16>,
    cursor_glyph: Option<ShapedLine>,
}

impl Line {
    pub fn normalize(&self, col: u16) -> u16 {
        normalize(&self.cells, col)
    }

    fn new(
        cells: Vec<CellData>,
        cursor: Option<u16>,
        style: &TerminalStyle,
        width: Pixels,
        window: &Window,
    ) -> Self {
        let mut glyphs = Vec::new();
        let mut backgrounds = Vec::new();
        let mut underlines = Vec::new();
        let mut col = 0;
        while col < cells.len() {
            let cell = &cells[col];
            if cell.wide_continuation {
                col += 1;
                continue;
            }
            let (fg, bg) = colors(cell, style);
            let span = if cell.wide { 2 } else { 1 };
            let mut end = col + span;
            let ascii = |c: &CellData| !c.wide && !c.wide_continuation && c.ch.len() == 1;
            // Merge ordinary monospace runs. Give fallback/combined glyphs their own precise box.
            if ascii(cell) {
                while let Some(next) = cells.get(end) {
                    if !(ascii(next)
                        && next.bold == cell.bold
                        && next.italic == cell.italic
                        && next.underline == cell.underline
                        && next.fg == cell.fg
                        && next.bg == cell.bg
                        && next.dim == cell.dim
                        && next.inverse == cell.inverse)
                    {
                        break;
                    }
                    end += 1;
                }
            }
            if let Some(bg) = bg {
                backgrounds.push((col, end - col, bg));
            }
            if cell.underline {
                underlines.push((col, end - col, fg));
            }
            if ascii(cell) {
                let text: String = cells[col..end].iter().map(|c| c.ch.as_str()).collect();
                if !text.trim().is_empty() {
                    glyphs.push(Glyphs {
                        x: width * col as f32,
                        text: shape(&text, cell, fg, style, Some(width), window),
                    });
                }
            } else if !cell.ch.is_empty() {
                let text = shape(&cell.ch, cell, fg, style, None, window);
                let x = width * col as f32 + (width * span as f32 - text.width) / 2.;
                glyphs.push(Glyphs { x, text });
            }
            col = end;
        }
        let cursor_glyph = cursor
            .and_then(|col| cells.get(col as usize))
            .filter(|c| !c.ch.trim().is_empty())
            .map(|c| shape(&c.ch, c, color(style.theme.background), style, None, window));
        Self {
            cells,
            glyphs,
            backgrounds,
            underlines,
            cursor,
            cursor_glyph,
        }
    }
}

pub(super) struct Frame {
    pub width: Pixels,
    pub height: Pixels,
    style: TerminalStyle,
    lines: Vec<Rc<Line>>,
    selection: Option<Selection>,
    focused: bool,
}

impl Frame {
    pub fn prepare(view: &mut TerminalView, window: &Window) -> Self {
        let style = &view.style;
        let font_size = style.font_size.max(1.);
        let system = window.text_system();
        let face = system.resolve_font(&font(style.font_family.clone()));
        let width = system
            .advance(face, px(font_size), 'M')
            .map(|s| s.width)
            .unwrap_or_else(|_| px(font_size * 0.6))
            .max(px(1.));
        let height = px(font_size * 1.35);
        if view.dirty || width != view.grid.get().width {
            let snap = view.terminal.snapshot();
            let cursor =
                (snap.cursor_visible && snap.scrollback_offset == 0 && snap.cursor.1 < snap.cols)
                    .then_some(snap.cursor);
            let old = std::mem::take(&mut view.lines);
            view.lines = snap
                .cells
                .into_iter()
                .enumerate()
                .map(|(r, cells)| {
                    let col = cursor
                        .filter(|&(y, _)| y as usize == r)
                        .map(|(_, x)| normalize(&cells, x));
                    if let Some(cached) = old.get(r) {
                        if width == view.grid.get().width
                            && cached.cursor == col
                            && cached.cells == cells
                        {
                            return cached.clone();
                        }
                    }
                    Rc::new(Line::new(cells, col, style, width, window))
                })
                .collect();
            view.dirty = false;
        }
        Self {
            width,
            height,
            style: style.clone(),
            lines: view.lines.clone(),
            selection: view.selection,
            focused: view.focus.is_focused(window),
        }
    }

    pub fn paint(&self, grid: Grid, window: &mut Window, cx: &mut App) {
        let bounds = grid.bounds;
        let theme = &self.style.theme;
        window.paint_quad(fill(bounds, color(theme.background)));
        if let Some(image) = &self.style.background_image {
            let dims = image.size(0);
            if dims.width.0 > 0 && dims.height.0 > 0 {
                let cover = ObjectFit::Cover.get_bounds(bounds, dims);
                if window
                    .paint_image(bounds, cover, Default::default(), image.clone(), 0, false)
                    .is_ok()
                {
                    window.paint_quad(fill(bounds, rgba(0x00000059)));
                }
            }
        }
        let mut selection = color(theme.selection);
        selection.a = 0.55;
        let (cols, rows) = grid.dimensions();
        for (r, line) in self.lines.iter().take(rows as usize).enumerate() {
            for &(col, span, bg) in &line.backgrounds {
                window.paint_quad(fill(grid.rect(r, col, span), bg));
            }
            if let Some(((sr, sc), (er, ec))) = self.selection {
                if (sr..=er).contains(&(r as u16)) {
                    let start = if r == sr as usize { sc as usize } else { 0 };
                    let end = if r == er as usize {
                        ec as usize
                            + if line.cells.get(ec as usize).is_some_and(|c| c.wide) {
                                2
                            } else {
                                1
                            }
                    } else {
                        cols as usize
                    };
                    window.paint_quad(fill(
                        grid.rect(r, start, end.saturating_sub(start)),
                        selection,
                    ));
                }
            }
            let origin = grid.rect(r, 0, 1).origin;
            for glyph in &line.glyphs {
                let _ = glyph.text.paint(
                    origin + point(glyph.x, px(0.)),
                    self.height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            for &(col, span, fg) in &line.underlines {
                let mut rect = grid.rect(r, col, span);
                rect.origin.y += self.height - px(1.);
                rect.size.height = px(1.);
                window.paint_quad(fill(rect, fg));
            }
            if let Some(col) = line.cursor {
                let span = if line.cells[col as usize].wide { 2 } else { 1 };
                let rect = grid.rect(r, col as usize, span);
                if self.focused {
                    window.paint_quad(fill(rect, color(theme.cursor)));
                    if let Some(text) = &line.cursor_glyph {
                        let _ = text.paint(
                            rect.origin,
                            self.height,
                            TextAlign::Center,
                            Some(rect.size.width),
                            window,
                            cx,
                        );
                    }
                } else {
                    window.paint_quad(outline(rect, color(theme.cursor), BorderStyle::Solid));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_uses_local_coordinates_and_clamps_outside_drag() {
        let grid = Grid {
            bounds: Bounds::new(point(px(10.), px(20.)), size(px(652.), px(440.))),
            width: px(8.),
            height: px(18.),
        };
        assert_eq!(grid.dimensions(), (80, 24));
        assert_eq!(grid.position(point(px(-1.), px(0.))), (0, 0));
        assert_eq!(grid.position(point(px(32.), px(78.))), (3, 2));
        assert_eq!(grid.position(point(px(777.), px(500.))), (23, 79));
        assert_eq!(Grid::default().dimensions(), (2, 1));
    }

    #[test]
    fn wide_continuations_and_reversed_selection() {
        let mut terminal = fs_term::Terminal::new(8, 2, 10, fs_term::TermEncoding::Utf8);
        terminal.feed("a中b\r\nxy".as_bytes());
        let cells = terminal.snapshot().cells;
        assert_eq!(normalize(&cells[0], 2), 1);
        let (a, b) = super::super::sorted_selection((1, 1), (0, 1));
        assert_eq!(terminal.text_range(a, (b.0, b.1 + 1)), "中b\nxy");
    }

    #[test]
    fn inverse_swaps_foreground_and_background() {
        let style = TerminalStyle::default();
        let cell = CellData {
            inverse: true,
            ..Default::default()
        };
        assert_eq!(
            colors(&cell, &style),
            (
                color(style.theme.background),
                Some(color(style.theme.foreground))
            )
        );
    }

    #[test]
    fn cover_centers_and_crops_the_wider_image() {
        let bounds = Bounds::new(point(px(12.), px(15.)), size(px(100.), px(100.)));
        let crop = ObjectFit::Cover.get_bounds(bounds, size(200u32.into(), 100u32.into()));
        assert_eq!(crop.origin, point(px(-38.), px(15.)));
        assert_eq!(crop.size, size(px(200.), px(100.)));
    }
}
