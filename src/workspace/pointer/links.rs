use crate::{Tab, screen::Metrics};
use alacritty_terminal::term::cell::{Cell, Flags};
use gpui::{Pixels, Point};

pub(super) fn at(tab: &Tab, position: Point<Pixels>, metrics: &Metrics) -> Option<String> {
    if !tab.view.bounds.contains(&position) {
        return None;
    }
    let (cells, cols) = tab.view.frame.link_cells()?;
    let x = (f32::from(position.x - tab.view.bounds.left()) / metrics.cell_w) as usize;
    let y = (f32::from(position.y - tab.view.bounds.top()) / metrics.cell_h) as usize;
    if x >= cols || y >= cells.len() {
        return None;
    }
    url(cells, cols, y * cols + x)
}

/// The OSC 8 hyperlink under the pointer, or else a URL written in the visible text.
fn url(rows: &[Vec<Cell>], cols: usize, hit: usize) -> Option<String> {
    match rows
        .get(hit / cols)?
        .get(hit % cols)
        .and_then(Cell::hyperlink)
    {
        Some(link) => web_url(link.uri()),
        None => visible_url(rows, cols, hit),
    }
}

fn spacer(c: &Cell) -> bool {
    c.flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
}

fn delimiter(c: &Cell) -> bool {
    !spacer(c) && (c.c.is_whitespace() || "<>\"'`。，：（）“”、！？".contains(c.c))
}

fn visible_url(rows: &[Vec<Cell>], cols: usize, mut hit: usize) -> Option<String> {
    // Scan the visible word under the pointer. Follow soft wraps and stop at hard breaks.
    const LIMIT: usize = 4096;
    let blank = Cell::default();
    let cell = |i: usize| rows[i / cols].get(i % cols).unwrap_or(&blank);
    let len = rows.len() * cols;
    if cell(hit).flags.contains(Flags::WIDE_CHAR_SPACER) {
        hit = hit.checked_sub(1)?;
    }
    if delimiter(cell(hit)) || spacer(cell(hit)) {
        return None;
    }
    let linked = |i: usize| !i.is_multiple_of(cols) || cell(i - 1).flags.contains(Flags::WRAPLINE);
    let mut start = hit;
    while start > 0 && linked(start) && !delimiter(cell(start - 1)) {
        start -= 1;
        if hit - start >= LIMIT {
            return None;
        }
    }
    let mut end = hit + 1;
    while end < len && linked(end) && !delimiter(cell(end)) {
        end += 1;
        if end - start > LIMIT {
            return None;
        }
    }
    if (end == len && linked(end)) || !(start..end).any(|i| cell(i).c == ':') {
        return None;
    }
    let mut word = String::new();
    let mut offset = 0;
    for i in start..end {
        let c = cell(i);
        if c.flags.contains(Flags::HIDDEN) {
            return None;
        }
        if i == hit {
            offset = word.len();
        }
        if !spacer(c) {
            word.push(c.c);
            if let Some(extra) = c.zerowidth() {
                word.extend(extra);
            }
        }
    }
    // Other text can touch a URL, as in `[docs](https://x.org)` or `url=https://x.org`.
    word.match_indices("://").find_map(|(colon, _)| {
        let scheme = |c: char| c.is_ascii_alphanumeric() || "+-.".contains(c);
        let start = word[..colon].trim_end_matches(scheme).len();
        // Markdown emphasis or a table cell can wrap the URL.
        let before = &word[..start];
        let mut text = closed(&word[start..]);
        for wrap in ['*', '~', '|'] {
            if before.contains(wrap) {
                text = text.split(wrap).next()?;
            }
        }
        let underlined = before.trim_start_matches(['*', '~', '|']).starts_with('_');
        let text = before_next(text)
            .trim_end_matches(|c| ".,;:!?}…".contains(c) || (c == '_' && underlined));
        (start..start + text.len())
            .contains(&offset)
            .then(|| web_url(text))?
    })
}

/// The text before a separator that starts another URL, as in `a=https://x.org,b=https://y.org`.
fn before_next(text: &str) -> &str {
    let name = |c: char| c.is_ascii_alphanumeric() || "_-.+=:".contains(c);
    let next = text.match_indices([',', ';']).find(|(i, _)| {
        let next = text[i + 1..].split_once("://");
        next.is_some_and(|(before, _)| before.chars().all(name))
    });
    &text[..next.map_or(text.len(), |(i, _)| i)]
}

/// The text before the first bracket that closes one opened outside it.
fn closed(text: &str) -> &str {
    let mut open = [0; 2];
    let end = text.find(|c| match c {
        '(' | '[' => {
            open[usize::from(c == '[')] += 1;
            false
        }
        ')' | ']' => {
            let open = &mut open[usize::from(c == ']')];
            *open -= 1;
            *open < 0
        }
        _ => false,
    });
    &text[..end.unwrap_or(text.len())]
}

