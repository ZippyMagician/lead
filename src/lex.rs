use std::iter::Peekable;
use std::str::CharIndices;

use crate::builtins::operators::Operator;
use crate::builtins::symbols::Symbol;
use crate::builtins::{OPERATORS, SYMBOLS};
use crate::utils::error::{Status, err};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    /// `15`, `_3`, `e4`, `7.2`
    Number,
    Float,
    Radix,
    /// `'hello world'`
    String,
    Unicode,
    /// `for`, `print`, `add`, etc.
    Literal,
    /// `+`, `=`, etc
    Symbol,
    /// `&`, `/`, etc
    Operator,
    /// `:`
    Colon,
    /// `::`
    // TODO: With instants preceeding this it's is also if right now. I could use this for some
    // other method instead, as it is distinct from `:` and lacks the overloading.
    Colons,
    /// `.`
    Dot,
    /// `{{`
    OpenCurly,
    /// `}}`
    CloseCurly,
    /// `(`
    OpenParen,
    /// `)`
    CloseParen,
    /// `[`
    OpenBracket,
    /// `]`
    CloseBracket,
    /// Literal newline
    Newline,
    /// Literal tab
    Tab,
    /// EOF
    EOF,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token<'a>(pub Tag, pub &'a str);

pub struct Lexer<'a> {
    input: &'a str,
    chars: Peekable<CharIndices<'a>>,
    line: usize,
    tokens: Vec<Token<'a>>,
}

