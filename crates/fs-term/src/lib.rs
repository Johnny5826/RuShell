//! Terminal emulation and input encoding for FinalShell-compatible sessions.
//!
//! The terminal parser is backed by `vt100` while this crate provides the
//! stable snapshot, selection, scrollback, encoding, and key-input API used by
//! the UI.

use encoding_rs::{BIG5, EUC_JP, EUC_KR, GB18030, GBK, SHIFT_JIS};

mod margin;

/// Character encoding used for terminal input and output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermEncoding {
    Utf8,
    Gbk,
    Gb18030,
    Big5,
    ShiftJis,
    EucJp,
    EucKr,
    Latin1,
}

impl TermEncoding {
    /// Parses the common spelling of a terminal encoding. Unknown names use UTF-8.
    #[must_use]
    pub fn from_name(s: &str) -> Self {
        let normalized: String = s
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| !matches!(c, '-' | '_' | ' '))
            .collect();
        match normalized.as_str() {
            "utf8" => Self::Utf8,
            "gbk" | "gb2312" => Self::Gbk,
            "gb18030" => Self::Gb18030,
            "big5" => Self::Big5,
            "shiftjis" | "sjis" => Self::ShiftJis,
            "eucjp" => Self::EucJp,
            "euckr" => Self::EucKr,
            "iso88591" | "latin1" => Self::Latin1,
            _ => Self::Utf8,
        }
    }

    /// Returns the canonical display name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Gbk => "GBK",
            Self::Gb18030 => "GB18030",
            Self::Big5 => "Big5",
            Self::ShiftJis => "Shift_JIS",
            Self::EucJp => "EUC-JP",
            Self::EucKr => "EUC-KR",
            Self::Latin1 => "ISO-8859-1",
        }
    }

    fn encoding(self) -> Option<&'static encoding_rs::Encoding> {
        match self {
            Self::Utf8 => None,
            Self::Gbk => Some(GBK),
            Self::Gb18030 => Some(GB18030),
            Self::Big5 => Some(BIG5),
            Self::ShiftJis => Some(SHIFT_JIS),
            Self::EucJp => Some(EUC_JP),
            Self::EucKr => Some(EUC_KR),
            Self::Latin1 => None,
        }
    }

    fn decoder(self) -> Option<encoding_rs::Decoder> {
        match self {
            Self::Utf8 => Some(encoding_rs::UTF_8.new_decoder_without_bom_handling()),
            _ => self.encoding().map(|e| e.new_decoder()),
        }
    }
}

/// A cell foreground or background color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellColor {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// A renderable terminal cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellData {
    pub ch: String,
    pub fg: CellColor,
    pub bg: CellColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub dim: bool,
    pub wide: bool,
    pub wide_continuation: bool,
}

impl Default for CellData {
    fn default() -> Self {
        Self {
            ch: String::new(),
            fg: CellColor::Default,
            bg: CellColor::Default,
            bold: false,
            italic: false,
            underline: false,
            inverse: false,
            dim: false,
            wide: false,
            wide_continuation: false,
        }
    }
}

/// Modes relevant to terminal input and rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TermModes {
    pub application_cursor: bool,
    pub bracketed_paste: bool,
    pub alternate_screen: bool,
    pub cursor_visible: bool,
    pub insert_mode: bool,
}

/// A copy of the currently visible terminal state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermSnapshot {
    pub cols: u16,
    pub rows: u16,
    pub cells: Vec<Vec<CellData>>,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub scrollback_offset: usize,
    pub scrollback_len: usize,
    pub alternate_screen: bool,
    pub title: String,
    pub modes: TermModes,
}

/// Signals generated while processing one output chunk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeedOutcome {
    pub bell: bool,
    pub title_changed: bool,
}

/// A key understood by [`Terminal::encode_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    BackTab,
    Escape,
    Backspace,
    Delete,
    Insert,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

/// A key event including modifier state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub key: Key,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// A stateful terminal emulator.
pub struct Terminal {
    parser: vt100::Parser,
    margin: margin::Margin,
    cols: u16,
    rows: u16,
    // The parser may be taller than the real viewport while reading history.
    expanded_rows: u16,
    #[cfg(test)]
    size_changes: usize,
    scrollback_capacity: usize,
    encoding: TermEncoding,
    decoder: Option<encoding_rs::Decoder>,
    title: String,
    view_offset: usize,
}