/// Accept only http(s) URLs with a host and no credentials.
fn web_url(text: &str) -> Option<String> {
    if text.contains('\\') || text.chars().any(char::is_control) {
        return None;
    }
    let (scheme, tail) = text.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || tail.starts_with('/')
    {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    (url.has_host() && url.username().is_empty() && url.password().is_none()).then(|| url.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::{
        Term, event::VoidListener, grid::Scroll, term::test::TermSize, vte::ansi::Processor,
    };

    fn read(input: &str, cols: usize, hit: usize, scroll: i32) -> Option<String> {
        let mut term = Term::new(Default::default(), &TermSize::new(cols, 4), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, input.as_bytes());
        term.scroll_display(Scroll::Delta(scroll));
        let cells: Vec<_> = term.grid().display_iter().map(|c| c.cell.clone()).collect();
        let rows: Vec<_> = cells
            .chunks(cols)
            .map(|row| {
                let end = row
                    .iter()
                    .rposition(|cell| cell != &Cell::default())
                    .map_or(0, |i| i + 1);
                row[..end].to_vec()
            })
            .collect();
        url(&rows, cols, hit)
    }

    #[test]
    fn scans_the_actual_wrapped_viewport_and_wide_characters() {
        assert!(read("https://x.org", 20, 16, 0).is_none());
        assert!(read("https://x.org", 20, 50, 0).is_none());
        let line = "看：https://a.test/例\r\n2\r\n3\r\n4";
        assert_eq!(
            read(line, 12, 19, 1).as_deref(),
            Some("https://a.test/%E4%BE%8B")
        );
        assert_eq!(
            read(line, 12, 20, 1).as_deref(),
            Some("https://a.test/%E4%BE%8B")
        );
        assert!(read(line, 12, 19, 0).is_none());
        assert_eq!(
            read("http://x.org\r\nnext", 12, 0, 0).as_deref(),
            Some("http://x.org/")
        );
    }

    #[test]
    fn only_opens_web_urls_and_ignores_punctuation() {
        let text = "(https://abc.test/a(b)).";
        assert_eq!(
            read(text, 32, 4, 0).as_deref(),
            Some("https://abc.test/a(b)")
        );
        assert!(read(text, 32, 0, 0).is_none());
        assert!(read(text, 32, text.len() - 1, 0).is_none());
        for bad in [
            "javascript:alert(1)",
            "file:///tmp/x",
            "http://",
            "https://x@y",
            "https:///foo",
            "https://x\\y",
            "vscode://x",
            "https://example.org/\x1b[8mhidden",
        ] {
            assert!(read(bad, 32, 1, 0).is_none(), "{bad}");
        }
    }

    #[test]
    fn opens_urls_that_touch_other_text() {
        for (text, url) in [
            ("[docs](https://x.org/a)", "https://x.org/a"),
            ("[docs](https://x.org/a_(b)).", "https://x.org/a_(b)"),
            ("url=https://x.org/a", "https://x.org/a"),
            ("url:HTTPS://x.org/a,", "https://x.org/a"),
            ("\u{8bbf}\u{95ee}https://x.org/a", "https://x.org/a"),
            ("https://x.org/https://y.org", "https://x.org/https://y.org"),
            (
                "https://x.org/a,b?u=https://y.org",
                "https://x.org/a,b?u=https://y.org",
            ),
            ("**https://x.org/a**", "https://x.org/a"),
            ("__https://x.org/a_b__", "https://x.org/a_b"),
            ("|https://x.org/a|", "https://x.org/a"),
            ("**_https://x.org/a_**", "https://x.org/a"),
            ("**Docs:https://x.org/a**", "https://x.org/a"),
            ("|url=https://x.org/a|", "https://x.org/a"),
            ("__Docs:https://x.org/a__", "https://x.org/a"),
            ("c|https://x.org/a|d|", "https://x.org/a"),
        ] {
            let term = |hit| read(text, 60, hit, 0);
            // Wide characters shift the columns, so search from the end of the URL.
            let last = (0..60).rev().find(|&hit| term(hit).is_some());
            let last = last.unwrap_or_else(|| panic!("{text}"));
            assert_eq!(term(last).as_deref(), Some(url), "{text}");
            assert_eq!(term(last - 12).as_deref(), Some(url), "{text}");
            if !text.starts_with("https") {
                assert!(term(0).is_none(), "{text}");
            }
        }
        // Each part of a link whose text is a URL opens its own target.
        let link = "[https://x.org](https://y.org)";
        assert_eq!(read(link, 60, 3, 0).as_deref(), Some("https://x.org/"));
        assert_eq!(read(link, 60, 18, 0).as_deref(), Some("https://y.org/"));
        let pair = "src=https://x.org/1,dst=https://y.org/2";
        assert_eq!(read(pair, 60, 6, 0).as_deref(), Some("https://x.org/1"));
        assert_eq!(read(pair, 60, 28, 0).as_deref(), Some("https://y.org/2"));
        // Another scheme that ends in https is not a web link.
        assert!(read("git+https://x.org/a", 60, 8, 0).is_none());
    }

    #[test]
    fn opens_osc8_hyperlinks_with_web_targets() {
        let link = |uri: &str| format!("x \x1b]8;;{uri}\x1b\\see docs\x1b]8;;\x1b\\ y");
        assert_eq!(
            read(&link("https://gcc.gnu.org/x"), 32, 3, 0).as_deref(),
            Some("https://gcc.gnu.org/x")
        );
        assert!(read(&link("https://gcc.gnu.org/x"), 32, 0, 0).is_none());
        for bad in ["javascript:alert(1)", "file:///tmp/x", "https://u@host/"] {
            assert!(read(&link(bad), 32, 3, 0).is_none(), "{bad}");
        }
    }
}
