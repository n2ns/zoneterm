//! Lossless JSON formatting and theme-independent color spans for the preview.
use super::{Line, MAX_LINE_BYTES, MAX_LINES, MAX_TEXT, Token};
use regex::Regex;
use std::sync::LazyLock;

pub(crate) fn format(text: &str) -> Option<Vec<Line>> {
    // jsonxf expects valid input. Avoid a Value round trip, which would
    // reorder keys, collapse duplicates and normalize number literals.
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    // A fixed slice bounds expansion even for deeply nested compact arrays.
    let mut buffer = vec![0; MAX_TEXT];
    let mut remaining = buffer.as_mut_slice();
    jsonxf::Formatter::pretty_printer()
        .format_stream_unbuffered(&mut text.as_bytes(), &mut remaining)
        .ok()?;
    let written = MAX_TEXT - remaining.len();
    let pretty = std::str::from_utf8(&buffer[..written]).ok()?;
    let mut lines = Vec::new();
    for text in pretty.lines() {
        if text.len() > MAX_LINE_BYTES || lines.len() == MAX_LINES {
            return None;
        }
        lines.push(color_line(text));
    }
    Some(lines)
}

fn color_line(text: &str) -> Line {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""(?:\\.|[^"\\])*"|true|false|null|[-+0-9.eE]+|[\[\]{}]"#).unwrap()
    });
    // jsonxf places matching delimiters at the same two-space indentation,
    // including both delimiters of an empty object or array on one line.
    let depth = (text.len() - text.trim_start().len()) / 2;
    let spans = TOKENS
        .find_iter(text)
        .map(|m| {
            let token = match m.as_str() {
                "[" | "]" | "{" | "}" => Token::Bracket(depth),
                "true" | "false" => Token::Boolean,
                "null" => Token::Null,
                _ if text[m.end()..].starts_with(':') => Token::Key,
                s if s.starts_with('"') => Token::String,
                _ => Token::Number,
            };
            (m.range(), token)
        })
        .collect();
    Line {
        text: text.to_owned(),
        spans,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_source_literals_and_pairs_only_structural_brackets() {
        let lines =
            format(r#"{"中\"文":["[}]",{},true,null],"a":-1.50e+09,"a":123456789012345678901}"#)
                .unwrap();
        assert_eq!(lines[1].text, r#"  "中\"文": ["#);
        assert_eq!(lines[3].text, "    {},");
        let tokens: Vec<_> = lines
            .iter()
            .flat_map(|line| {
                line.spans
                    .iter()
                    .map(move |(range, token)| (&line.text[range.clone()], *token))
            })
            .collect();
        assert_eq!(
            tokens,
            [
                ("{", Token::Bracket(0)),
                (r#""中\"文""#, Token::Key),
                ("[", Token::Bracket(1)),
                (r#""[}]""#, Token::String),
                ("{", Token::Bracket(2)),
                ("}", Token::Bracket(2)),
                ("true", Token::Boolean),
                ("null", Token::Null),
                ("]", Token::Bracket(1)),
                (r#""a""#, Token::Key),
                ("-1.50e+09", Token::Number),
                (r#""a""#, Token::Key),
                ("123456789012345678901", Token::Number),
                ("}", Token::Bracket(0)),
            ]
        );
    }

    #[test]
    fn applies_limits_to_formatted_lines_and_rejects_invalid_input() {
        let compact = format!("[{}false]", "true,".repeat(2000));
        assert!(compact.len() > MAX_LINE_BYTES);
        assert_eq!(format(&compact).unwrap().len(), 2003);
        assert!(format("[1,]").is_none());
        assert!(format(&format!(r#""{}""#, "a".repeat(MAX_LINE_BYTES))).is_none());
        assert!(format(&format!("[{}0]", "0,".repeat(MAX_LINES))).is_none());
        let nested = format!("{}{}", "[".repeat(1600), "]".repeat(1600));
        assert!(format(&nested).is_none());
    }
}