impl Terminal {
    /// Creates a terminal with at least one row and one column.
    #[must_use]
    pub fn new(cols: u16, rows: u16, scrollback: usize, encoding: TermEncoding) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            parser: vt100::Parser::new(rows, cols, scrollback),
            margin: margin::Margin::default(),
            cols,
            rows,
            expanded_rows: rows,
            #[cfg(test)]
            size_changes: 0,
            scrollback_capacity: scrollback,
            decoder: encoding.decoder(),
            encoding,
            title: "Terminal".to_owned(),
            view_offset: 0,
        }
    }

    /// Processes terminal output bytes and reports bells and title changes.
    /// The live view follows output; a scrolled view stays on the same history.
    pub fn feed(&mut self, bytes: &[u8]) -> FeedOutcome {
        self.restore_live_screen();
        let previous_history = (self.view_offset > 0).then(|| {
            let len = self.history_len();
            // vt100 advances a nonzero read offset on each scroll, even when
            // new rows evict old ones. A one-row marker works at any height
            // and does not change the drawing area used by process().
            self.parser.set_scrollback(1);
            len
        });
        let before_bell = self
            .parser
            .screen()
            .audible_bell_count()
            .saturating_add(self.parser.screen().visual_bell_count());

        // Bound conversion scratch space even for a single very large read.
        // Drain OutputFull, including replacement characters for invalid input.
        let mut text = String::with_capacity(bytes.len().clamp(8, 8192));
        if let Some(decoder) = self.decoder.as_mut() {
            let mut rest = bytes;
            loop {
                text.clear();
                let (status, read, _) = decoder.decode_to_string(rest, &mut text, false);
                self.margin.process(&mut self.parser, &text);
                if status == encoding_rs::CoderResult::InputEmpty {
                    break;
                }
                rest = &rest[read..];
            }
        } else {
            for chunk in bytes.chunks(4096) {
                text.clear();
                text.extend(chunk.iter().copied().map(char::from));
                self.margin.process(&mut self.parser, &text);
            }
        }

        let screen = self.parser.screen();
        let after_bell = screen
            .audible_bell_count()
            .saturating_add(screen.visual_bell_count());
        let title_changed = self.margin.take_title().is_some_and(|title| {
            let changed = self.title != title;
            self.title = title;
            changed
        });
        if let Some(previous) = previous_history {
            let scrolled = self.parser.screen().scrollback().saturating_sub(1);
            self.parser.set_scrollback(0);
            let current = self.history_len();
            let added = current.saturating_sub(previous).max(scrolled);
            self.view_offset = self.view_offset.saturating_add(added).min(current);
        }
        FeedOutcome {
            bell: after_bell > before_bell,
            title_changed,
        }
    }

    /// Resizes the terminal. Zero dimensions are normalized to one.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        self.restore_live_screen();
        if cols < self.cols {
            self.margin
                .clip_wide(&mut self.parser, rows.min(self.rows), cols);
        }
        if (self.rows, self.cols) != (rows, cols) {
            self.set_parser_size(rows, cols);
        }
        self.cols = cols;
        self.rows = rows;
        self.view_offset = self.view_offset.min(self.history_len());
    }

    #[must_use]
    pub const fn cols(&self) -> u16 {
        self.cols
    }

    #[must_use]
    pub const fn rows(&self) -> u16 {
        self.rows
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Takes a snapshot of the viewport, including its current scroll position.
    pub fn snapshot(&mut self) -> TermSnapshot {
        let history_len = self.history_len();
        self.view_offset = self.view_offset.min(history_len);
        if self.view_offset == 0 {
            self.restore_live_screen();
        } else {
            self.ensure_history_rows(self.view_offset, history_len);
        }
        let cells = self.snapshot_cells();
        let screen = self.parser.screen();
        let cursor = screen.cursor_position();
        let modes = TermModes {
            application_cursor: screen.application_cursor(),
            bracketed_paste: screen.bracketed_paste(),
            alternate_screen: screen.alternate_screen(),
            cursor_visible: !screen.hide_cursor(),
            insert_mode: false,
        };
        TermSnapshot {
            cols: self.cols,
            rows: self.rows,
            cells,
            cursor,
            cursor_visible: modes.cursor_visible,
            scrollback_offset: self.view_offset,
            scrollback_len: history_len,
            alternate_screen: modes.alternate_screen,
            title: self.title.clone(),
            modes,
        }
    }

    /// Scrolls up (positive) or down (negative) through the history.
    pub fn scroll_lines(&mut self, delta: isize) {
        if self.parser.screen().alternate_screen() {
            return;
        }
        let history_len = self.history_len();
        if delta >= 0 {
            self.view_offset = self
                .view_offset
                .saturating_add(delta.unsigned_abs())
                .min(history_len);
        } else {
            self.view_offset = self.view_offset.saturating_sub(delta.unsigned_abs());
        }
        if self.view_offset == 0 {
            self.restore_live_screen();
        }
    }

    /// Returns the viewport to the live bottom of the terminal.
    pub fn scroll_to_bottom(&mut self) {
        self.view_offset = 0;
        self.restore_live_screen();
    }

    #[must_use]
    pub fn scrollback_offset(&self) -> usize {
        self.view_offset
    }

    /// Returns the number of rows retained in the parser's scrollback.
    pub fn scrollback_len(&mut self) -> usize {
        self.history_len()
    }

    /// Extracts a selection from the current viewport. The end coordinate is exclusive.
    pub fn text_range(&mut self, start: (u16, u16), end: (u16, u16)) -> String {
        let snapshot = self.snapshot();
        let (mut sr, mut sc) = clamp_position(start, snapshot.rows, snapshot.cols);
        let (mut er, mut ec) = clamp_position(end, snapshot.rows, snapshot.cols);
        if (sr, sc) > (er, ec) {
            std::mem::swap(&mut sr, &mut er);
            std::mem::swap(&mut sc, &mut ec);
        }
        if (sr, sc) == (er, ec) {
            return String::new();
        }

        let mut lines = Vec::new();
        for row in sr..=er {
            let first = if row == sr { sc } else { 0 };
            let last = if row == er { ec } else { snapshot.cols };
            if last <= first {
                if row != er {
                    lines.push(String::new());
                }
                continue;
            }
            lines.push(cells_to_text(
                &snapshot.cells[usize::from(row)][usize::from(first)..usize::from(last)],
            ));
        }
        lines.join("\n")
    }

    /// Returns retained history followed by the current screen, capped by the
    /// requested number of historical rows.
    pub fn contents(&mut self, max_scrollback: usize) -> String {
        let history_len = self.history_len();
        let history_to_take = max_scrollback.min(history_len);
        let saved_rows = self.expanded_rows;
        let saved_offset = self.parser.screen().scrollback();
        let mut text = String::new();
        if history_to_take > 0 {
            self.ensure_history_rows(history_to_take, history_len);
            self.parser.set_scrollback(history_to_take);
            self.append_rows(&mut text, history_to_take);
        }
        // Read the live rows separately so history + viewport may exceed u16::MAX.
        self.set_history_height(saved_rows);
        self.append_rows(&mut text, usize::from(self.rows));
        self.parser.set_scrollback(saved_offset);
        text.truncate(text.trim_end_matches('\n').len());
        text
    }

    /// Resets the parser, title, decoder, and scrollback.
    pub fn reset(&mut self) {
        self.parser = vt100::Parser::new(self.rows, self.cols, self.scrollback_capacity);
        self.margin = margin::Margin::default();
        self.expanded_rows = self.rows;
        self.decoder = self.encoding.decoder();
        self.title = "Terminal".to_owned();
        self.view_offset = 0;
    }

    /// Encodes a key event according to the xterm-256color conventions.
    #[must_use]
    pub fn encode_key(&self, input: &KeyInput) -> Vec<u8> {
        let mut result = match &input.key {
            Key::Char(c) => {
                if input.ctrl {
                    ctrl_byte(*c)
                        .map(|byte| vec![byte])
                        .unwrap_or_else(|| self.encode_text(&c.to_string()))
                } else {
                    self.encode_text(&c.to_string())
                }
            }
            Key::Enter => b"\r".to_vec(),
            Key::Tab => b"\t".to_vec(),
            Key::BackTab => b"\x1b[Z".to_vec(),
            Key::Escape => b"\x1b".to_vec(),
            Key::Backspace => vec![if input.ctrl { 0x08 } else { 0x7f }],
            Key::Delete => b"\x1b[3~".to_vec(),
            Key::Insert => b"\x1b[2~".to_vec(),
            Key::PageUp => b"\x1b[5~".to_vec(),
            Key::PageDown => b"\x1b[6~".to_vec(),
            Key::Up => cursor_sequence(self.application_cursor(), 'A'),
            Key::Down => cursor_sequence(self.application_cursor(), 'B'),
            Key::Right => cursor_sequence(self.application_cursor(), 'C'),
            Key::Left => cursor_sequence(self.application_cursor(), 'D'),
            Key::Home => cursor_sequence(self.application_cursor(), 'H'),
            Key::End => cursor_sequence(self.application_cursor(), 'F'),
            Key::F(n) => function_key(*n),
        };
        if input.alt {
            let mut prefixed = Vec::with_capacity(result.len() + 1);
            prefixed.push(0x1b);
            prefixed.extend(result);
            result = prefixed;
        }
        result
    }

    /// Encodes pasted text, normalizing line endings and honoring bracketed paste.
    #[must_use]
    pub fn encode_paste(&self, text: &str) -> Vec<u8> {
        let mut normalized = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\r' {
                normalized.push('\r');
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            } else if c == '\n' {
                normalized.push('\r');
            } else {
                normalized.push(c);
            }
        }
        let mut result = Vec::new();
        if self.parser.screen().bracketed_paste() {
            result.extend_from_slice(b"\x1b[200~");
        }
        result.extend(self.encode_text(&normalized));
        if self.parser.screen().bracketed_paste() {
            result.extend_from_slice(b"\x1b[201~");
        }
        result
    }

    /// Encodes text in the terminal's configured character encoding.
    #[must_use]
    pub fn encode_text(&self, text: &str) -> Vec<u8> {
        if self.encoding == TermEncoding::Latin1 {
            return text
                .chars()
                .map(|character| u32::from(character).try_into().unwrap_or(b'?'))
                .collect();
        }
        match self.encoding.encoding() {
            None => text.as_bytes().to_vec(),
            Some(encoding) => {
                let (encoded, _, had_errors) = encoding.encode(text);
                if !had_errors {
                    encoded.into_owned()
                } else {
                    let mut output = Vec::with_capacity(text.len());
                    for character in text.chars() {
                        let character = character.to_string();
                        let (encoded, _, had_errors) = encoding.encode(&character);
                        if had_errors {
                            output.push(b'?');
                        } else {
                            output.extend_from_slice(encoded.as_ref());
                        }
                    }
                    output
                }
            }
        }
    }

    fn application_cursor(&self) -> bool {
        self.parser.screen().application_cursor()
    }

    fn history_len(&mut self) -> usize {
        if self.parser.screen().alternate_screen() {
            return 0;
        }
        let old_offset = self.parser.screen().scrollback();
        self.parser.set_scrollback(usize::MAX);
        let length = self.parser.screen().scrollback();
        self.parser.set_scrollback(old_offset.min(length));
        // vt100 accepts a usize offset, but its temporary row count is u16.
        // Expose at most u16::MAX history rows so deep scrollback cannot be
        // silently mapped to a different viewport.
        length.min(usize::from(u16::MAX))
    }

    fn restore_live_screen(&mut self) {
        self.set_history_height(self.rows);
    }

    // Always clear scrollback before shrinking below a previously visible offset.
    fn set_history_height(&mut self, rows: u16) {
        self.parser.set_scrollback(0);
        if self.expanded_rows != rows {
            let wrap = self.margin.wrap_state(self.parser.screen());
            self.set_parser_size(rows, self.cols);
            if let Some(state) = wrap {
                self.parser.process(&state);
            }
        }
    }

    fn set_parser_size(&mut self, rows: u16, cols: u16) {
        self.parser.set_size(rows, cols);
        self.expanded_rows = rows;
        #[cfg(test)]
        {
            self.size_changes += 1;
        }
    }

    // vt100's visible_rows subtracts the offset from its grid height. Keep the
    // enlarged grid until we return to the live screen or process output.
    fn ensure_history_rows(&mut self, offset: usize, history_len: usize) {
        debug_assert!(offset <= history_len && history_len <= usize::from(u16::MAX));
        if offset > usize::from(self.expanded_rows) {
            let rows = offset.next_multiple_of(64).min(history_len);
            self.set_history_height(rows as u16);
        }
    }

    fn snapshot_cells(&mut self) -> Vec<Vec<CellData>> {
        let history_rows = self.view_offset.min(usize::from(self.rows));
        let mut result = Vec::with_capacity(usize::from(self.rows));
        // vt100 only exposes styled cells individually. Position each history
        // row at index zero so cell() never walks earlier rows for every column.
        for row in 0..history_rows {
            self.parser.set_scrollback(self.view_offset - row);
            result.push(self.read_row(0));
        }
        if history_rows < usize::from(self.rows) {
            self.parser.set_scrollback(0);
            for row in 0..self.rows - history_rows as u16 {
                result.push(self.read_row(row));
            }
        }
        self.parser.set_scrollback(self.view_offset);
        result
    }

    fn read_row(&self, row: u16) -> Vec<CellData> {
        let screen = self.parser.screen();
        (0..self.cols)
            .map(|col| {
                screen
                    .cell(row, col)
                    .map_or_else(CellData::default, cell_data)
            })
            .collect()
    }

    fn append_rows(&self, text: &mut String, count: usize) {
        for row in self.parser.screen().rows(0, self.cols).take(count) {
            text.push_str(row.trim_end_matches(' '));
            text.push('\n');
        }
    }
}

