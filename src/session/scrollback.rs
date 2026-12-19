use alacritty_terminal::{
    Term,
    event::VoidListener,
    grid::{Dimensions, Scroll},
    index::Line,
    term::{TermMode, test::TermSize},
    vte::ansi::Processor,
};

fn terminal() -> Term<VoidListener> {
    let mut term = Term::new(Default::default(), &TermSize::new(80, 10), VoidListener);
    let mut parser: Processor = Processor::new();
    for i in 0..750 {
        let row = format!(
            "{i} \x1b[31;1m终端 e\u{301}🪴\x1b[0m \x1b]8;id=row{i};https://example.com/{i}\x1b\\link\x1b]8;;\x1b\\ \x1b[44m    \x1b[0m{}\r\n",
            "x".repeat(i % 89)
        );
        parser.advance(&mut term, row.as_bytes());
    }
    term
}

fn assert_same(a: &Term<VoidListener>, b: &Term<VoidListener>) {
    let (a, b) = (a.grid(), b.grid());
    assert_eq!(a.history_size(), b.history_size());
    assert_eq!(a.display_offset(), b.display_offset());
    assert_eq!(a.cursor, b.cursor);
    for i in a.topmost_line().0..a.screen_lines() as i32 {
        assert_eq!(a[Line(i)].len(), b[Line(i)].len());
        for (x, (left, right)) in a[Line(i)].into_iter().zip(&b[Line(i)]).enumerate() {
            assert_eq!(left, right, "line {i}, column {x}");
        }
    }
}

#[test]
fn scrolling_below_a_fixed_header_keeps_history_in_bounds() {
    let mut term = Term::new(Default::default(), &TermSize::new(40, 5), VoidListener);
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    term.scroll_display(Scroll::Top);
    assert_eq!(term.grid().display_offset(), 1);
    parser.advance(&mut term, b"\x1b[2;5r\x1b[5;1H\n");
    assert_eq!(term.grid().display_offset(), 1);
    let view: String = term.grid().display_iter().map(|cell| cell.c).collect();
    assert_eq!(view.len(), term.columns() * term.screen_lines());
    assert!(view.starts_with("one"));
    assert!(view.contains("two"));
    assert!(!view.contains("three"));
}

#[test]
fn utf8_chunk_boundaries_preserve_intervening_ascii() {
    let input = "éA中\r\nøB🪴".as_bytes();
    let new = || Term::new(Default::default(), &TermSize::new(40, 5), VoidListener);
    let mut expected = new();
    let mut whole: Processor = Processor::new();
    whole.advance(&mut expected, input);
    for split in 1..input.len() {
        let mut parser: Processor = Processor::new();
        let mut actual = new();
        parser.advance(&mut actual, &input[..split]);
        parser.advance(&mut actual, &input[split..]);
        assert_same(&expected, &actual);
    }
}

#[test]
fn clear_above_in_second_row_clears_first_and_preserves_suffix() {
    let mut term = Term::new(Default::default(), &TermSize::new(8, 3), VoidListener);
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, b"first\r\nabcdef\x1b[2;3H\x1b[1J");
    let view: String = term.grid().display_iter().map(|cell| cell.c).collect();
    assert_eq!(view.trim_end(), "           def");
}

#[test]
fn batched_ascii_matches_bytewise_input() {
    for width in [2, 8, 12, 24, 80] {
        let new = || Term::new(Default::default(), &TermSize::new(width, 5), VoidListener);
        let (mut batch, mut single) = (new(), new());
        let (mut a, mut b): (Processor, Processor) = (Processor::new(), Processor::new());
        for line in [
            "12345678\x1b[3b\r\n",
            "\x1b[31;1mtext with color\x1b[0m\n",
            "中e\u{301}文\rrewrite ASCII from start\r\n",
            "\x1b(0lqqqqqqqqqqk\x1b(B\r\n",
            "plain text\x1b[4h\rinsert mode\x1b[4l\r\n",
            "\x1b]8;id=sample;https://example.com\x07hyperlink\x1b]8;;\x07\r\n",
            "end of line\tcontrol\u{85}中文\r\n",
        ] {
            a.advance(&mut batch, line.as_bytes());
            for byte in line.as_bytes() {
                b.advance(&mut single, std::slice::from_ref(byte));
            }
            assert_same(&batch, &single);
        }
    }
}

