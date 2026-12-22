use std::fmt::{self, Debug, Display};
use std::iter::Peekable;
use std::slice::Iter;

use crate::builtins::operators::{self, Operator};
use crate::builtins::symbols;
use crate::function::{Callable, Function};
use crate::lex::{Token, TokenTag};
use crate::scope::{OPS_DEFINED, Scope, ScopeInternal, mstat};
use crate::types::Type;
use crate::types::list::{Array, List};
use crate::types::scalar::{self, Boxed, Scalar};
use crate::utils::error::{Status, err};
use crate::utils::number::*;
use crate::utils::{Arena, escape_str, generate_block, generate_callable};

use rustc_hash::FxHashMap;

#[derive(Clone)]
#[repr(C, u8)]
pub enum Assignment<'a> {
    Literal(&'a str),
    Accessor(AccessorHead<'a>, Vec<&'a str>),
    Internal(&'a str),
    // With better parsing could be generic `Assignment`
    Destruct(Vec<&'a str>),
}

#[derive(Clone, Copy)]
#[repr(C, u8)]
pub enum AccessorHead<'a> {
    Literal(&'a str),
    Internal(&'a str),
}

#[derive(Clone)]
#[repr(C, u8)]
pub enum OpHead<'a> {
    Operator(Operator),
    Callable(std::rc::Rc<Callable>),
    Assigned(Assignment<'a>), // Never `Destruct`
}

#[derive(Clone, Default)]
#[repr(C, u8)]
pub enum Node<'a> {
    /// Primitive `Type`
    Type(Type),
    /// Literal identifier (variable)
    Literal(&'a str),
    /// Internal identifier
    LiteralInternal(&'a str),
    /// Tag (bracketed word/symbol)
    Tag(Token<'a>),
    /// Map
    Map(Vec<(&'a str, Vec<Node<'a>>)>),
    /// Accessor
    Accessor(AccessorHead<'a>, Vec<&'a str>),
    /// Any function
    Function(Function),
    /// Block left operand (`xx`)
    BlockOpL,
    /// Block right operand (`yy`)
    BlockOpR,
    /// Parenthesized group of nodes
    Group(Vec<Node<'a>>),
    /// Operator waiting to be passed arguments
    MonadicOp(OpHead<'a>),
    DyadicOp(OpHead<'a>),
    /// Full operator
    Op(OpHead<'a>, Box<Node<'a>>, Box<Option<Node<'a>>>),
    /// Raw colon identifier
    Colon,
    /// Assignment
    Assign {
        head: Assignment<'a>,
        body: Vec<Node<'a>>,
    },
    /// If conditional
    If {
        cond: Box<Node<'a>>,
        body: Vec<Node<'a>>,
        otherwise: Vec<Node<'a>>,
    },
    /// Lazily evaluated node -- for returning from definitions
    Lazy(Box<Node<'a>>),
    /// New line
    #[default]
    Line,
    // Yield two nodes at once
    Two(Box<Node<'a>>, Box<Node<'a>>),
}

impl<'a> Node<'a> {
    #[inline]
    pub(crate) fn two(a: Node<'a>, b: Node<'a>) -> Self {
        Self::Two(a.into(), b.into())
    }
}

#[derive(Hash, PartialEq, Eq)]
enum OpKey<'a> {
    Lit(&'a str),
    Int(&'a str),
    Acc(&'static str),
}

fn acc_key(head: &AccessorHead, body: &[&str]) -> &'static str {
    use std::fmt::Write;
    let mut s = String::new();
    let _ = write!(s, "{head}");
    for b in body {
        let _ = write!(s, ".{b}");
    }
    mstat(&s)
}

pub struct Parser<'a> {
    nodes: Vec<Node<'a>>,
    orig: &'a [Token<'a>],
    tokens: Peekable<Iter<'a, Token<'a>>>,

    // State
    buf: Vec<&'a str>,
    buf2: Vec<Node<'a>>,
    i: usize,
    upto_store: Vec<TokenTag>,
    ops_store: FxHashMap<OpKey<'a>, u8>,
    in_assign: bool,
    ops: u8,
    arena: Arena,
    scope: Scope,
}

impl<'a> Parser<'a> {
    #[inline]
    pub fn new(arena: Arena, scope: Scope, l: &'a [Token<'a>]) -> Self {
        Self {
            nodes: vec![],
            orig: l,
            tokens: l.iter().peekable(),
            buf: vec![],
            buf2: vec![],
            i: 0,
            upto_store: vec![],
            ops_store: FxHashMap::default(),
            in_assign: false,
            ops: 0,
            arena,
            scope,
        }
    }

    #[inline]
    pub fn reset_with(&mut self, l: &'a [Token<'a>]) {
        self.tokens = l.iter().peekable();
        self.orig = l;
        self.i = 0;
        self.buf.clear();
        self.buf2.clear();
        self.in_assign = false;
        self.ops = 0;
    }

    #[inline(always)]
    fn unpack_node(nodes: &mut Vec<Node<'a>>, node: Status<Node<'a>>) -> Status {
        match node {
            Ok(Node::Two(l, r)) => {
                nodes.push(*l);
                nodes.push(*r);
            }
            Ok(node) => nodes.push(node),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    #[inline]
    pub fn parse(&mut self) -> Status {
        while let Some(token) = self.tokens.next() {
            self.i += 1;
            match self.consume_node(token) {
                None => break,
                Some(status) => Self::unpack_node(&mut self.nodes, status)?,
            }
        }
        self.nodes.push(Node::Line);
        self.second_pass()?;
        Ok(())
    }

    #[inline(always)]
    pub fn nodes(&mut self) -> Vec<Node<'a>> {
        std::mem::take(&mut self.nodes)
    }

    #[inline(always)]
    pub fn borrow_nodes(&self) -> &[Node<'a>] {
        &self.nodes
    }

    pub fn consume_node(&mut self, t: &'a Token<'a>) -> Option<Status<Node<'a>>> {
        use TokenTag::*;

        Some(match t.0 {
            Number => self.consume_primitive_num(t),
            Float => self.consume_primitive_num(t),
            Radix => self.consume_primitive_num(t),
            String => self.consume_primitive_string(t.1),
            Symbol if t.1 == "[" => self.maybe_assign_destruct(),
            Symbol | CloseBracket => {
                let f = symbols::Symbol::get_symbol(t.1).unwrap().getfn();
                Ok(Node::Function(f))
            }
            // separate first numbers for rank
            Operator if t.1 == "@" => {
                let mut v = vec![];
                let mut floats = false;
                for _ in 0..2 {
                    if let Some(t) = self
                        .tokens
                        .next_if(|&(t, _)| *t == TokenTag::Number || *t == TokenTag::Float)
                    {
                        floats = floats || t.0 == TokenTag::Float;
                        v.push(t);
                    }
                }

                let o = operators::Operator::get_operator(t.1).unwrap();
                if v.len() > 0 {
                    Self::parse_nums(v, floats)
                        .map(|t| Node::Two(Node::DyadicOp(OpHead::Operator(o)).into(), t.into()))
                } else {
                    Ok(Node::DyadicOp(OpHead::Operator(o)))
                }
            }
            Operator => {
                let o = operators::Operator::get_operator(t.1).unwrap();
                if o.is_monadic() {
                    Ok(Node::MonadicOp(OpHead::Operator(o)))
                } else {
                    Ok(Node::DyadicOp(OpHead::Operator(o)))
                }
            }
            Literal => self.maybe_accessor(AccessorHead::Literal(t.1)),
            Newline | CloseParen | Tab => Ok(Node::Line),
            OpenBracket => self.maybe_tag(t.1),
            OpenParen => self.consume_group(),
            OpenCurly => self.consume_block(TokenTag::CloseCurly),
            Colon => self.maybe_assign(),
            EOF => return None,
            _ => err!(Syntax, format!("Unexpected token {:?}.", t.1)),
        })
    }

    fn maybe_tag(&mut self, start: &'a str) -> Status<Node<'a>> {
        let sym = symbols::Symbol::get_symbol("[").unwrap().getfn();

        // A bit of a hack, but whatever
        if let Some(next) =
            self.tokens.next_if(|(t, _)| *t != TokenTag::CloseParen && *t != TokenTag::CloseCurly)
        {
            self.i += 1;
            match next {
                (TokenTag::CloseBracket, end)
                    if end.as_ptr().addr() - start.as_ptr().addr() == 1 =>
                {
                    self.consume_internal()
                }
                (TokenTag::Newline, _) => Ok(Node::two(Node::Function(sym), Node::Line)),
                (t, tag)
                    if *t != TokenTag::CloseBracket
                        && self.next_if(TokenTag::CloseBracket).is_some() =>
                {
                    self.i += 1;
                    self.consume_tag(*t, tag)
                }
                next => {
                    if let Some(next) = self.consume_node(next) {
                        Ok(Node::two(Node::Function(sym), self.handle_literal(next?)?))
                    } else {
                        Ok(Node::Function(sym))
                    }
                }
            }
        } else {
            Ok(Node::Function(sym))
        }
    }

    fn maybe_assign_destruct(&mut self) -> Status<Node<'a>> {
        let sym = symbols::Symbol::get_symbol("[").unwrap().getfn();
        let start = self.i;
        if let (TokenTag::Literal, n) = &self.orig[self.i] {
            self.buf.push(*n);
        } else if TokenTag::Colon == self.orig[self.i].0 {
            self.buf.push("");
            self.i -= 1; // hack
        } else {
            return Ok(Node::Function(sym));
        }

        let mut valid = true;
        while self.i < self.orig.len() - 2 {
            if self.orig[self.i + 1].0 == TokenTag::Colon {
                match &self.orig[self.i + 2] {
                    (TokenTag::Literal, n) => {
                        self.i += 2;
                        self.buf.push(*n);
                    }
                    (TokenTag::CloseBracket, _) => {
                        self.i += 2;
                        self.buf.push("");
                        break;
                    }
                    (TokenTag::Colon, _) => {
                        self.i += 1;
                        self.buf.push("");
                    }
                    _ => {
                        valid = false;
                        break;
                    }
                }
            } else if self.orig[self.i + 1].0 == TokenTag::CloseBracket {
                self.i += 1;
                break;
            } else {
                valid = false;
                break;
            }
        }

        let trailing_colon =
            self.i < self.orig.len() - 1 && self.orig[self.i + 1].0 == TokenTag::Colon;
        if !valid || !trailing_colon {
            // invalid
            self.i = start;
            let x = unsafe { *self.buf.get_unchecked(0) };
            self.buf.clear();
            Ok(Node::Two(
                Node::Function(sym).into(),
                if trailing_colon {
                    // assignment
                    self.consume_assign(x, false)?
                } else {
                    // bare literal
                    self.handle_literal(Node::Literal(x))?
                }
                .into(),
            ))
        } else {
            // valid
            self.i += 2; // colon + next char
            for _ in start..self.i {
                self.tokens.next();
            }
            let assign = Assignment::Destruct(self.buf.drain(..).collect());
            self.consume_assign_generic(assign)
        }
    }

    fn maybe_assign(&mut self) -> Status<Node<'a>> {
        if self.nodes.is_empty() {
            return Ok(Node::Colon);
        }

        let top = unsafe { self.nodes.pop().unwrap_unchecked() };
        match top {
            Node::Literal(s) => self.consume_assign(s, false),
            Node::LiteralInternal(s) => self.consume_assign(s, true),
            Node::Tag(_) | Node::Function(_) | Node::If { .. } | Node::Line | Node::Colon => {
                err!(Syntax, "Invalid use of colon")
            }
            Node::Accessor(head, body) => {
                self.consume_assign_generic(Assignment::Accessor(head, body))
            }
            Node::MonadicOp(OpHead::Assigned(a)) => self.consume_assign_generic(a),
            Node::DyadicOp(OpHead::Assigned(a)) => self.consume_assign_generic(a),
            _ => self.consume_if(top),
        }
    }

    fn maybe_accessor(&mut self, head: AccessorHead<'a>) -> Status<Node<'a>> {
        // TODO: Support variadic accessing?
        while self.next_if(TokenTag::Dot).is_some() {
            self.i += 1;
            let Some(&(_, lit)) = self.next_if(TokenTag::Literal) else {
                return err!(Syntax, "Empty accessor");
            };
            self.i += 1;
            self.buf.push(lit);
        }
        if self.buf.is_empty() {
            match head {
                AccessorHead::Literal(head) => self.handle_literal(Node::Literal(head)),
                AccessorHead::Internal(head) => self.handle_literal(Node::LiteralInternal(head)),
            }
        } else {
            let build = self.buf.drain(..).collect();
            self.handle_literal(Node::Accessor(head, build))
        }
    }

    fn handle_literal(&mut self, head: Node<'a>) -> Status<Node<'a>> {
        match head {
            Node::Literal("xx") => {
                self.ops |= 1;
                Ok(Node::BlockOpL)
            }
            Node::Literal("yy") => {
                self.ops |= 3;
                Ok(Node::BlockOpR)
            }
            Node::Literal(l) => match self.op_arity(l) {
                Some(1) => Ok(Node::MonadicOp(OpHead::Assigned(Assignment::Literal(l)))),
                Some(2) => Ok(Node::DyadicOp(OpHead::Assigned(Assignment::Literal(l)))),
                _ => Ok(Node::Literal(l)),
            },
            Node::LiteralInternal(l) => match self.op_arity_internal(l) {
                Some(1) => Ok(Node::MonadicOp(OpHead::Assigned(Assignment::Internal(l)))),
                Some(2) => Ok(Node::DyadicOp(OpHead::Assigned(Assignment::Internal(l)))),
                _ => Ok(Node::LiteralInternal(l)),
            },
            Node::Accessor(head, body) => match self.op_arity_accessor(&head, &body) {
                Some(1) => Ok(Node::MonadicOp(OpHead::Assigned(Assignment::Accessor(head, body)))),
                Some(2) => Ok(Node::DyadicOp(OpHead::Assigned(Assignment::Accessor(head, body)))),
                _ => Ok(Node::Accessor(head, body)),
            },
            node => Ok(node),
        }
    }

    fn consume_primitive_num(&mut self, s: &'a Token<'a>) -> Status<Node<'a>> {
        let mut floats = s.0 == TokenTag::Float;
        let mut tokens = vec![s];
        while let Some(tok) = self
            .tokens
            .next_if(|(t, _)| matches!(t, TokenTag::Number | TokenTag::Float | TokenTag::Radix))
        {
            self.i += 1;
            tokens.push(tok);
            if !floats && tok.0 == TokenTag::Float {
                std::hint::cold_path();
                floats = true;
            }
        }

        Self::parse_nums(tokens, floats)
    }

    #[inline]
    fn parse_nums(tokens: Vec<&'a Token<'a>>, floats: bool) -> Status<Node<'a>> {
        if floats {
            if tokens.len() == 1 {
                Ok(Node::Type(Array::scalar(parse_float(tokens[0].1)?).into()))
            } else {
                unsafe {
                    Array::try_alloc_iter(
                        &[tokens.len()],
                        tokens.iter().map(|(tag, s)| match tag {
                            TokenTag::Number => parse_float(s),
                            TokenTag::Float => parse_float(s),
                            TokenTag::Radix => parse_radix(s)?.to_float(),
                            _ => std::hint::unreachable_unchecked(),
                        }),
                    )
                    .map(|n| Node::Type(List::Doubles(n).into()))
                }
            }
        } else if tokens.len() == 1 && tokens[0].0 == TokenTag::Number {
            Ok(Node::Type(Array::<i64>::scalar(parse_number(tokens[0].1)?).into()))
        } else if tokens.len() == 1 {
            Ok(Node::Type(Array::<i64>::scalar(parse_radix(tokens[0].1)?).into()))
        } else {
            unsafe {
                Array::<i64>::try_alloc_iter(
                    &[tokens.len()],
                    tokens.iter().map(|(tag, s)| match tag {
                        TokenTag::Number => parse_number(s),
                        TokenTag::Radix => parse_radix(s),
                        _ => std::hint::unreachable_unchecked(),
                    }),
                )
                .map(|n| Node::Type(List::Integers(n).into()))
            }
        }
    }

    #[inline]
    fn block_op_arity(&self, body: &[Node<'a>]) -> Option<u8> {
        match body {
            [Node::MonadicOp(OpHead::Callable(_))] => Some(1),
            [Node::DyadicOp(OpHead::Callable(_))] => Some(2),
            [Node::Literal(l)] => self.op_arity(l),
            [Node::LiteralInternal(l)] => self.op_arity_internal(l),
            [Node::Accessor(head, rest)] => self.op_arity_accessor(head, rest),
            _ => None,
        }
    }

    fn op_arity(&self, name: &str) -> Option<u8> {
        if !OPS_DEFINED.get() {
            return None;
        }

        self.ops_store
            .get(&OpKey::Lit(name))
            .copied()
            .or_else(|| self.scope.borrow().op_arity(name))
    }

    fn op_arity_internal(&self, name: &str) -> Option<u8> {
        if !OPS_DEFINED.get() {
            return None;
        }

        self.scope.borrow().internals.borrow().op_arity(name)
    }

    fn op_arity_accessor(&self, head: &AccessorHead<'a>, body: &[&'a str]) -> Option<u8> {
        if !OPS_DEFINED.get() {
            return None;
        }

        let cached = (!self.ops_store.is_empty())
            .then(|| self.ops_store.get(&OpKey::Acc(acc_key(head, body))).copied())
            .flatten();

        cached.or_else(|| match head {
            AccessorHead::Literal(l) => {
                let s = self.scope.borrow();
                s.with(l, |t| {
                    t.as_map()?.get_into(&body[0], &body[1..])?.as_function().map(|f| f.op_arity())
                })?
                .ok()?
            }
            AccessorHead::Internal(l) => {
                let s = self.scope.borrow();
                let it = s.internals.borrow();
                let map = it.get(l).ok()?.as_map().ok()?;
                map.get_into(&body[0], &body[1..])
                    .ok()?
                    .as_function()
                    .ok()
                    .and_then(|f| f.op_arity())
            }
        })
    }

    fn consume_primitive_string(&mut self, t: &'a str) -> Status<Node<'a>> {
        // let mut strings = vec![t];
        self.buf.push(t);
        while let Some((_, s)) = self.next_if(TokenTag::String) {
            self.i += 1;
            self.buf.push(s);
        }

        if self.buf.len() == 1 {
            let x = unsafe { *self.buf.get_unchecked(0) };
            self.buf.clear();
            let escaped = escape_str(x);
            Ok(Node::Type(List::string(&escaped).into()))
        } else {
            Ok(Node::Type(
                Array::<Boxed>::from_vec(
                    self.buf
                        .drain(..)
                        .map(|s| {
                            let escaped = escape_str(s);
                            scalar::boxed(&self.arena, List::string(&escaped))
                        })
                        .collect::<Status<std::rc::Rc<[Boxed]>>>()?,
                )
                .into(),
            ))
        }
    }

    fn consume_assign(&mut self, head: &'a str, is_internal: bool) -> Status<Node<'a>> {
        let mut in_assign = true;
        std::mem::swap(&mut in_assign, &mut self.in_assign);
        let mut body = self.consume_upto_tag(TokenTag::Newline)?;
        std::mem::swap(&mut in_assign, &mut self.in_assign);

        if !is_internal && let Some(a) = self.block_op_arity(&body) {
            // OPS_DEFINED.with(|d| d.write(true));
            self.ops_store.insert(OpKey::Lit(head), a);
            match body.pop().unwrap() {
                Node::MonadicOp(OpHead::Callable(c)) => {
                    body.push(Node::Function(Function::Callable(c, Default::default())))
                }
                Node::DyadicOp(OpHead::Callable(c)) => {
                    body.push(Node::Function(Function::Callable(c, Default::default())))
                }
                node => body.push(node),
            }
        } else if OPS_DEFINED.get() {
            self.ops_store.insert(if is_internal { OpKey::Int(head) } else { OpKey::Lit(head) }, 0);
        }
        Ok(Node::Assign {
            head: if is_internal { Assignment::Internal(head) } else { Assignment::Literal(head) },
            body,
        })
    }

    fn consume_assign_generic(&mut self, head: Assignment<'a>) -> Status<Node<'a>> {
        let mut in_assign = true;
        std::mem::swap(&mut in_assign, &mut self.in_assign);
        let mut body = self.consume_upto_tag(TokenTag::Newline)?;
        std::mem::swap(&mut in_assign, &mut self.in_assign);

        if !matches!(head, Assignment::Destruct(_)) {
            if self.block_op_arity(&body).is_some() {
                match body.pop().unwrap() {
                    Node::MonadicOp(OpHead::Callable(c)) => {
                        body.push(Node::Function(Function::Callable(c, Default::default())))
                    }
                    Node::DyadicOp(OpHead::Callable(c)) => {
                        body.push(Node::Function(Function::Callable(c, Default::default())))
                    }
                    node => body.push(node),
                }
            } else if OPS_DEFINED.get() {
                self.ops_store.insert(
                    match &head {
                        Assignment::Literal(l) => OpKey::Lit(l),
                        Assignment::Accessor(head, body) => OpKey::Acc(acc_key(head, body)),
                        Assignment::Internal(l) => OpKey::Int(l),
                        _ => unreachable!(),
                    },
                    0,
                );
            }
        }
        Ok(Node::Assign { head, body })
    }

    fn consume_if(&mut self, mut cond: Node<'a>) -> Status<Node<'a>> {
        let body = self.consume_upto(|n| matches!(n, Node::Line))?;
        let otherwise = self.consume_upto(|n| matches!(n, Node::Line))?;
        // Unwrap singleton conditions
        if let Node::Group(g) = &mut cond
            && g.len() == 1
        {
            cond = std::mem::take(&mut g[0]);
        }
        Ok(Node::Two(Node::If { cond: cond.into(), body, otherwise }.into(), Node::Line.into()))
    }

    fn consume_tag(&mut self, ident: TokenTag, tag: &'a str) -> Status<Node<'a>> {
        if ident == TokenTag::Symbol && tag == "{" {
            // block: [{] x + y
            self.consume_block(TokenTag::Newline)
        } else if ident == TokenTag::Colon {
            // map: [:] { a: 1; b: 2 }
            self.consume_map()
        } else {
            Ok(Node::Tag((ident, tag)))
        }
    }

    #[inline]
    fn consume_internal(&mut self) -> Status<Node<'a>> {
        if let Some((_, lit)) = self.next_if(TokenTag::Literal) {
            self.i += 1;
            self.maybe_accessor(AccessorHead::Internal(lit))
        } else {
            err!(Syntax, "Invalid use of internal indicator.")
        }
    }

    #[inline]
    fn consume_group(&mut self) -> Status<Node<'a>> {
        let nodes = self.consume_upto_tag(TokenTag::CloseParen)?;
        self.tokens.next(); // consume_upto does not consume the closing token
        self.i += 1;
        Ok(Node::Group(nodes))
    }

    #[inline]
    fn consume_block(&mut self, end: TokenTag) -> Status<Node<'a>> {
        // Blocks contain the child scope, and these can mutate parent block
        let mut child = ScopeInternal::child(self.scope.clone());
        let mut ops = 0;
        child.borrow_mut().mutate_parent = true;
        std::mem::swap(&mut self.scope, &mut child);
        std::mem::swap(&mut self.ops, &mut ops);
        let nodes = self.consume_upto_tag(end)?;
        std::mem::swap(&mut self.scope, &mut child);
        std::mem::swap(&mut self.ops, &mut ops);
        if !self.scope.borrow().mutate_parent {
            // top level scope is not mutable
            child.borrow_mut().mutate_parent = false;
        }
        if end != TokenTag::Newline {
            self.tokens.next();
            self.i += 1;
        }

        match ops {
            2.. => Ok(Node::DyadicOp(OpHead::Callable(generate_callable(nodes, child, 2)))),
            1 => Ok(Node::MonadicOp(OpHead::Callable(generate_callable(nodes, child, 1)))),
            _ => Ok(Node::Function(generate_block(nodes, child))),
        }
    }

    #[inline]
    fn consume_map(&mut self) -> Status<Node<'a>> {
        if self.tokens.next_if(|(t, c)| *t == TokenTag::Symbol && *c == "{").is_none() {
            return err!(Syntax, "Expected '{'");
        }

        self.i += 1;
        let mut body = Vec::new();
        while let Some(tok) = self.tokens.next_if(|(t, c)| *t != TokenTag::Symbol || *c != "}") {
            self.i += 1;
            if let (TokenTag::Literal, name) = tok {
                if self.tokens.next_if(|(t, _)| *t == TokenTag::Colon).is_none() {
                    return err!(Syntax, "Expected ':'");
                }
                self.i += 1;
                let mut nodes = Vec::new();
                std::mem::swap(&mut nodes, &mut self.nodes);
                while let Some(tok) =
                    self.tokens.next_if(|(t, c)| *t != TokenTag::Symbol || *c != ";" && *c != "}")
                {
                    self.i += 1;
                    match self.consume_node(tok) {
                        None => break,
                        Some(node) => Self::unpack_node(&mut self.nodes, node)?,
                    }
                }
                self.tokens.next_if(|(_, c)| *c == ";");
                self.second_pass()?;
                std::mem::swap(&mut nodes, &mut self.nodes);
                body.push((*name, nodes));
            } else {
                return err!(Syntax, "Unexpected token in map");
            }
        }
        self.tokens.next();
        self.i += 1;

        Ok(Node::Map(body))
    }

    #[inline]
    fn next_if(&mut self, n: TokenTag) -> Option<&'a Token<'a>> {
        self.tokens.next_if(|(t, _)| *t == n)
    }

    // Swaps nodes temporarily to support certain parsing
    #[inline]
    fn consume_upto_tag(&mut self, tag: TokenTag) -> Status<Vec<Node<'a>>> {
        self.upto_store.push(tag);
        let mut nodes = Vec::new();
        std::mem::swap(&mut nodes, &mut self.nodes);
        // If we are looking for a newline, it is a definition, which groups and blocks can override
        // the one line restriction.
        while let Some(tok) = self.tokens.next_if(|(t, _)| {
            self.upto_store
                .iter()
                .all(|g| *g == TokenTag::Newline && tag != TokenTag::Newline || *g != *t)
        }) {
            self.i += 1;
            match self.consume_node(tok) {
                None => break,
                Some(node) => Self::unpack_node(&mut self.nodes, node)?,
            }
        }
        self.upto_store.pop();
        if !self.in_assign || self.block_op_arity(&self.nodes).is_none() {
            self.second_pass()?;
        }
        std::mem::swap(&mut nodes, &mut self.nodes);
        Ok(nodes)
    }

    #[inline]
    fn consume_upto(&mut self, check: impl Fn(&Node<'a>) -> bool) -> Status<Vec<Node<'a>>> {
        let mut nodes = Vec::new();
        std::mem::swap(&mut nodes, &mut self.nodes);
        while let Some(tok) =
            self.tokens.next_if(|(t, _)| self.upto_store.last().is_none_or(|g| *g != *t))
        {
            self.i += 1;
            match self.consume_node(tok) {
                None => break,
                Some(node) => Self::unpack_node(&mut self.nodes, node)?,
            }
            if self.nodes.is_empty()
                || check(unsafe { self.nodes.get_unchecked(self.nodes.len() - 1) })
            {
                self.nodes.pop();
                break;
            }
        }
        self.second_pass()?;
        std::mem::swap(&mut nodes, &mut self.nodes);
        Ok(nodes)
    }

    fn second_pass(&mut self) -> Status {
        let mut i = 0;
        'outer: while i < self.nodes.len() {
            let node = &self.nodes[i];
            match node {
                // Unwrap singleton conditions
                Node::Group(g) if g.is_empty() => {}
                Node::Group(g) if g.len() == 1 => {
                    let Node::Group(mut g) = std::mem::take(&mut self.nodes[i]) else {
                        unsafe { std::hint::unreachable_unchecked() }
                    };
                    self.nodes[i] = std::mem::take(&mut g[0]);
                }
                Node::Group(g) => {
                    for j in 1..g.len() {
                        if !matches!(g[j], Node::Line) {
                            i += 1;
                            continue 'outer;
                        }
                    }
                    let Node::Group(mut g) = std::mem::take(&mut self.nodes[i]) else {
                        unsafe { std::hint::unreachable_unchecked() }
                    };
                    self.nodes[i] = std::mem::take(&mut g[0]);
                }
                // Apply to the partial operator expressions
                Node::MonadicOp(_) => {
                    if i == 0 {
                        return err!(Syntax, "Missing operator parameter.");
                    }
                    let last = self.nodes.remove(i - 1);
                    let Node::MonadicOp(o) = std::mem::take(&mut self.nodes[i - 1]) else {
                        unsafe { std::hint::unreachable_unchecked() }
                    };

                    self.nodes[i - 1] = Node::Op(o, Box::new(last), Box::new(None));
                    i -= 1;
                }
                Node::DyadicOp(_) => {
                    if i == 0 || i == self.nodes.len() - 1 {
                        return err!(Syntax, "Missing operator parameter.");
                    }
                    let mut last = self.nodes.remove(i - 1);
                    let mut next = self.nodes.remove(i);
                    // Swap dyadic operand arguments
                    if let Node::MonadicOp(OpHead::Operator(o)) = next
                        && o.get_name() == b"`"
                    {
                        next = self.nodes.remove(i);
                        std::mem::swap(&mut last, &mut next);
                    }

                    let Node::DyadicOp(o) = std::mem::take(&mut self.nodes[i - 1]) else {
                        unsafe { std::hint::unreachable_unchecked() }
                    };
                    self.nodes[i - 1] = Node::Op(o, Box::new(last), Box::new(Some(next)));
                    i -= 1;
                }
                _ => {}
            }

            i += 1;
        }

        // Early return
        if !Self::should_pass(&self.nodes) {
            Ok(())
        } else {
            self.third_pass()
        }
    }

    #[inline(always)]
    fn third_pass(&mut self) -> Status {
        let out = &mut self.buf2;
        out.clear();
        std::mem::swap(&mut self.nodes, out);
        // "Second" second pass to evaluate instant expressions.
        while !out.is_empty() {
            let node = out.pop().unwrap();
            let right = if !Self::is_fn(self.nodes.last()) && Self::is_const(&node) {
                Self::unwrap(node)
            } else {
                self.nodes.push(node);
                continue;
            };

            let b = match out.pop() {
                Some(Node::Function(Function::Builtin(builtin))) => builtin,
                Some(node) => {
                    self.nodes.push(Node::Type(right));
                    out.push(node);
                    continue;
                }
                None => {
                    self.nodes.push(Node::Type(right));
                    break;
                }
            };
            let left = match out.pop() {
                Some(node) if Self::is_const(&node) => Self::unwrap(node),
                Some(node) if !Self::is_fn(Some(&node)) => {
                    self.nodes.push(Node::Type(right));
                    self.nodes.push(Node::Function(Function::Builtin(b)));
                    self.nodes.push(node);
                    continue;
                }
                Some(node) => {
                    out.push(node);
                    out.push(Node::Type(b.monadic_call(&self.arena, &self.scope, right)?));
                    continue;
                }
                None => {
                    self.nodes.push(Node::Type(b.monadic_call(&self.arena, &self.scope, right)?));
                    break;
                }
            };

            out.push(Node::Type(b.dyadic_call(&self.arena, &self.scope, left, right)?));
        }

        self.nodes.reverse();
        Ok(())
    }

    #[inline]
    fn is_const(n: &Node<'a>) -> bool {
        matches!(n, Node::Type(_))
    }

    #[inline]
    fn should_pass(nodes: &[Node<'a>]) -> bool {
        nodes
            .windows(2)
            .any(|w| matches!(w[0], Node::Function(Function::Builtin(_))) && Self::is_const(&w[1]))
    }

    #[inline]
    fn is_fn(node: Option<&Node<'a>>) -> bool {
        matches!(
            node,
            Some(Node::Function(_) | Node::Op(_, _, _) | Node::BlockOpL | Node::BlockOpR)
        )
    }

    // SAFETY: Caller must ensure within bounds
    #[inline]
    fn unwrap(node: Node<'a>) -> Type {
        match node {
            Node::Type(t) => t,
            _ => unreachable!(),
        }
    }
}

impl<'a> fmt::Display for AccessorHead<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(l) => write!(f, "{l}"),
            Self::Internal(l) => write!(f, "[]{l}"),
        }
    }
}

impl<'a> fmt::Display for OpHead<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operator(o) => write!(f, "{}", unsafe { str::from_utf8_unchecked(o.get_name()) }),
            Self::Callable(c) => write!(f, "{c}"),
            Self::Assigned(a) => write!(f, "{a}"),
        }
    }
}

impl<'a> fmt::Display for Assignment<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(l) => write!(f, "{l}"),
            Self::Internal(l) => write!(f, "[]{l}"),
            Self::Accessor(h, b) => {
                write!(f, "{h}")?;
                for i in b {
                    write!(f, ".{i}")?;
                }
                Ok(())
            }
            Self::Destruct(v) => {
                write!(f, "[{}", v[0])?;
                for i in v.iter().skip(1) {
                    write!(f, ":{i}")?;
                }
                write!(f, "]")
            }
        }
    }
}