fn clamp_position(pos: (u16, u16), rows: u16, cols: u16) -> (u16, u16) {
    (pos.0.min(rows.saturating_sub(1)), pos.1.min(cols))
}

fn cell_data(cell: &vt100::Cell) -> CellData {
    CellData {
        ch: if !cell.has_contents() || cell.is_wide_continuation() {
            String::new()
        } else {
            cell.contents()
        },
        fg: map_color(cell.fgcolor()),
        bg: map_color(cell.bgcolor()),
        bold: cell.bold(),
        italic: cell.italic(),
        underline: cell.underline(),
        inverse: cell.inverse(),
        dim: false,
        wide: cell.is_wide(),
        wide_continuation: cell.is_wide_continuation(),
    }
}

fn map_color(color: vt100::Color) -> CellColor {
    match color {
        vt100::Color::Default => CellColor::Default,
        vt100::Color::Idx(index) => CellColor::Indexed(index),
        vt100::Color::Rgb(red, green, blue) => CellColor::Rgb(red, green, blue),
    }
}

fn cells_to_text(cells: &[CellData]) -> String {
    let mut text = String::new();
    for cell in cells {
        if cell.wide_continuation {
            continue;
        }
        if cell.ch.is_empty() {
            text.push(' ');
        } else {
            text.push_str(&cell.ch);
        }
    }
    text.trim_end_matches(' ').to_owned()
}

