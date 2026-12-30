//! Keep the rightmost glyph intact across vt100 0.15 grid size changes
//! and handle wrapping on single-row and single-column grids.
#[derive(Default)]
pub(super) struct Margin {
    control: Control,
    pending: String,
    overflow: bool,
    title: Option<String>,
}

impl Margin {
    // vt100 can restore the cursor past the last column by redrawing the last
    // glyph. Start with default attributes and restore the active ones too.
    pub(super) fn wrap_state(&self, screen: &vt100::Screen) -> Option<Vec<u8>> {
        let (row, col) = screen.cursor_position();
        if col != screen.size().1 {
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

    pub(super) fn take_title(&mut self) -> Option<String> {
        self.title.take()
    }

    #[cfg(test)]
    pub(super) fn pending_bytes(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn process(&mut self, parser: &mut vt100::Parser, mut text: &str) {
        let (rows, cols) = parser.screen().size();
        while !text.is_empty() {
            if self.control == Control::Text && rows > 1 && cols > 1 {
                let end = text.find('\x1b').unwrap_or(text.len());
                parser.process(&text.as_bytes()[..end]);
                text = &text[end..];
                if text.is_empty() {
                    break;
                }
            }
            // The incremental decoder always supplies complete UTF-8 scalars.
            let ch = text.chars().next().unwrap();
            let glyph = &text.as_bytes()[..ch.len_utf8()];
            text = &text[ch.len_utf8()..];
            if self.control != Control::Text || ch == '\x1b' {
                self.advance(parser, ch);
                continue;
            }
            let col = parser.screen().cursor_position().1;
            if ch.is_control() || col < cols - 1 {
                parser.process(glyph);
            } else {
                write_at_margin(parser, glyph, cols, col);
            }
        }
    }

    fn begin(&mut self, control: Control) {
        self.pending.clear();
        self.overflow = false;
        self.control = control;
    }

    fn push(&mut self, ch: char, limit: usize) {
        self.overflow |= self.pending.len() + ch.len_utf8() > limit;
        if !self.overflow {
            self.pending.push(ch);
        }
    }

    fn finish_osc(&mut self) {
        // vt100 0.15 only uses OSC 0/1/2 and can log unhandled parameters.
        // Do not pass any OSC through, in particular clipboard requests (52).
        if let Some(s) = self
            .pending
            .strip_prefix("0;")
            .or_else(|| self.pending.strip_prefix("2;"))
        {
            self.title = Some(s.chars().take(MAX_TITLE_CHARS).collect());
        }
        self.begin(Control::Text);
    }

    fn advance(&mut self, parser: &mut vt100::Parser, ch: char) {
        use Control::*;
        if matches!(ch, '\x18' | '\x1a') {
            self.begin(Text);
            return;
        }
        if self.control == OscEscape {
            if ch == '\\' {
                self.finish_osc();
                return;
            }
            // ESC followed by a different command cancels the pending OSC.
            self.begin(Escape);
            self.pending.push('\x1b');
        }
        if ch == '\x1b' {
            if self.control == Osc {
                self.control = OscEscape;
            } else {
                self.begin(Escape);
                self.pending.push(ch);
            }
            return;
        }
        match self.control {
            Osc => {
                if matches!(ch, '\x07' | '\u{9c}') {
                    self.finish_osc();
                } else if !ch.is_control() {
                    match self.pending.as_str() {
                        "" if !matches!(ch, '0' | '2') => self.begin(IgnoredOsc),
                        "0" | "2" if ch != ';' => self.begin(IgnoredOsc),
                        _ => self.push(ch, MAX_TITLE_CHARS * 4 + 2),
                    }
                }
            }
            IgnoredOsc => {
                if matches!(ch, '\x07' | '\u{9c}') {
                    self.begin(Text);
                }
            }
            // DCS, SOS, PM and APC have no supported callbacks. Consume them
            // without collecting their bodies or exposing them to the screen.
            IgnoredString => {
                if ch == '\u{9c}' {
                    self.begin(Text);
                }
            }
            Escape if ch == ']' => self.begin(Osc),
            Escape if ch == '\\' => self.begin(Text),
            Escape if matches!(ch, 'P' | 'X' | '^' | '_') => self.begin(IgnoredString),
            Escape if ch == '[' => {
                self.control = Csi;
                self.pending.push(ch);
            }
            Escape | Intermediate | Csi => {
                if ch.is_ascii_control() {
                    parser.process(&[ch as u8]);
                    return;
                }
                if !ch.is_ascii() {
                    self.begin(Text);
                    return;
                }
                self.push(ch, MAX_CONTROL_BYTES);
                let first_final = if self.control == Csi { '@' } else { '0' };
                if ch < first_final {
                    if self.control == Escape {
                        self.control = Intermediate;
                    }
                    return;
                }
                // Never stream a partial control into vt100. A resize or
                // scrollback read may insert its own commands between chunks.
                if !self.overflow {
                    self.dispatch(parser, ch);
                }
                self.begin(Text);
            }
            Text | OscEscape => unreachable!(),
        }
    }

    fn dispatch(&mut self, parser: &mut vt100::Parser, final_char: char) {
        let (rows, cols) = parser.screen().size();
        if self.pending == "\x1bc" {
            self.title = Some("Terminal".to_owned());
        }
        // vt100 inserts all requested cells before truncating a row and
        // loops once per inserted line. Larger counts have no visible benefit.
        if self.control == Control::Csi && matches!(final_char, '@' | 'L' | 'T') {
            let params = &self.pending[2..self.pending.len() - 1];
            let count = params.split([';', ':']).next().unwrap_or_default();
            if !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit()) {
                let limit = if final_char == '@' { cols } else { rows };
                if count.parse::<u16>().unwrap_or(u16::MAX) > limit {
                    self.pending = format!("\x1b[{limit}{final_char}");
                }
            }
        }
        parser.process(self.pending.as_bytes());
        // A saved cursor (including DECSET 1049's) can predate a resize.
        let (row, col) = parser.screen().cursor_position();
        if row >= rows {
            parser.process(format!("\x1b[{rows}d").as_bytes());
        }
        if col > cols {
            parser.process(format!("\x1b[{cols}G").as_bytes());
        }
    }
}

const MAX_TITLE_CHARS: usize = 1024;
const MAX_CONTROL_BYTES: usize = 4096;

#[derive(Default, PartialEq, Eq)]
enum Control {
    #[default]
    Text,
    Escape,
    Intermediate,
    Csi,
    Osc,
    IgnoredOsc,
    OscEscape,
    IgnoredString,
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