impl<'a> Debug for Node<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Type(t) => write!(f, "Type::{t:?}"),
            Node::Literal(l) => write!(f, "Lit({l})"),
            Node::BlockOpL => write!(f, "Lit(xx)"),
            Node::BlockOpR => write!(f, "Lit(yy)"),
            Node::LiteralInternal(l) => write!(f, "Internal([]{l})"),
            Node::Function(_) => write!(f, "Function"),
            Node::MonadicOp(_) => write!(f, "Adverb"),
            Node::DyadicOp(_) => write!(f, "Conjunction"),
            Node::Op(_, l, r) => write!(f, "({l:?}) Op ({r:?})"),
            Node::Line => write!(f, "NL"),
            Node::Tag(t) => write!(f, "[{t:?}]"),
            Node::Group(g) => write!(f, "({g:?})"),
            Node::If { cond, body, otherwise } => {
                write!(f, "IF({cond:?}){{{{{body:?}}}}}ELSE{{{{{otherwise:?}}}}}")
            }
            Node::Assign { head, body } => {
                write!(f, "{head} : {body:?}",)
            }
            Node::Map(keys) => write!(f, "Map({keys:?})"),
            Node::Accessor(head, body) => {
                write!(f, "{head}")?;
                for item in body {
                    write!(f, ".{item}")?;
                }
                Ok(())
            }
            Node::Colon => write!(f, "Colon"),
            Node::Lazy(n) => write!(f, "Lazy({n:?})"),
            Node::Two(a, b) => write!(f, "...[{a:?}, {b:?}]"),
        }
    }
}