fn ctrl_byte(c: char) -> Option<u8> {
    match c {
        'a'..='z' | 'A'..='Z' => Some(c.to_ascii_uppercase() as u8 & 0x1f),
        '@' => Some(0x00),
        ' ' => Some(0x00),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' => Some(0x1f),
        '?' => Some(0x7f),
        _ => None,
    }
}

fn cursor_sequence(application: bool, final_byte: char) -> Vec<u8> {
    if application {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[{final_byte}").into_bytes()
    }
}

fn function_key(number: u8) -> Vec<u8> {
    match number {
        1 => b"\x1bOP".to_vec(),
        2 => b"\x1bOQ".to_vec(),
        3 => b"\x1bOR".to_vec(),
        4 => b"\x1bOS".to_vec(),
        5 => b"\x1b[15~".to_vec(),
        6 => b"\x1b[17~".to_vec(),
        7 => b"\x1b[18~".to_vec(),
        8 => b"\x1b[19~".to_vec(),
        9 => b"\x1b[20~".to_vec(),
        10 => b"\x1b[21~".to_vec(),
        11 => b"\x1b[23~".to_vec(),
        12 => b"\x1b[24~".to_vec(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> KeyInput {
        KeyInput {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    fn numbered_terminal(cols: u16, rows: u16, history: usize, lines: usize) -> Terminal {
        let mut terminal = Terminal::new(cols, rows, history, TermEncoding::Utf8);
        for i in 0..lines {
            if i > 0 {
                terminal.feed(b"\r\n");
            }
            terminal.feed(format!("line{i}").as_bytes());
        }
        terminal
    }

    #[test]
    fn encoding_names_and_roundtrip() {
        assert_eq!(TermEncoding::from_name("UTF-8"), TermEncoding::Utf8);
        assert_eq!(TermEncoding::from_name("gb2312"), TermEncoding::Gbk);
        assert_eq!(TermEncoding::from_name("shift_jis"), TermEncoding::ShiftJis);
        assert_eq!(TermEncoding::from_name("unknown"), TermEncoding::Utf8);
        assert_eq!(TermEncoding::Gb18030.as_str(), "GB18030");
    }

    #[test]
    fn text_colors_and_modes() {
        let mut terminal = Terminal::new(20, 4, 20, TermEncoding::Utf8);
        terminal.feed(b"abc\x1b[1;7;38;5;42;48;2;1;2;3mX\x1b[0m");
        let snapshot = terminal.snapshot();
        assert_eq!(snapshot.cells[0][0].ch, "a");
        let x = &snapshot.cells[0][3];
        assert_eq!(x.fg, CellColor::Indexed(42));
        assert_eq!(x.bg, CellColor::Rgb(1, 2, 3));
        assert!(x.bold && x.inverse);
    }

    #[test]
    fn osc_bell_and_utf8_split() {
        let mut terminal = Terminal::new(20, 3, 20, TermEncoding::Utf8);
        let first = "你".as_bytes();
        assert!(!terminal.feed(&first[..1]).bell);
        terminal.feed(&first[1..]);
        assert_eq!(terminal.snapshot().cells[0][0].ch, "你");
        let out = terminal.feed(b"\x1b]0;Demo\x07\x07");
        assert!(out.bell && out.title_changed);
        assert_eq!(terminal.title(), "Demo");
    }

    #[test]
    fn osc_titles_are_truncated_on_scalar_boundaries_and_reset() {
        let mut term = Terminal::new(20, 3, 50, TermEncoding::Utf8);
        for (op, symbol, end) in [
            ("0", "a", "\x07"),
            ("2", "界", "\x1b\\"),
            ("2", "🦀", "\x07"),
        ] {
            let data = format!("\x1b]{op};{}{end}", symbol.repeat(9000));
            for chunk in data.as_bytes().chunks(17) {
                term.feed(chunk);
            }
            assert_eq!(term.title(), symbol.repeat(1024));
            assert!(term.title().len() <= 4096);
            assert_eq!(term.snapshot().title, term.title());
            assert!(!term.feed(data.as_bytes()).title_changed);
        }
        term.feed(b"\x1b]2;a;b\x1b");
        assert_eq!(term.title().chars().count(), 1024);
        assert!(term.feed(b"\\").title_changed);
        assert_eq!(term.title(), "a;b");
        term.feed(b"\x1b]2;cancelled\x18");
        assert_eq!(term.title(), "a;b");
        term.feed(b"\x1bc");
        assert_eq!(term.title(), "Terminal");
    }

    #[test]
    fn osc_52_and_other_unsupported_strings_have_no_side_effects() {
        let mut term = Terminal::new(20, 3, 50, TermEncoding::Utf8);
        term.feed(b"\x1b]0;kept\x07left");
        for bytes in [
            b"\x1b]52;c;dGVzdA==\x07".as_slice(),
            b"\x1b]52;c;?\x1b\\",
            b"\x1b]8;;https://example.invalid\x07",
            b"\x1bPqpayload\x1b\\",
            b"\x1b_hidden\x1b\\",
        ] {
            for &byte in bytes {
                assert_eq!(term.feed(&[byte]), FeedOutcome::default());
            }
        }
        term.feed(b"right");
        assert_eq!(term.title(), "kept");
        assert_eq!(term.contents(usize::MAX), "leftright");
    }

    #[test]
    fn overlong_unfinished_strings_do_not_grow_or_break_resize_and_history() {
        for (prefix, byte, suffix) in [
            ("\x1b]52;c;", b'A', "\x07"),
            ("\x1bPq", b'x', "\x1b\\"),
            ("\x1b[", b'9', "@"),
            ("\x1b[", b';', "m"),
            ("\x1b]", b'0', "\x1b\\"),
        ] {
            let mut term = numbered_terminal(12, 3, 30, 42);
            term.feed(prefix.as_bytes());
            let block = vec![byte; 8192];
            for _ in 0..128 {
                term.feed(&block);
                assert!(term.margin.pending_bytes() <= 4098);
            }
            term.scroll_lines(isize::MAX);
            assert_eq!(term.snapshot().scrollback_len, 30);
            term.resize(9, 2);
            term.scroll_to_bottom();
            assert_eq!(term.title(), "Terminal");
            term.feed(suffix.as_bytes());
            assert_eq!(term.margin.pending_bytes(), 0);
            term.feed(b"\r\nrecovered");
            assert!(term.contents(usize::MAX).ends_with("recovered"));
        }
    }

    #[test]
    fn huge_counts_and_bell_flood_still_allow_following_output() {
        let mut term = Terminal::new(12, 2, 8, TermEncoding::Utf8);
        let bells = vec![7; 256 * 1024];
        let outcome = term.feed(&bells);
        assert!(outcome.bell && !outcome.title_changed);
        assert!(!term.feed(b"\x1b[999999999@\x1b[65535L\x1b[65535T").bell);
        term.feed(b"\x1b[1;1Hok");
        assert_eq!(term.contents(0), "ok");
        assert_eq!(term.scrollback_len(), 0);
    }

    #[test]
    fn malformed_utf8_and_gbk_are_incremental_and_do_not_swallow_controls() {
        for encoding in [TermEncoding::Utf8, TermEncoding::Gbk] {
            let mut term = Terminal::new(14, 3, 12, encoding);
            let mut data = [0xff, 0xc0, 0x81, 0x30, 0xe0, 0x80, 0xfe, 0x7f].repeat(8192);
            data.extend_from_slice(b"\xe2\x1b]2;after\x07\r\nok");
            term.feed(&data);
            assert_eq!(term.title(), "after");
            assert!(term.contents(usize::MAX).ends_with("ok"));
            let mut split = Terminal::new(14, 3, 12, encoding);
            for part in data.chunks(7) {
                split.feed(part);
            }
            assert_eq!(term.snapshot(), split.snapshot());
            assert_eq!(term.contents(12), split.contents(12));
            assert_eq!(term.scrollback_len(), 12);
        }
    }

    #[test]
    fn five_thousand_history_rows_survive_extreme_offsets_and_exports() {
        let mut term = numbered_terminal(10, 3, 5000, 6103);
        term.scroll_lines(isize::MAX);
        term.scroll_lines(isize::MAX);
        let top = term.snapshot();
        assert_eq!((top.scrollback_offset, top.scrollback_len), (5000, 5000));
        assert_eq!(cells_to_text(&top.cells[0]), "line1100");
        let all = term.contents(usize::MAX);
        assert_eq!(all.lines().count(), 5003);
        assert!(all.starts_with("line1100\n"));
        assert!(all.ends_with("line6102"));
        assert_eq!(term.snapshot(), top);
        term.scroll_lines(isize::MIN);
        assert_eq!(term.snapshot().scrollback_offset, 0);
        assert_eq!(term.contents(0), "line6100\nline6101\nline6102");
    }

    #[test]
    fn gbk_decode_and_encode() {
        let mut terminal = Terminal::new(20, 2, 20, TermEncoding::Gbk);
        let encoded = GBK.encode("你好").0;
        terminal.feed(&encoded[..1]);
        terminal.feed(&encoded[1..]);
        assert_eq!(terminal.snapshot().cells[0][0].ch, "你");
        assert_eq!(terminal.encode_text("你好"), encoded.as_ref());
    }

    #[test]
    fn wide_cells_and_range() {
        let mut terminal = Terminal::new(10, 2, 20, TermEncoding::Utf8);
        terminal.feed("你好".as_bytes());
        let snapshot = terminal.snapshot();
        assert!(snapshot.cells[0][0].wide);
        assert!(snapshot.cells[0][1].wide_continuation);
        assert_eq!(terminal.text_range((0, 0), (0, 4)), "你好");
    }

    #[test]
    fn keys_and_paste() {
        let terminal = Terminal::new(10, 2, 20, TermEncoding::Utf8);
        let mut ctrl_c = key(Key::Char('c'));
        ctrl_c.ctrl = true;
        assert_eq!(terminal.encode_key(&ctrl_c), vec![3]);
        let mut alt_x = key(Key::Char('x'));
        alt_x.alt = true;
        assert_eq!(terminal.encode_key(&alt_x), b"\x1bx");
        assert_eq!(terminal.encode_key(&key(Key::F(1))), b"\x1bOP");
        assert_eq!(terminal.encode_key(&key(Key::Delete)), b"\x1b[3~");
        assert_eq!(terminal.encode_paste("a\r\nb\nc"), b"a\rb\rc");
    }

    #[test]
    fn modes_scrollback_and_contents() {
        let mut terminal = Terminal::new(20, 3, 200, TermEncoding::Utf8);
        terminal.feed(b"\x1b[?2004h");
        assert!(terminal.snapshot().modes.bracketed_paste);
        for i in 0..100 {
            terminal.feed(format!("line{i}\r\n").as_bytes());
        }
        assert!(terminal.scrollback_len() >= 90);
        terminal.scroll_lines(10);
        assert_eq!(terminal.scrollback_offset(), 10);
        assert!(terminal.contents(10).contains("line99"));
        terminal.scroll_to_bottom();
        assert_eq!(terminal.scrollback_offset(), 0);
    }

    #[test]
    fn deep_history_view_and_reset() {
        let mut terminal = Terminal::new(30, 5, 500, TermEncoding::Utf8);
        for i in 0..200 {
            terminal.feed(format!("row{i}\r\n").as_bytes());
        }
        let history = terminal.scrollback_len();
        assert!(history >= 190);
        terminal.scroll_lines(100);
        let snapshot = terminal.snapshot();
        assert_eq!(snapshot.scrollback_offset, 100);
        assert_eq!(cells_to_text(&snapshot.cells[0]), "row96");
        terminal.scroll_to_bottom();
        assert_eq!(terminal.scrollback_offset(), 0);
        terminal.reset();
        assert_eq!(terminal.scrollback_len(), 0);
        assert_eq!(terminal.title(), "Terminal");
    }

    #[test]
    fn repeated_deep_snapshots_reuse_the_expansion_until_bottom() {
        let mut terminal = numbered_terminal(120, 30, 5000, 600);
        terminal.scroll_lines(400);
        for _ in 0..3 {
            let snapshot = terminal.snapshot();
            assert_eq!(cells_to_text(&snapshot.cells[0]), "line170");
            assert_eq!(snapshot.cells.len(), 30);
            assert_eq!(terminal.scrollback_len(), 570);
            assert_eq!(terminal.parser.screen().scrollback(), 400);
            assert_eq!(terminal.size_changes, 1);
        }
        terminal.scroll_lines(-390);
        let shallow = terminal.snapshot();
        assert_eq!(cells_to_text(&shallow.cells[0]), "line560");
        assert_eq!(cells_to_text(&shallow.cells[29]), "line589");
        assert_eq!(terminal.size_changes, 1);

        terminal.scroll_to_bottom();
        let live = terminal.snapshot();
        assert_eq!(live.scrollback_offset, 0);
        assert_eq!(terminal.parser.screen().size(), (30, 120));
        assert_eq!(terminal.size_changes, 2);
        terminal.feed(b"\r\nlatest");
        let live = terminal.snapshot();
        assert_eq!(cells_to_text(&live.cells[28]), "line599");
        assert_eq!(cells_to_text(&live.cells[29]), "latest");
        assert_eq!(live.scrollback_offset, 0);
        assert_eq!(terminal.size_changes, 2);
    }

    #[test]
    fn new_output_keeps_the_scrolled_view_and_updates_the_live_bottom() {
        let mut terminal = numbered_terminal(20, 5, 500, 300);
        terminal.scroll_lines(50);
        let before = terminal.snapshot();
        assert_eq!(cells_to_text(&before.cells[0]), "line245");
        terminal.feed(b"\r\nnew output");
        assert_eq!(terminal.parser.screen().size(), (5, 20));
        assert_eq!(terminal.parser.screen().scrollback(), 0);
        let after = terminal.snapshot();
        assert_eq!(after.scrollback_offset, 51);
        assert_eq!(after.scrollback_len, before.scrollback_len + 1);
        assert_eq!(after.cells, before.cells);

        terminal.scroll_to_bottom();
        let bottom = terminal.snapshot();
        assert_eq!(bottom.scrollback_offset, 0);
        assert_eq!(cells_to_text(&bottom.cells[4]), "new output");
    }

    #[test]
    fn a_full_history_keeps_the_view_until_its_lines_are_evicted() {
        let mut terminal = numbered_terminal(12, 3, 5000, 5002);
        terminal.scroll_lines(50);
        let before = terminal.snapshot();
        assert_eq!(before.scrollback_len, 4999);
        terminal.feed(b"\r\none\r\ntwo\r\nthree");
        let full = terminal.snapshot();
        assert_eq!(full.scrollback_len, 5000);
        assert_eq!(full.scrollback_offset, 53);
        assert_eq!(full.cells, before.cells);
        terminal.feed(b"\r\nfour");
        assert_eq!(terminal.snapshot().cells, before.cells);
        assert_eq!(terminal.scrollback_offset(), 54);
        terminal.scroll_lines(isize::MAX);
        terminal.feed(b"\r\nfive");
        let oldest = terminal.snapshot();
        assert_eq!(oldest.scrollback_offset, 5000);
        assert_eq!(cells_to_text(&oldest.cells[0]), "line4");
    }

    #[test]
    fn alternate_screen_never_expands_or_exposes_main_history() {
        let mut terminal = numbered_terminal(20, 4, 500, 100);
        terminal.scroll_lines(50);
        let main = terminal.snapshot();
        terminal.feed(b"\x1b[?1049h\x1b[Halternate");
        let changes = terminal.size_changes;
        terminal.scroll_lines(isize::MAX);
        let alt = terminal.snapshot();
        assert!(alt.alternate_screen);
        assert_eq!((alt.scrollback_offset, alt.scrollback_len), (0, 0));
        assert_eq!(cells_to_text(&alt.cells[0]), "alternate");
        assert_eq!(terminal.contents(500), "alternate");
        assert_eq!(terminal.parser.screen().size(), (4, 20));
        assert_eq!(terminal.size_changes, changes);

        terminal.feed(b"\x1b[?1049l");
        assert!(!terminal.snapshot().alternate_screen);
        assert_eq!(terminal.scrollback_offset(), 0);
        terminal.scroll_lines(50);
        assert_eq!(terminal.snapshot(), main);
    }

    #[test]
    fn contents_reads_all_history_once_and_preserves_the_view() {
        let mut terminal = numbered_terminal(120, 30, 5000, 5030);
        let expected = (0..5030)
            .map(|i| format!("line{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(terminal.contents(usize::MAX), expected);
        assert_eq!(terminal.size_changes, 2);
        assert_eq!(terminal.parser.screen().size(), (30, 120));
        terminal.scroll_lines(400);
        let before = terminal.snapshot();
        let changes = terminal.size_changes;
        assert_eq!(terminal.contents(5000), expected);
        assert!(terminal.size_changes <= changes + 2);
        assert_eq!(terminal.parser.screen().scrollback(), 400);
        assert!(terminal
            .contents(2)
            .starts_with("line4998\nline4999\nline5000\n"));
        assert!(terminal.contents(0).starts_with("line5000\n"));
        assert_eq!(terminal.snapshot(), before);
    }

    #[test]
    fn deep_selection_resize_and_split_utf8_preserve_text_and_attributes() {
        let mut terminal = Terminal::new(10, 2, 100, TermEncoding::Utf8);
        terminal.feed("\x1b[31m你a\x1b[0m  \r\n  b\r\n\r\nend\r\nlive".as_bytes());
        terminal.scroll_lines(3);
        assert_eq!(terminal.text_range((0, 0), (1, 3)), "你a\n  b");
        assert_eq!(terminal.snapshot().cells[0][0].fg, CellColor::Indexed(1));
        assert_eq!(terminal.contents(3), "你a\n  b\n\nend\nlive");
        terminal.resize(14, 1);
        assert_eq!(terminal.expanded_rows, 1);
        assert_eq!(terminal.parser.screen().size(), (1, 14));
        let resized = terminal.snapshot();
        assert_eq!(resized.cells[0].len(), 14);
        assert_eq!(cells_to_text(&resized.cells[0]), "你a");
        assert!(resized.cells[0][1].wide_continuation);
        terminal.resize(4, 2);
        assert_eq!(terminal.expanded_rows, 2);
        assert_eq!(terminal.text_range((1, 4), (0, 0)), "你a\n  b");

        terminal.feed(b"\r\n");
        for byte in "汉字".as_bytes() {
            terminal.feed(&[*byte]);
            assert_eq!(cells_to_text(&terminal.snapshot().cells[0]), "你a");
        }
        terminal.scroll_lines(isize::MIN);
        assert_eq!(cells_to_text(&terminal.snapshot().cells[1]), "汉字");
    }

    #[test]
    fn deep_reads_do_not_cancel_a_pending_wrap_at_the_right_margin() {
        let mut terminal = Terminal::new(4, 2, 50, TermEncoding::Utf8);
        terminal.feed(b"a\r\nb\r\nc\r\nd\r\n\x1b[31mabcd\x1b[0m");
        terminal.scroll_lines(3);
        let first = terminal.snapshot();
        assert_eq!(first.cursor, (1, 4));
        assert_eq!(terminal.contents(50), "a\nb\nc\nd\nabcd");
        terminal.feed(b"e");
        assert_eq!(terminal.snapshot().cells, first.cells);
        terminal.scroll_to_bottom();
        let end = terminal.snapshot();
        assert_eq!(cells_to_text(&end.cells[0]), "abcd");
        assert_eq!(end.cells[0][3].fg, CellColor::Indexed(1));
        assert_eq!(cells_to_text(&end.cells[1]), "e");
        assert_eq!(end.cells[1][0].fg, CellColor::Default);
    }

    #[test]
    fn resizing_across_a_wide_glyph_allows_overwriting_the_new_margin() {
        let mut terminal = Terminal::new(6, 2, 30, TermEncoding::Utf8);
        terminal.feed("a\r\nb\r\nc\r\nd\r\nab你".as_bytes());
        terminal.scroll_lines(3);
        let _ = terminal.snapshot();
        terminal.resize(3, 2);
        terminal.feed(b"z");
        terminal.scroll_to_bottom();
        assert_eq!(cells_to_text(&terminal.snapshot().cells[1]), "abz");
    }

    #[test]
    fn shrinking_in_the_alternate_screen_clips_both_grids_and_saved_cursor() {
        let mut terminal = Terminal::new(6, 3, 30, TermEncoding::Utf8);
        terminal.feed("a\r\nb\r\nc\r\nd\r\nab你\r\nbottom".as_bytes());
        terminal.feed(b"\x1b[?1049h\x1b[Halt");
        terminal.resize(3, 2);
        let alt = terminal.snapshot();
        assert!(alt.alternate_screen);
        assert_eq!(cells_to_text(&alt.cells[0]), "alt");
        assert_eq!(alt.scrollback_len, 0);
        terminal.feed(b"\x1b[?1049lZ");
        let main = terminal.snapshot();
        assert!(!main.alternate_screen);
        assert_eq!(main.scrollback_len, 3);
        assert_eq!(cells_to_text(&main.cells[1]), "abZ");
    }

    #[test]
    fn history_reads_preserve_origin_combining_marks_and_split_cursor_sequences() {
        let mut terminal = numbered_terminal(8, 4, 50, 16);
        terminal.feed("\x1b[2;4r\x1b[?6h\x1b[1;1Habcd中文".as_bytes());
        let before = terminal.snapshot();
        assert_eq!(before.cursor, (1, 8));
        terminal.scroll_lines(8);
        let _ = terminal.snapshot();
        terminal.scroll_to_bottom();
        assert_eq!(terminal.snapshot(), before);

        terminal.feed(b"\r12345678");
        for byte in "\u{301}\x1b[2D!".as_bytes() {
            terminal.scroll_lines(8);
            let _ = terminal.snapshot();
            terminal.feed(&[*byte]);
            terminal.scroll_to_bottom();
        }
        assert_eq!(
            cells_to_text(&terminal.snapshot().cells[1]),
            "123456!8\u{301}"
        );
    }

    #[test]
    fn single_row_wraps_text_without_splitting_utf8_or_control_sequences() {
        let mut terminal = Terminal::new(4, 1, 50, TermEncoding::Utf8);
        for byte in "abcd\x1b[31mefg你\x1b[0m好".as_bytes() {
            terminal.feed(&[*byte]);
        }
        assert_eq!(terminal.contents(50), "abcd\nefg\n你好");
        terminal.scroll_lines(2);
        assert_eq!(terminal.text_range((0, 0), (0, 4)), "abcd");
        terminal.feed(b"z");
        assert_eq!(terminal.text_range((0, 0), (0, 4)), "abcd");
        terminal.scroll_to_bottom();
        assert_eq!(terminal.contents(50), "abcd\nefg\n你好\nz");
        terminal.resize(1, 1);
        terminal.feed("\r\n你".as_bytes());
        assert_eq!(terminal.text_range((0, 0), (0, 1)), "\u{fffd}");
    }

    #[test]
    fn history_limits_and_extreme_heights_do_not_wrap() {
        let limit = usize::from(u16::MAX);
        let mut terminal = Terminal::new(2, 1, limit + 1, TermEncoding::Utf8);
        terminal.feed(b"a\r\nb\r\n");
        terminal.feed(&b"x\r\n".repeat(limit - 1));
        terminal.scroll_lines(isize::MAX);
        let snapshot = terminal.snapshot();
        assert_eq!(
            (snapshot.scrollback_offset, snapshot.scrollback_len),
            (limit, limit)
        );
        assert_eq!(cells_to_text(&snapshot.cells[0]), "b");
        assert_eq!(terminal.expanded_rows, u16::MAX);
        assert_eq!(terminal.scrollback_len(), limit);
        assert_eq!(terminal.parser.screen().scrollback(), limit);
        terminal.scroll_lines(isize::MIN);
        assert_eq!(terminal.snapshot().scrollback_offset, 0);
        assert_eq!(terminal.expanded_rows, 1);
        terminal.resize(2, u16::MAX);
        terminal.scroll_lines(isize::MAX);
        let tall = terminal.snapshot();
        assert_eq!(tall.cells.len(), limit);
        assert_eq!(cells_to_text(&tall.cells[limit - 1]), "x");
    }

    #[test]
    fn clearing_or_resetting_an_expanded_screen_discards_stale_offsets() {
        let mut terminal = numbered_terminal(10, 2, 50, 40);
        terminal.scroll_lines(10);
        assert_eq!(terminal.snapshot().scrollback_offset, 10);
        terminal.feed(b"\x1bcreset");
        let cleared = terminal.snapshot();
        assert_eq!((cleared.scrollback_offset, cleared.scrollback_len), (0, 0));
        assert_eq!(cells_to_text(&cleared.cells[0]), "reset");
        terminal.feed(b"\r\na\r\nb\r\nc\r\nd");
        terminal.scroll_lines(3);
        assert_eq!(terminal.snapshot().scrollback_offset, 3);
        terminal.reset();
        assert_eq!(terminal.expanded_rows, 2);
        assert_eq!(terminal.contents(50), "");
        assert_eq!(terminal.snapshot().scrollback_offset, 0);
    }

    #[test]
    fn alternate_screen_clear_and_application_keys() {
        let mut terminal = Terminal::new(12, 3, 20, TermEncoding::Utf8);
        terminal.feed(b"normal\x1b[?1049halt\x1b[?1h\x1b[?2004h");
        let alternate = terminal.snapshot();
        assert!(alternate.alternate_screen);
        assert!(alternate.modes.application_cursor);
        assert!(alternate.modes.bracketed_paste);
        assert_eq!(alternate.cells[0][0].ch, "a");
        assert_eq!(terminal.encode_key(&key(Key::Up)), b"\x1bOA");
        assert_eq!(terminal.encode_paste("x\ny"), b"\x1b[200~x\ry\x1b[201~");
        terminal.feed(b"\x1b[2J\x1b[?1049l");
        let normal = terminal.snapshot();
        assert!(!normal.alternate_screen);
        assert_eq!(normal.cells[0][0].ch, "n");
    }

    #[test]
    fn latin1_is_single_byte() {
        let mut terminal = Terminal::new(8, 2, 4, TermEncoding::Latin1);
        terminal.feed(&[0xE9, 0x80]);
        assert_eq!(terminal.snapshot().cells[0][0].ch, "é");
        assert!(terminal.snapshot().cells[0][1].ch.is_empty());
        assert_eq!(terminal.encode_text("é"), vec![0xE9]);
    }

    #[test]
    fn unmappable_text_uses_question_mark_and_ctrl_at_is_nul() {
        let terminal = Terminal::new(8, 2, 4, TermEncoding::Gbk);
        assert_eq!(terminal.encode_text("😀"), vec![b'?']);
        let mut ctrl_at = key(Key::Char('@'));
        ctrl_at.ctrl = true;
        assert_eq!(terminal.encode_key(&ctrl_at), vec![0]);
    }
}
