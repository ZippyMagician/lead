use std::borrow::Cow;

use lead_core::lex::{Lexer, TokenTag};

use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::{Completer, Helper, Hinter, Validator};

#[derive(Helper, Completer, Hinter, Validator, Default)]
pub(crate) struct LeadHighlighter;

impl Highlighter for LeadHighlighter {
    #[inline]
    fn highlight<'a>(&self, line: &'a str, _: usize) -> Cow<'a, str> {
        Cow::Owned(highlight(line))
    }

    #[inline]
    fn highlight_char(&self, _: &str, _: usize, _: CmdKind) -> bool {
        true
    }
}

const RESET: &str = "\x1b[0m";
const COMMENT: &str = "\x1b[90;3m";

#[inline]
fn color(t: TokenTag) -> &'static str {
    use TokenTag::*;
    match t {
        Number | Float => "\x1b[36m", // cyan
        String => "\x1b[32m",         // green
        Literal => "\x1b[1m",         // bold
        Symbol => "\x1b[35m",         // magenta
        Operator => "\x1b[31m",       // red
        Colon | Dot => "\x1b[33m",    // yellow
        OpenCurly | CloseCurly | OpenParen | CloseParen | OpenBracket | CloseBracket => "\x1b[34m", // blue
        Newline | Tab | EOF => "",
    }
}

#[inline]
fn draw(out: &mut String, code: &str, s: &str) {
    if code.is_empty() || s.is_empty() {
        out.push_str(s);
    } else {
        out.push_str(code);
        out.push_str(s);
        out.push_str(RESET);
    }
}

// whitespace and comments
fn not_rendered(out: &mut String, g: &str) {
    match g.find("--") {
        Some(i) => {
            out.push_str(&g[..i]);
            draw(out, COMMENT, &g[i..]);
        }
        None => out.push_str(g),
    }
}

#[inline(always)]
pub fn highlight(src: &str) -> String {
    let mut lx = Lexer::new_hl(src);
    _ = lx.tokenize();
    let src = lx.input();
    let base = src.as_ptr() as usize;
    let b = src.as_bytes();

    let mut out = String::new();
    let mut pos = 0;
    for &(mut tag, s) in lx.tokens() {
        if tag == TokenTag::EOF {
            break;
        } else if tag == TokenTag::OpenBracket || tag == TokenTag::CloseBracket {
            tag = TokenTag::Symbol; // always render magenta
        }
        let mut start = s.as_ptr() as usize - base;
        let mut end = start + s.len();
        if tag == TokenTag::String {
            let opener = b[start - 1];
            start -= 1;
            if opener == b'\'' && b.get(end) == Some(&b'\'') {
                end += 1;
            }
        }
        not_rendered(&mut out, &src[pos..start]); // between
        draw(&mut out, color(tag), &src[start..end]);
        pos = end;
    }
    not_rendered(&mut out, &src[pos..]); // rest (invalid parts)
    out
}
