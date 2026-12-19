use super::*;
use alacritty_terminal::event::VoidListener;
use alacritty_terminal::term::{Config, test::TermSize};
use alacritty_terminal::vte::ansi::Processor;

#[test]
fn idle_mixed_text_relayouts_once_per_font_or_grid_change() {
    let mut term = Term::new(Config::default(), &TermSize::new(12, 3), VoidListener);
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, "\x1b[?25lAi中e\u{301}Wi\r".as_bytes());
    let mut frame = FrameCache::default();
    let mut metrics = Metrics::default();
    frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);

    // Change one input at a time without new PTY output. At seven columns the
    // final character occupies the last cell of the resized pane.
    for (family, size, columns, mono) in [
        ("Arial", 15.36, 12, false),
        ("Arial", 24., 12, false),
        ("Arial", 24., 7, false),
        ("Consolas", 24., 7, true),
        ("Consolas", 24., 12, true),
    ] {
        if columns != term.columns() {
            term.resize(TermSize::new(columns, 3));
        }
        metrics.face = gpui::font(family);
        metrics.font_size = px(size);
        metrics.monospace = mono;
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty, [0, 1, 2]);

        let mut end = 0;
        let mut text = String::new();
        row_spans(
            &mut frame.scratch,
            0,
            &frame.cells[0],
            frame.view.as_ref().unwrap(),
            &metrics,
            |span| {
                assert_eq!(span.column, end);
                match span.text.as_str() {
                    "中" => assert_eq!((span.column, span.width), (2, 2)),
                    "e\u{301}" => assert_eq!((span.column, span.width), (4, 1)),
                    _ if mono => assert_eq!(span.width, span.text.len()),
                    _ => assert_eq!((span.width, span.text.len()), (1, 1)),
                }
                end += span.width;
                text.push_str(&span.text);
            },
        );
        assert_eq!(end, 7, "{family} {columns} {text:?}");
        assert_eq!(text, "Ai中e\u{301}Wi");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert!(frame.dirty.is_empty());
    }
}
