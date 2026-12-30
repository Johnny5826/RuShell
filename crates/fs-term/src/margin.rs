//! Keep the rightmost glyph intact across vt100 0.15 grid size changes
//! and handle wrapping on single-row and single-column grids.
#[derive(Default)]
pub(super) struct Margin {
    control: Control,
    pending: Vec<u8>,
    streaming_control: bool,
}

impl Margin {
    // vt100 can restore the cursor past the last column by redrawing the last
    // glyph. Start with default attributes and restore the active ones too.
    pub(super) fn wrap_state(&self, screen: &vt100::Screen) -> Option<Vec<u8>> {
        let (row, col) = screen.cursor_position();
        if self.streaming_control || col != screen.size().1 {
            return None;
        }
        let last = screen.cell(row, col - 1)?;
        let mut state = b"\x1b[m".to_vec();
        if last.has_contents() || last.is_wide_continuation() {
            // Redraw in place: absolute cursor addressing would apply the
            // scroll region's origin a second time in DEC origin mode.
            let width = if last.is_wide_continuation() {
                state.push(8); // back up to the wide glyph's leading cell
                2
            } else {
                1
            };
            state.extend(
                screen
                    .rows_formatted(col - width, width)
                    .nth(usize::from(row))?,
            );
        } else {
            state.extend(screen.cursor_state_formatted());
        }
        state.extend(screen.attributes_formatted());
        Some(state)
    }

    // vt100's resize truncates a row without clearing a wide glyph whose
    // second cell would be lost. A later overwrite would index past the end.
    pub(super) fn clip_wide(&self, parser: &mut vt100::Parser, rows: u16, cols: u16) {
        if self.streaming_control {
            return;
        }
        // set_size truncates both grids. DECSET 47 switches between them
        // without clearing cells or overwriting the saved cursor as 1049 does.
        let (other, restore) = if parser.screen().alternate_screen() {
            (b"\x1b[?47l", b"\x1b[?47h")
        } else {
            (b"\x1b[?47h", b"\x1b[?47l")
        };
        Self::clip_grid(parser, rows, cols);
        parser.process(other);
        Self::clip_grid(parser, rows, cols);
        parser.process(restore);
    }

    fn clip_grid(parser: &mut vt100::Parser, rows: u16, cols: u16) {
        let (y, x) = parser.screen().cursor_position();
        let mut moved = false;
        for row in 0..rows {
            if parser
                .screen()
                .cell(row, cols - 1)
                .is_some_and(vt100::Cell::is_wide)
            {
                // VPA and CHA address the grid independently of origin mode.
                parser.process(format!("\x1b[{}d\x1b[{cols}G\x1b[X", row + 1).as_bytes());
                moved = true;
            }
        }
        if moved {
            parser.process(
                format!("\x1b[{}d\x1b[{}G", y.saturating_add(1), x.saturating_add(1)).as_bytes(),
            );
        }
    }

    pub(super) fn process(&mut self, parser: &mut vt100::Parser, mut bytes: &[u8]) {
        let (rows, cols) = parser.screen().size();
        while let Some((&byte, rest)) = bytes.split_first() {
            // Keep partial sequences out of vt100 so restoring the cursor
            // between chunks cannot splice an escape into a CSI, OSC or glyph.
            if self.control != Control::Text || (self.pending.is_empty() && byte == 0x1b) {
                self.control.advance(byte);
                self.pending.push(byte);
                // Bound buffering for long control strings such as OSC.
                if self.control == Control::Text || self.pending.len() >= 4096 {
                    parser.process(&self.pending);
                    self.pending.clear();
                    self.streaming_control = self.control != Control::Text;
                    if !self.streaming_control {
                        // A saved cursor (including DECSET 1049's) predates
                        // a resize and vt100 restores it without clamping.
                        let (row, col) = parser.screen().cursor_position();
                        if row >= rows {
                            parser.process(format!("\x1b[{rows}d").as_bytes());
                        }
                        if col > cols {
                            parser.process(format!("\x1b[{cols}G").as_bytes());
                        }
                    }
                }
                bytes = rest;
                continue;
            }

            if self.pending.is_empty() && rows > 1 && cols > 1 {
                // Forward ordinary runs without allocating or splitting glyphs.
                let stop = bytes.iter().position(|b| *b == 0x1b).unwrap_or(bytes.len());
                let end = complete_prefix(&bytes[..stop]);
                parser.process(&bytes[..end]);
                self.pending.extend_from_slice(&bytes[end..stop]);
                bytes = &bytes[stop..];
                continue;
            }

            bytes = rest;
            self.pending.push(byte);
            if self.pending.len() < utf8_width(self.pending[0])
                && (self.pending.len() == 1 || byte & 0xc0 == 0x80)
            {
                continue;
            }
            let col = parser.screen().cursor_position().1;
            if byte < 0x20 || byte == 0x7f || col < cols - 1 || (rows > 1 && cols > 1) {
                parser.process(&self.pending);
            } else {
                write_at_margin(parser, &self.pending, cols, col);
            }
            self.pending.clear();
        }
    }
}

fn write_at_margin(parser: &mut vt100::Parser, glyph: &[u8], cols: u16, col: u16) {
    let width = if glyph.is_ascii() {
        1
    } else {
        // Only tiny terminals need a width check. Use vt100's own rules
        // for wide and combining characters without a second width table.
        let mut probe = vt100::Parser::new(2, 2, 0);
        probe.process(glyph);
        probe.screen().cursor_position().1
    };
    if width.min(cols) > cols.saturating_sub(col) {
        parser.process(b"\r\n");
    }
    if width > cols {
        parser.process("\u{fffd}".as_bytes());
    } else {
        parser.process(glyph);
    }
}

fn utf8_width(lead: u8) -> usize {
    match lead {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    }
}

fn complete_prefix(bytes: &[u8]) -> usize {
    for (i, &byte) in bytes.iter().enumerate().rev().take(3) {
        if byte & 0xc0 != 0x80 {
            if bytes.len() - i < utf8_width(byte) {
                return i;
            }
            break;
        }
    }
    bytes.len()
}

// Track boundaries only, so that control parameters and titles are never
// mistaken for printable text at the margin, including across feed calls.
#[derive(Default, PartialEq, Eq)]
enum Control {
    #[default]
    Text,
    Escape,
    Intermediate,
    Csi,
    Osc,
    String,
}

impl Control {
    fn advance(&mut self, byte: u8) {
        use Control::*;
        *self = match (&*self, byte) {
            (_, 0x1b) => Escape,
            (_, 0x18 | 0x1a) | (Osc, 7) | (String, 0x9c) => Text,
            (Escape, b'[') => Csi,
            (Escape, b']') => Osc,
            (Escape, b'P' | b'X' | b'^' | b'_') => String,
            (Escape, 0x20..=0x2f) => Intermediate,
            (Escape | Intermediate, 0x30..=0x7e) | (Csi, 0x40..=0x7e) => Text,
            _ => return,
        };
    }
}
