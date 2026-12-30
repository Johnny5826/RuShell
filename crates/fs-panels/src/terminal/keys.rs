use fs_term::{Key, KeyInput};
use gpui::Keystroke;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Command {
    Copy,
    Paste,
    SelectAll,
    Clear,
    Key(KeyInput),
    Text(String),
}

fn key_to_char(name: &str) -> Option<char> {
    if name == "space" {
        return Some(' ');
    }
    let mut chars = name.chars();
    let c = chars.next()?;
    (chars.next().is_none() && !c.is_control()).then_some(c)
}

pub(super) fn interpret(stroke: &Keystroke) -> Option<Command> {
    let name = stroke.key.to_ascii_lowercase();
    let m = stroke.modifiers;
    if m.platform {
        return None;
    }
    let printable = stroke
        .key_char
        .as_deref()
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control));
    // Windows reports AltGr as Ctrl+Alt. The layout already applied Shift, too.
    if let Some(text) = printable.filter(|_| m.control && m.alt) {
        let mut chars = text.chars();
        let ch = chars.next()?;
        return Some(if chars.next().is_none() {
            Command::Key(KeyInput {
                key: Key::Char(ch),
                ctrl: false,
                alt: false,
                shift: false,
            })
        } else {
            Command::Text(text.to_owned())
        });
    }
    if m.control && !m.alt {
        match name.as_str() {
            "tab" => return None,
            "t" | "w" if m.shift => return None,
            "c" if m.shift => return Some(Command::Copy),
            "v" => return Some(Command::Paste),
            _ => {}
        }
    }
    let key = match name.as_str() {
        "enter" | "return" => Key::Enter,
        "tab" if m.shift => Key::BackTab,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "insert" if m.shift && !m.alt && !m.control => return Some(Command::Paste),
        "insert" => Key::Insert,
        "escape" | "esc" => Key::Escape,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        f if f.starts_with('f') && f.len() > 1 => {
            Key::F(f[1..].parse().ok().filter(|n| (1..=12).contains(n))?)
        }
        _ => {
            let ch = if m.control {
                key_to_char(&name)?
            } else if let Some(text) = printable {
                let Some(c) = key_to_char(text) else {
                    return Some(Command::Text(text.to_owned()));
                };
                c
            } else {
                let c = key_to_char(&stroke.key)?;
                if m.shift {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            };
            Key::Char(ch)
        }
    };
    Some(Command::Key(KeyInput {
        key,
        ctrl: m.control,
        alt: m.alt,
        shift: m.shift,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fs_term::{TermEncoding, Terminal};

    #[test]
    fn key_to_char_covers_printable_keys() {
        assert_eq!(key_to_char("space"), Some(' '));
        for byte in 32..=126 {
            let c = char::from(byte);
            assert_eq!(key_to_char(&c.to_string()), Some(c));
        }
        assert_eq!(key_to_char("enter"), None);
        assert_eq!(key_to_char(""), None);
    }

    fn command(key: &'static str) -> Option<Command> {
        interpret(&Keystroke::parse(key).unwrap())
    }

    #[test]
    fn clipboard_and_host_shortcuts_are_distinct() {
        for key in ["ctrl-shift-t", "ctrl-shift-w", "ctrl-tab", "ctrl-shift-tab"] {
            assert_eq!(command(key), None);
        }
        assert_eq!(command("ctrl-shift-c"), Some(Command::Copy));
        let mut copy = Keystroke::parse("ctrl-shift-c").unwrap();
        copy.key_char = Some("C".into());
        assert_eq!(interpret(&copy), Some(Command::Copy));
        for key in ["ctrl-v", "ctrl-shift-v", "shift-insert"] {
            assert_eq!(command(key), Some(Command::Paste));
        }
    }

    #[test]
    fn altgr_sends_layout_text_without_modifier_bytes() {
        let terminal = Terminal::new(80, 24, 20, TermEncoding::Utf8);
        for (key, ch) in [("ctrl-alt-q", '@'), ("ctrl-alt-shift-e", '€')] {
            let mut stroke = Keystroke::parse(key).unwrap();
            stroke.key_char = Some(ch.to_string());
            let Some(Command::Key(input)) = interpret(&stroke) else {
                panic!("expected character for {key}");
            };
            assert_eq!(input.key, Key::Char(ch));
            assert!(!input.ctrl && !input.alt && !input.shift);
            assert_eq!(terminal.encode_key(&input), ch.to_string().as_bytes());
        }
        let mut stroke = Keystroke::parse("ctrl-alt-e").unwrap();
        stroke.key_char = Some("e\u{301}".into());
        assert_eq!(interpret(&stroke), Some(Command::Text("e\u{301}".into())));
    }

    #[test]
    fn ctrl_alt_without_printable_text_keeps_both_modifiers() {
        let terminal = Terminal::new(80, 24, 20, TermEncoding::Utf8);
        let mut stroke = Keystroke::parse("ctrl-alt-q").unwrap();
        for text in [None, Some(""), Some("\x11")] {
            stroke.key_char = text.map(str::to_owned);
            let Some(Command::Key(input)) = interpret(&stroke) else {
                panic!("expected Ctrl+Alt+Q");
            };
            assert!(input.ctrl && input.alt);
            assert_eq!(terminal.encode_key(&input), b"\x1b\x11");
        }
    }

    #[test]
    fn sends_control_characters_and_uses_emulator_modes() {
        let mut t = Terminal::new(80, 24, 20, TermEncoding::Utf8);
        let input = |key| match command(key).unwrap() {
            Command::Key(input) => input,
            other => panic!("{other:?}"),
        };
        for (key, expected) in [
            ("ctrl-c", "\x03"),
            ("ctrl-space", "\0"),
            ("escape", "\x1b"),
            ("enter", "\r"),
            ("tab", "\t"),
            ("shift-tab", "\x1b[Z"),
            ("alt-x", "\x1bx"),
            ("up", "\x1b[A"),
            ("delete", "\x1b[3~"),
            ("insert", "\x1b[2~"),
            ("pageup", "\x1b[5~"),
            ("pagedown", "\x1b[6~"),
            ("backspace", "\x7f"),
            ("home", "\x1b[H"),
            ("end", "\x1b[F"),
        ] {
            assert_eq!(t.encode_key(&input(key)), expected.as_bytes(), "{key}");
        }
        for (n, key) in [
            "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(input(key).key, Key::F(n as u8 + 1));
        }
        t.feed(b"\x1b[?1h");
        assert_eq!(t.encode_key(&input("up")), b"\x1bOA");
        let mut s = Keystroke::parse("shift-1").unwrap();
        s.key_char = Some("!".into());
        assert!(matches!(
            interpret(&s),
            Some(Command::Key(KeyInput {
                key: Key::Char('!'),
                ..
            }))
        ));
    }
}