macro_rules! tok {
    ($tag:ident, $slice:expr) => {
        Ok(Token(Tag::$tag, $slice))
    };
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        // See utils::generate_block
        let input = Box::leak(input.into());
        Self { input, chars: input.char_indices().peekable(), line: 0, tokens: Vec::new() }
    }

    // For `lead_cli::hl::highlight`
    pub fn new_hl(input: &'a str) -> Self {
        Self { input, chars: input.char_indices().peekable(), line: 0, tokens: Vec::new() }
    }

    #[inline(always)]
    pub fn input(&self) -> &'a str {
        self.input
    }

    #[inline(always)]
    fn next_if(&mut self, f: impl FnOnce(char) -> bool) -> Option<(usize, char)> {
        self.chars.next_if(|&(_, c)| f(c))
    }

    /// Entry function for tokenization
    #[inline]
    pub fn tokenize(&mut self) -> Status {
        while let Some(stat) = self.consume_token() {
            self.tokens.push(stat?);
        }
        self.tokens.push(Token(Tag::EOF, ""));
        Ok(())
    }

    #[inline(always)]
    pub fn tokens(&'a self) -> &'a [Token<'a>] {
        &self.tokens
    }

    #[inline]
    fn consume_token(&mut self) -> Option<Status<Token<'a>>> {
        let (start, chr) = loop {
            let (start, chr) = self.chars.next()?;
            if chr == '\n' || chr == '\t' || !chr.is_whitespace() {
                break (start, chr);
            }
        };
        Some(match chr {
            '_' | 'e' | '.' | '0'..='9' => self.maybe_number(chr, start, false),
            '\t' => tok!(Tab, &self.input[start..start + 1]),
            '\n' => {
                self.line += 1;
                tok!(Newline, &self.input[start..start + 1])
            }
            '-' if self.next_if(|c| c == '-').is_some() => Ok(self.skip_comment()?),
            c if c.is_ascii_punctuation() => self.maybe_builtin(c, start),
            'u' if self.next_if(|c| c == '\'').is_some() => {
                self.consume_string(Tag::Unicode, start + 1)
            }
            _ => self.consume_lit(chr, start),
            // _ => err!(Syntax, "Unrecognized token."),
        })
    }

    fn maybe_builtin(&mut self, chr: char, start: usize) -> Status<Token<'a>> {
        match chr {
            ':' if self.next_if(|c| c == ':').is_some() => {
                tok!(Colons, &self.input[start..start + 2])
            }
            ':' => tok!(Colon, &self.input[start..start + 1]),
            '\'' => self.consume_string(Tag::String, start),
            '`' => self.maybe_word(start),
            '{' => {
                if self.next_if(|c| c == '{').is_some() {
                    tok!(OpenCurly, &self.input[start..start + 2])
                } else {
                    self.consume_builtin(start)
                }
            }
            '}' => {
                if self.next_if(|c| c == '}').is_some() {
                    tok!(CloseCurly, &self.input[start..start + 2])
                } else {
                    self.consume_builtin(start)
                }
            }
            '(' => tok!(OpenParen, &self.input[start..start + 1]),
            ')' => tok!(CloseParen, &self.input[start..start + 1]),
            // FIXME: Support symbols '].', ']:'.
            // NOTE:  Must additionally updater parsing
            ']' => {
                // Look behind for tags
                if self.tokens.len() > 1
                    && !matches!(self.tokens[self.tokens.len() - 1].0, Tag::Colons)
                    && matches!(self.tokens[self.tokens.len() - 2], Token(Tag::Symbol, "["))
                {
                    let i = self.tokens.len() - 2;
                    self.tokens.get_mut(i).unwrap().0 = Tag::OpenBracket;
                } else if matches!(self.tokens.last(), Some(Token(Tag::Symbol, "["))) {
                    self.tokens.last_mut().unwrap().0 = Tag::OpenBracket;
                }
                tok!(CloseBracket, &self.input[start..start + 1])
            }
            _ => self.consume_builtin(start),
        }
    }

    #[inline]
    fn maybe_word(&mut self, start: usize) -> Status<Token<'a>> {
        if self.next_if(|c| c.is_ascii_alphabetic()).is_some() {
            let mut end = start + 2;
            while self.next_if(|c| c.is_ascii_alphabetic()).is_some() {
                end += 1;
            }
            tok!(String, &self.input[start + 1..end])
        } else {
            self.consume_builtin(start)
        }
    }

    #[inline]
    fn maybe_number(&mut self, chr: char, start: usize, seen_base: bool) -> Status<Token<'a>> {
        if chr == 'e' || chr == '.' {
            if let Some((_, c)) = self.chars.peek()
                && (c.is_ascii_digit() || chr == 'e' && *c == '_')
            {
                self.consume_number(chr, start, seen_base)
            } else if chr == '.' {
                tok!(Dot, &self.input[start..start + 1])
            } else {
                self.consume_lit(chr, start)
            }
        } else if chr == '_'
            && let Some((_, c)) = self.chars.peek()
            && !matches!(c, '0'..='9' | 'e' | '_')
            && Self::valid_lit_chr(*c)
        {
            self.consume_lit(chr, start)
        } else {
            self.consume_number(chr, start, seen_base)
        }
    }

    fn consume_number(&mut self, chr: char, start: usize, seen_base: bool) -> Status<Token<'a>> {
        let mut end = start + 1;
        let mut found_e = false;
        let mut found_decimals = 0;
        let mut found_signs = 0;
        match chr {
            '_' => found_signs = 1,
            'e' => {
                found_e = true;
                found_decimals = 1;
            }
            '.' => found_decimals = 1,
            _ => {}
        }

        while let Some((_, c)) = self.chars.peek() {
            match c {
                '.' if found_decimals == 0 || found_decimals == 1 && found_e => {
                    found_decimals += 1;
                }
                'e' if !found_e => {
                    found_e = true;
                }
                // Numbers are ascii, so this is fine
                '_' if (chr != 'e' || found_signs == 0)
                    && !self.input.as_bytes()[end - 1].is_ascii_digit() =>
                {
                    found_signs += 1;
                    if found_signs == 2 && !found_e {
                        if end - start == 1 {
                            self.chars.next();
                            end += 1;
                        }
                        break;
                    }
                }
                '_' if !seen_base && !found_e && found_decimals == 0 && found_signs == 0 => {
                    let radix = crate::utils::number::parse_number(&self.input[start..end])?;
                    if radix > u32::MAX as i64 || radix < 1 {
                        std::hint::cold_path();
                        return err!(Syntax, "Invalid numeric radix.");
                    }
                    self.chars.next();
                    let (i, head) = self
                        .next_if(|c| matches!(c, '0'..='9' | 'a'..='z' | 'A'..='Z'))
                        .ok_or_else(|| err!(Syntax, "Empty numeric base descriptor."; ?))?;
                    let mut end = i + head.len_utf8();
                    while let Some((_, c)) =
                        self.next_if(|c| matches!(c, '0'..='9' | 'a'..='z' | 'A'..='Z'))
                    {
                        end += c.len_utf8();
                    }
                    return tok!(Radix, &self.input[start..end]);
                }
                '0'..='9' => {}
                _ => break,
            }
            self.chars.next();
            end += 1;
        }

        if found_e || found_decimals > 0 || found_signs == end - start {
            tok!(Float, &self.input[start..end])
        } else {
            tok!(Number, &self.input[start..end])
        }
    }

    // Literals support UTF-8 characters
    #[inline(always)]
    fn valid_lit_chr(chr: char) -> bool {
        !chr.is_whitespace() && (!chr.is_ascii_punctuation() || chr == '_')
    }

    #[inline(always)]
    fn calculate_var_bounds(&mut self, chr: char, start: usize) -> (usize, usize) {
        let mut end = start + chr.len_utf8();
        while let Some((_, c)) = self.next_if(Self::valid_lit_chr) {
            end += c.len_utf8();
        }

        (start, end)
    }

    // The pass to convert matching symbols to built ins and operators occurs prior to execution
    fn consume_lit(&mut self, chr: char, start: usize) -> Status<Token<'a>> {
        let (start, end) = self.calculate_var_bounds(chr, start);
        tok!(Literal, &self.input[start..end])
    }

    fn consume_string(&mut self, tag: Tag, start: usize) -> Status<Token<'a>> {
        let mut lines = 0;
        let mut end = start + 2; // start is `'`, end is `'`
        let mut prev = '\'';
        for (_, chr) in self.chars.by_ref() {
            match chr {
                '\'' if prev != '\\' => break,
                '\n' => lines += 1,
                _ => {}
            }
            prev = chr;
            end += chr.len_utf8();
        }

        self.line += lines;
        Ok(Token(tag, &self.input[start + 1..end - 1]))
    }

    // Symbols are one character, possibly with a colon or period following it.
    fn consume_builtin(&mut self, start: usize) -> Status<Token<'a>> {
        let mut end = start + 1;
        if self
            .next_if(|chr| {
                (chr == ':' || chr == '.')
                    && (SYMBOLS.contains(&self.input[start..end + 1].as_bytes())
                        || OPERATORS.contains(&self.input[start..end + 1].as_bytes()))
            })
            .is_some()
        {
            // symbols and operators are ascii
            end += 1;
        }

        if Operator::get_operator(&self.input[start..end]).is_some() {
            tok!(Operator, &self.input[start..end])
        } else if Symbol::get_symbol(&self.input[start..end]).is_some() {
            tok!(Symbol, &self.input[start..end])
        } else {
            err!(Syntax, "Unrecognized builtin.")
        }
    }

    fn skip_comment(&mut self) -> Option<Token<'a>> {
        for (start, tok) in self.chars.by_ref() {
            if tok == '\n' {
                self.line += 1;
                return Some(Token(Tag::Newline, &self.input[start..start + 1]));
            }
        }

        None // End of file
    }
}