#[cfg(feature = "fmt-functions")]
impl<'a> Display for Node<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Node::Type(t) if t.is_list() && t.as_list().unwrap().get_type() == b'X' => unsafe {
                let b = t.as_list_unchecked();
                for (i, l) in b.listx_unchecked().iter().enumerate() {
                    write!(f, "'{}'", l.unbox())?;
                    if i != b.len() {
                        write!(f, " ")?;
                    }
                }
                Ok(())
            },
            Node::Type(t) => write!(f, "{t}"),
            Node::Literal(s) => write!(f, "{s} "),
            Node::BlockOpL => write!(f, "xx "),
            Node::BlockOpR => write!(f, "yy "),
            Node::LiteralInternal(s) => write!(f, "[]{s} "),
            Node::Function(fc) => write!(f, "{fc}"),
            Node::MonadicOp(o) => write!(f, "{o}"),
            Node::DyadicOp(o) => write!(f, "{o}"),
            Node::Op(o, l, r) => {
                write!(f, "{l}")?;
                write!(f, "{o}")?;
                if let Some(r) = &**r {
                    write!(f, "({r})")?;
                }
                Ok(())
            }
            Node::Line => write!(f, "\n"),
            Node::Tag(t) => write!(f, "[{}]", t.1),
            Node::Group(g) => {
                write!(f, "(")?;
                for n in g {
                    write!(f, "{n}")?;
                }
                write!(f, ")")
            }
            Node::If { cond, body, otherwise } => {
                write!(f, "{cond} : ")?;
                for n in body {
                    write!(f, "{n}")?;
                }
                write!(f, "\n")?;
                for o in otherwise {
                    write!(f, "{o}")?;
                }
                Ok(())
            }
            Node::Assign { head, body } => {
                write!(f, "{head} : ")?;
                for n in body {
                    write!(f, "{n}")?;
                }
                Ok(())
            }
            Node::Map(keys) => {
                write!(f, "[:] {{ ")?;
                for (key, value) in keys {
                    write!(f, "{key} : ")?;
                    for n in value {
                        write!(f, "{n}")?;
                    }
                    write!(f, " ; ")?;
                }
                write!(f, "}} ")
            }
            Node::Accessor(head, body) => {
                write!(f, "{head}")?;
                for item in body {
                    write!(f, ".{item}")?;
                }
                Ok(())
            }
            Node::Colon => write!(f, " : "),
            _ => unreachable!(),
        }
    }
}

#[test]
fn parse_rs_node_size() {
    println!("std::mem::size_of::<Node> == {}", std::mem::size_of::<Node>());
}