#[test]
fn resize_keeps_the_visible_history_row_until_scrolled_to_bottom() {
    let mut term = Term::new(Default::default(), &TermSize::new(72, 8), VoidListener);
    let mut parser: Processor = Processor::new();
    for i in 0..40 {
        // At 17 columns the first wide character needs a spacer on the preceding line.
        let tail = if i == 25 {
            " 123456789中文 1234567890123456789"
        } else {
            ""
        };
        parser.advance(&mut term, format!("row {i:02}{tail}\r\n").as_bytes());
    }
    term.scroll_display(Scroll::Delta(9));
    let top = |t: &Term<VoidListener>| {
        t.grid()
            .display_iter()
            .take(t.columns())
            .map(|cell| cell.c)
            .collect::<String>()
    };
    assert_eq!(top(&term).trim_end(), "row 24");
    for (cols, lines) in [(17, 8), (72, 8), (72, 12), (72, 7), (72, 11), (17, 8)] {
        term.resize(TermSize::new(cols, lines));
        assert_eq!(top(&term).trim_end(), "row 24", "{cols}x{lines}");
    }
    parser.advance(&mut term, b"row 40\r\n");
    assert_eq!(top(&term).trim_end(), "row 24");

    term.scroll_display(Scroll::Bottom);
    for (cols, lines) in [(72, 10), (17, 6)] {
        term.resize(TermSize::new(cols, lines));
        parser.advance(&mut term, b"more output\r\n");
        assert_eq!(term.grid().display_offset(), 0);
    }
}

#[test]
fn cold_rows_preserve_content_and_reflow() {
    let mut a = terminal();
    let mut b = terminal();
    let old = a.grid().history_size() - 256;
    assert_eq!(a.compact_history(0, usize::MAX), (old, old));
    assert_eq!(a.compact_history(0, usize::MAX), (old, 0));
    a.scroll_display(Scroll::Top);
    b.scroll_display(Scroll::Top);
    assert_eq!(a.compact_history(0, 32), (0, 0));
    assert_same(&a, &b);
    for width in [34, 113] {
        a.scroll_display(Scroll::Bottom);
        b.scroll_display(Scroll::Bottom);
        assert!(a.compact_history(0, usize::MAX).1 > 0);
        a.resize(TermSize::new(width, 17));
        b.resize(TermSize::new(width, 17));
        assert_same(&a, &b);
    }
}

#[test]
fn cold_history_limit_matches_unpacked_grid_at_split_boundaries() {
    for width in [7, 19, 35, 59, 79] {
        let mut a = terminal();
        let mut b = terminal();
        for t in [&mut a, &mut b] {
            t.grid_mut().update_history(800);
        }
        assert!(a.compact_history(0, usize::MAX).1 > 0);
        for t in [&mut a, &mut b] {
            t.resize(TermSize::new(114, 10));
            t.resize(TermSize::new(width, 10));
        }
        assert_same(&a, &b);
    }
}

#[test]
fn alternate_screen_uses_latest_size_and_preserves_main_after_reset() {
    let mut term = terminal();
    let mut parser: Processor = Processor::new();
    term.resize(TermSize::new(92, 17));
    let main = term.grid().clone();
    for _ in 0..2 {
        parser.advance(&mut term, b"\x1b[?1049h");
        assert_eq!((term.columns(), term.screen_lines()), (92, 17));
        assert_eq!(term.grid().history_size(), 0);
        parser.advance(&mut term, b"alternate\x1b[?1049l");
        assert_eq!(term.grid(), &main);
    }
    parser.advance(&mut term, b"\x1b[?1049h\x1bc");
    assert!(!term.mode().contains(TermMode::ALT_SCREEN));
    term.resize(TermSize::new(41, 9));
    parser.advance(&mut term, b"\x1b[?1049h");
    assert_eq!((term.columns(), term.screen_lines()), (41, 9));
    parser.advance(&mut term, b"\x1b[?1049l");
    for _ in 0..32 {
        parser.advance(&mut term, b"line\r\n");
    }
    assert!(term.grid().history_size() > 0);
}

#[test]
fn alternate_screen_leaves_the_main_history_intact() {
    let mut a = terminal();
    let b = terminal();
    let mut parser: Processor = Processor::new();
    parser.advance(&mut a, b"\x1b[?1049hfull-screen");
    assert!(a.mode().contains(TermMode::ALT_SCREEN));
    let before = a.grid().clone();
    assert_eq!(a.compact_history(0, 32), (32, 32));
    assert_eq!(a.grid(), &before);
    parser.advance(&mut a, b"\x1b[?1049l");
    assert_same(&a, &b);
}
