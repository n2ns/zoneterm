//! Parse each document once. Keep syntax scopes across lines and retain
//! both palettes so changing the theme never requires rereading a file.
use super::{Line, Token};
use std::{collections::HashMap, sync::LazyLock};
use syntect::{
    easy::ScopeRangeIterator,
    highlighting::{Highlighter, ThemeSet},
    parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet},
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

fn language(token: &str) -> Option<&'static SyntaxReference> {
    SYNTAXES.find_syntax_by_token(token).or_else(|| {
        SYNTAXES.find_syntax_by_token(match token.to_ascii_lowercase().as_str() {
            "shell" | "shellscript" | "console" | "powershell" | "pwsh" | "ps1" => "sh",
            "csharp" => "cs",
            "jsx" => "tsx",
            "mjs" | "cjs" => "js",
            "mts" | "cts" => "ts",
            "jsonc" => "json",
            "yml" => "yaml",
            _ => return None,
        })
    })
}

pub(super) fn file(path: &str, text: &str) -> Option<Vec<Line>> {
    if text.contains('\t') {
        source(path, &text.replace('\t', "    "))
    } else {
        source(path, text)
    }
}

/// The lines of `text` exactly as they are, for the editor.
pub(crate) fn source(path: &str, text: &str) -> Option<Vec<Line>> {
    let name = path.rsplit('/').next()?;
    let syntax = SYNTAXES
        .find_syntax_by_extension(name)
        .or_else(|| language(name.rsplit_once('.')?.1))
        .or_else(|| SYNTAXES.find_syntax_by_first_line(text.lines().next()?))?;
    if syntax.name == "Plain Text" {
        return None;
    }
    highlight(syntax, text)
}

pub(crate) fn fenced(lang: &str, code: &str) -> Option<Vec<Line>> {
    highlight(language(lang)?, code)
}

fn highlight(syntax: &SyntaxReference, source: &str) -> Option<Vec<Line>> {
    let light = Highlighter::new(&THEMES.themes["InspiredGitHub"]);
    let dark = Highlighter::new(&THEMES.themes["base16-ocean.dark"]);
    let string = Scope::new("string").ok()?;
    let comment = Scope::new("comment").ok()?;
    let mut parser = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut styles = HashMap::<Vec<Scope>, (Token, bool)>::new();
    let mut pairs = Vec::<Opening>::new();
    let mut lines = Vec::<Line>::new();
    let mut span_count = 0;
    for raw in source.split_inclusive('\n') {
        let ops = parser.parse_line(raw, &SYNTAXES).ok()?;
        let row = lines.len();
        let text = raw.trim_end_matches(['\r', '\n']);
        lines.push(Line {
            text: text.to_owned(),
            spans: Vec::new(),
        });
        for (mut range, op) in ScopeRangeIterator::new(&ops, raw) {
            stack.apply(op).ok()?;
            range.end = range.end.min(text.len());
            if range.is_empty() {
                continue;
            }
            // Bound the cache and span storage for pathological generated files.
            if stack.len() > 128 || styles.len() > 8192 || span_count > 300_000 {
                return None;
            }
            let path = stack.as_slice();
            let (style, literal) = if let Some(&cached) = styles.get(path) {
                cached
            } else {
                let color = |theme: &Highlighter<'_>| {
                    let fg = theme.style_for_stack(path).foreground;
                    (fg != theme.get_default().foreground)
                        .then(|| u32::from_be_bytes([0, fg.r, fg.g, fg.b]))
                };
                let style = Token::Syntax {
                    light: color(&light),
                    dark: color(&dark),
                };
                let literal = path
                    .iter()
                    .any(|&s| string.is_prefix_of(s) || comment.is_prefix_of(s));
                styles.insert(path.to_vec(), (style, literal));
                (style, literal)
            };
            let mut start = range.start;
            if !literal {
                for pos in range.clone() {
                    let byte = text.as_bytes()[pos];
                    let closing = match byte {
                        b'(' => Some(b')'),
                        b'[' => Some(b']'),
                        b'{' => Some(b'}'),
                        _ if pairs.last().is_some_and(|p| p.closing == byte) => None,
                        _ => continue,
                    };
                    lines[row].paint(start..pos, style);
                    // Keep the syntax color until a matching closer is found.
                    let paint = if let Some(closing) = closing {
                        pairs.push(Opening {
                            closing,
                            row,
                            slot: lines[row].spans.len(),
                        });
                        style
                    } else {
                        let first = pairs.pop()?;
                        let color = Token::Bracket(pairs.len());
                        lines[first.row].spans[first.slot].1 = color;
                        color
                    };
                    lines[row].spans.push((pos..pos + 1, paint));
                    start = pos + 1;
                }
            }
            lines[row].paint(start..range.end, style);
        }
        span_count += lines[row].spans.len();
    }
    Some(lines)
}

struct Opening {
    closing: u8,
    row: usize,
    slot: usize,
}

impl Line {
    fn paint(&mut self, range: std::ops::Range<usize>, style: Token) {
        if !range.is_empty()
            && !matches!(
                style,
                Token::Syntax {
                    light: None,
                    dark: None
                }
            )
        {
            self.spans.push((range, style));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_only_matching_brackets_outside_literals_and_comments() {
        let code =
            "fn demo() {\r\n    /* [\n    ) */ let s = \"预览 }[ \"; // (\n    call([1]);\n}\n] (";
        let lines = file("demo.RS", code).unwrap();
        let mut pairs = Vec::new();
        for line in lines {
            let mut end = 0;
            for (range, token) in line.spans {
                assert!(end <= range.start);
                end = range.end;
                let text = &line.text[range];
                if let Token::Bracket(depth) = token {
                    pairs.push((text.to_owned(), depth));
                }
            }
        }
        assert_eq!(
            pairs,
            [
                ("(", 0),
                (")", 0),
                ("{", 0),
                ("(", 1),
                ("[", 2),
                ("]", 2),
                (")", 1),
                ("}", 0)
            ]
            .map(|(s, d)| (s.to_owned(), d))
        );
    }

    #[test]
    fn shared_syntaxes_cover_source_files_and_script_headers() {
        for name in [
            "mod.rs",
            "app.ts",
            "views.tsx",
            "app.js",
            "app.jsx",
            "app.vue",
            "read.py",
            "Lib.java",
            "lib.cpp",
            "styles.css",
            "main.go",
            "index.html",
            "start.sh",
            "script.ps1",
            "Cargo.toml",
            "config.yaml",
            "Dockerfile",
        ] {
            assert!(file(name, "test").is_some(), "{name}");
        }
        let code = "#!/usr/bin/env python3\nprint('hello')\n";
        assert!(file("tool", code).is_some());
        assert!(file("notes.txt", "ordinary text").is_none());
        assert!(file("a.unknown", "plain").is_none());
    }
}
