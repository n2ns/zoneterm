use alacritty_terminal::term::TermMode;
use gpui::Keystroke;

/// Translate terminal keys only. GPUI's input handler receives text and IME commits.
pub fn encode(key: &Keystroke, mode: impl FnOnce() -> TermMode) -> Option<Vec<u8>> {
    let name = key.key.as_str();
    let m = key.modifiers;
    let alt_gr = m.control && m.alt && key.key_char.is_some();
    if m.platform
        || alt_gr
        || (m.alt && matches!(name, "f4" | "space" | "tab"))
        || (m.control && m.shift && matches!(name, "c" | "v"))
    {
        return None;
    }

    // The xterm modifier parameter is 1 + Shift + 2 * Alt + 4 * Ctrl.
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let cursor = match name {
        "up" => b'A',
        "down" => b'B',
        "right" => b'C',
        "left" => b'D',
        "home" => b'H',
        "end" => b'F',
        "f1" => b'P',
        "f2" => b'Q',
        "f3" => b'R',
        "f4" => b'S',
        _ => 0,
    };
    if cursor != 0 {
        if modifier > 1 {
            return Some(vec![0x1b, b'[', b'1', b';', b'0' + modifier, cursor]);
        }
        let ss3 = name.starts_with('f') || mode().contains(TermMode::APP_CURSOR);
        return Some(vec![0x1b, if ss3 { b'O' } else { b'[' }, cursor]);
    }

    let number = match name {
        "insert" => 2,
        "delete" => 3,
        "pageup" => 5,
        "pagedown" => 6,
        "f5" => 15,
        "f6" => 17,
        "f7" => 18,
        "f8" => 19,
        "f9" => 20,
        "f10" => 21,
        "f11" => 23,
        "f12" => 24,
        _ => 0,
    };
    if number != 0 {
        return Some(if modifier == 1 {
            format!("\x1b[{number}~").into_bytes()
        } else {
            format!("\x1b[{number};{modifier}~").into_bytes()
        });
    }

    let byte = match name {
        "escape" => 0x1b,
        "enter" => b'\r',
        "backspace" if m.control => 0x08,
        "backspace" => 0x7f,
        "tab" if m.shift => return Some(b"\x1b[Z".to_vec()),
        "tab" => b'\t',
        _ if m.control => match name {
            "space" | "@" | "2" => 0,
            "[" | "3" => 0x1b,
            "\\" | "4" => 0x1c,
            "]" | "5" => 0x1d,
            "^" | "6" => 0x1e,
            "_" | "-" | "/" | "7" => 0x1f,
            "?" | "8" => 0x7f,
            _ if name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic() => {
                name.as_bytes()[0] & 0x1f
            }
            _ => return None,
        },
        _ if m.alt && name.len() == 1 => {
            let ch = name.as_bytes()[0];
            if m.shift { ch.to_ascii_uppercase() } else { ch }
        }
        _ => return None,
    };
    Some(if m.alt { vec![0x1b, byte] } else { vec![byte] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_shell_keys() {
        for (key, expected) in [
            ("enter", b"\r".as_slice()),
            ("backspace", b"\x7f"),
            ("shift-tab", b"\x1b[Z"),
            ("ctrl-c", b"\x03"),
            ("ctrl-d", b"\x04"),
            ("ctrl-[", b"\x1b"),
            ("alt-b", b"\x1bb"),
            ("up", b"\x1b[A"),
            ("ctrl-left", b"\x1b[1;5D"),
            ("shift-delete", b"\x1b[3;2~"),
            ("f1", b"\x1bOP"),
            ("f12", b"\x1b[24~"),
        ] {
            let bytes = encode(&Keystroke::parse(key).unwrap(), TermMode::empty);
            assert_eq!(bytes.as_deref(), Some(expected), "{key}");
        }
    }

    #[test]
    fn application_cursor_mode_only_changes_unmodified_navigation() {
        for (key, expected) in [
            ("up", "\x1bOA"),
            ("home", "\x1bOH"),
            ("ctrl-up", "\x1b[1;5A"),
        ] {
            let bytes = encode(&Keystroke::parse(key).unwrap(), || TermMode::APP_CURSOR);
            assert_eq!(bytes.as_deref(), Some(expected.as_bytes()), "{key}");
        }
    }

    #[test]
    fn ordinary_keys_do_not_read_the_terminal_grid() {
        for key in ["a", "中", "enter", "ctrl-c", "tab", "ctrl-left", "f1"] {
            let _ = encode(&Keystroke::parse(key).unwrap(), || {
                panic!("unexpected mode query for {key}")
            });
        }
    }

    #[test]
    fn leaves_printable_text_and_shortcuts_to_the_window() {
        for key in [
            "a",
            "shift-a",
            "space",
            "中",
            "ctrl-shift-c",
            "ctrl-shift-v",
            "alt-f4",
        ] {
            assert_eq!(
                encode(&Keystroke::parse(key).unwrap(), TermMode::empty),
                None,
                "{key}"
            );
        }
        let mut altgr = Keystroke::parse("ctrl-alt-q").unwrap();
        altgr.key_char = Some("@".into());
        assert_eq!(encode(&altgr, TermMode::empty), None);
    }
}
