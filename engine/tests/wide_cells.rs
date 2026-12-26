use alacritty_terminal::{
    Term,
    event::VoidListener,
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{cell::Flags, test::TermSize},
    vte::ansi::Processor,
};

fn terminal(columns: usize, output: &str) -> Term<VoidListener> {
    let mut term = Term::new(Default::default(), &TermSize::new(columns, 3), VoidListener);
    write(&mut term, output);
    term
}

fn write(term: &mut Term<VoidListener>, output: &str) {
    let mut parser: Processor = Processor::new();
    parser.advance(term, output.as_bytes());
}

#[test]
fn deleting_either_half_of_a_wide_glyph_keeps_the_cursor_and_suffix_in_place() {
    for (column, movement) in [(0, ""), (1, "\x1b[C")] {
        let term = terminal(8, &format!("中x\r{movement}\x1b[P"));
        let point = term.renderable_content().cursor.point;
        assert_eq!(point, Point::new(Line(0), Column(column)));
        assert_eq!(term.grid()[point].c, if column == 0 { ' ' } else { 'x' });
        let first = &term.grid()[Line(0)][Column(0)];
        assert_eq!(first.c, ' ');
        assert!(
            !first
                .flags
                .intersects(Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER)
        );
        assert_eq!(term.grid()[Line(0)][Column(1)].c, 'x');
    }
}

#[test]
fn deleting_past_the_right_edge_preserves_the_prefix() {
    let term = terminal(8, "中abc\r\x1b[2C\x1b[99P");
    let text = term.bounds_to_string(
        Point::new(Line(0), Column(0)),
        Point::new(Line(0), Column(7)),
    );
    assert_eq!(text, "中");
}

#[test]
fn reflow_keeps_the_cursor_after_a_wide_glyph_moved_to_the_next_line() {
    let mut term = terminal(24, "\r\n\r\naaaaaaaaaaaaaaaa中");
    term.resize(TermSize::new(17, 3));
    assert_eq!(term.grid().cursor.point, Point::new(Line(2), Column(2)));
    write(&mut term, "x");
    let text = term.bounds_to_string(
        Point::new(Line(1), Column(0)),
        Point::new(Line(2), Column(2)),
    );
    assert_eq!(text, "aaaaaaaaaaaaaaaa中x");
}

#[test]
fn reflow_keeps_cursor_in_a_wide_prefix_buffered_for_the_next_row() {
    let mut term = terminal(12, "aaaaaaa中bbbZ\x1b[1;10H");
    term.resize(TermSize::new(8, 3));
    assert_eq!(term.grid().cursor.point, Point::new(Line(1), Column(2)));
    write(&mut term, "x");
    assert_eq!(term.grid()[Line(1)][Column(0)].c, '中');
    assert_eq!(term.grid()[Line(1)][Column(2)].c, 'x');
    assert_eq!(term.grid()[Line(1)][Column(5)].c, 'Z');
}

#[test]
fn selection_ending_at_a_wrap_placeholder_includes_the_next_glyph_once() {
    let mut term = terminal(12, "\r\nX\r\naaaaaaa中\u{301}");
    term.resize(TermSize::new(8, 3));
    let start = Point::new(Line(1), Column(0));
    for end in [
        Point::new(Line(1), Column(7)),
        Point::new(Line(2), Column(1)),
    ] {
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        term.selection = Some(selection);
        assert_eq!(
            term.selection_to_string().as_deref(),
            Some("aaaaaaa中\u{301}")
        );
    }
}
