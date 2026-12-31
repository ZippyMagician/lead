use std::borrow::Cow;

use lead_core::lex::{Lexer, TokenTag};

use rustyline::Helper;
use rustyline::completion::Completer;
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::hint::Hinter;
use rustyline::validate::Validator;

#[derive(Default)]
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

impl Completer for LeadHighlighter {
    type Candidate = String;
}
impl Hinter for LeadHighlighter {
    type Hint = String;
}
impl Validator for LeadHighlighter {}
impl Helper for LeadHighlighter {}

const RESET: &str = "\x1b[0m";
const COMMENT: &str = "\x1b[90;3m";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tag {
    Numeric,
    String,
    Literal,
    Internal,
    Symbol,
    Operator,
    Colon,
    Dot,
    Tag,
    #[allow(unused)]
    Rank,
    Ctrl,
    Whitespace,
    Comment,
    EOF,
}

type Token = (Tag, usize, usize);

#[inline]
fn color(t: Tag) -> &'static str {
    use self::Tag::*;
    match t {
        Numeric => "\x1b[36m",     // cyan
        String => "\x1b[32m",      // green
        Literal => "",             // white
        Internal => "\x1b[1m",     // bold
        Symbol => "\x1b[35m",      // magenta
        Operator => "\x1b[31m",    // red
        Colon | Dot => "\x1b[33m", // yellow
        Tag | Rank => "\x1b[33m",  // yellow
        Ctrl => "\x1b[34m",        // blue
        Comment => COMMENT,        // italics
        Whitespace | EOF => "",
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
#[inline]
fn not_rendered(out: &mut Vec<Token>, start: usize, g: &str) {
    match g.find("--") {
        Some(i) => {
            if i > 0 {
                out.push((Tag::Whitespace, start, start + i));
            }

            out.push((Tag::Comment, start + i, start + g.len()));
        }
        None => out.push((Tag::Whitespace, start, start + g.len())),
    }
}

#[inline]
pub(crate) fn parse<'a>(src: &'a str, toks: &'a [(TokenTag, &'a str)]) -> Vec<Token> {
    let mut tokens = Vec::with_capacity(2 * toks.len());
    let base = src.as_ptr().addr();
    let b = src.as_bytes();

    let mut i = 0;
    let mut pos = 0;
    while i < toks.len() {
        let (tag, s) = toks[i];
        if tag == TokenTag::EOF {
            break;
        }
        let mut start = s.as_ptr().addr() - base;
        let mut end = start + s.len();
        if matches!(tag, TokenTag::String | TokenTag::Unicode) {
            let opener = b[start - 1];
            match tag {
                TokenTag::String => start -= 1,
                TokenTag::Unicode => start -= 2,
                _ => unsafe { std::hint::unreachable_unchecked() },
            }
            if opener == b'\'' && b.get(end) == Some(&b'\'') {
                end += 1;
            }
        }

        if pos != start {
            not_rendered(&mut tokens, pos, &src[pos..start]);
        }

        let new_tag = match tag {
            TokenTag::Number | TokenTag::Float | TokenTag::Radix => Tag::Numeric,
            TokenTag::String | TokenTag::Unicode => Tag::String,
            TokenTag::Literal => Tag::Literal,
            TokenTag::Symbol => Tag::Symbol,
            // TokenTag::Operator if s == "@" && i < toks.len() - 1 => {
            //     let begin = i;
            //     if matches!(toks[i + 1].0, TokenTag::Number | TokenTag::Float) {
            //         i += 1;
            //         let s = toks[i].1;
            //         end = s.as_ptr().addr() - base + s.len();
            //     }
            //     if i < toks.len() - 1 && matches!(toks[i + 1].0, TokenTag::Number | TokenTag::Float)
            //     {
            //         i += 1;
            //         let s = toks[i].1;
            //         end = s.as_ptr().addr() - base + s.len();
            //     }
            //
            //     if begin != i { Tag::Rank } else { Tag::Operator }
            // }
            TokenTag::Operator => Tag::Operator,
            TokenTag::Tab | TokenTag::Newline => Tag::Whitespace,
            TokenTag::OpenBracket => {
                // there's always newline + eof tokens
                unsafe { std::hint::assert_unchecked(i + 2 < toks.len()) }
                if toks[i + 1].0 == TokenTag::CloseBracket {
                    let s = toks[i].1;
                    let (_, e) = toks[i + 1];
                    if e.as_ptr().addr() - s.as_ptr().addr() != 1 {
                        Tag::Symbol
                    } else {
                        i += if toks[i + 2].0 == TokenTag::Literal { 2 } else { 1 };
                        let s = toks[i].1;
                        end = s.as_ptr().addr() - base + s.len();
                        Tag::Internal
                    }
                } else if toks[i + 2].0 == TokenTag::CloseBracket {
                    i += 2;
                    let s = toks[i].1;
                    end = s.as_ptr().addr() - base + s.len();
                    Tag::Tag
                } else {
                    Tag::Symbol
                }
            }
            TokenTag::CloseBracket => Tag::Symbol,
            TokenTag::Colon | TokenTag::Colons => Tag::Colon,
            TokenTag::Dot => Tag::Dot,
            _ => Tag::Ctrl,
        };

        pos = end;
        tokens.push((new_tag, start, end));
        i += 1;
    }

    if pos != src.len() {
        not_rendered(&mut tokens, pos, &src[pos..]);
    }
    tokens.push((Tag::EOF, 0, 0));
    tokens
}

#[inline(always)]
pub fn highlight(src: &str) -> String {
    let mut lx = Lexer::new_hl(src);
    _ = lx.tokenize();
    let src = lx.input();

    let tokens = parse(src, lx.tokens());
    let mut out = String::new();
    for &(tag, start, end) in &tokens {
        if tag == Tag::EOF {
            break;
        }

        draw(&mut out, color(tag), &src[start..end]);
    }
    out
}
