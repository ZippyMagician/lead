use std::fmt::{self, Debug};
use std::iter::Peekable;
use std::rc::Rc;
use std::slice::Iter;

use crate::builtins::operators::{self, Operator};
use crate::builtins::symbols;
use crate::function::{Callable, Function};
use crate::lex::{Tag, Token};
use crate::scope::{OPS_DEFINED, Scope, ScopeInternal, mstat};
use crate::types::Type;
use crate::types::list::{Array, List, lstr};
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

// TODO: Take a look at using `Rc`s in here.. probably not necessary, I'm not cloning any more.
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
    Map(Vec<(&'a str, Node<'a>)>),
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
    Op(OpHead<'a>, Box<Node<'a>>, Option<Box<Node<'a>>>),
    /// Raw colon identifier
    Colon,
    /// Assignment
    Assign {
        global: bool,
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
}

#[derive(Hash, PartialEq, Eq)]
enum OpKey<'a> {
    Lit(&'a str),
    Int(&'a str),
    Acc(&'static str),
}

fn acc_key(head: &AccessorHead, body: &[&str]) -> &'static str {
    let mut s = head.to_string();
    for b in body {
        s.reserve(1 + b.len());
        s.push('.');
        s.push_str(b);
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
    upto_store: Vec<Tag>,
    ops_store: FxHashMap<OpKey<'a>, u8>,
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
        self.nodes.clear();
        self.upto_store.clear();
        self.ops = 0;
    }

    #[inline]
    pub fn parse(&mut self) -> Status {
        while let Some(token) = self.tokens.next() {
            self.i += 1;
            match self.consume_node(token) {
                None => break,
                Some(status) => self.nodes.push(status?),
            }
        }
        self.nodes.push(Node::Line);
        Self::second_pass(&mut self.buf2, &mut self.nodes, &self.arena, &self.scope)?;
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
        use Tag::*;

        Some(match t.0 {
            Number | Float | Radix => self.consume_primitive_num(t),
            String => self.consume_primitive_string(t.1),
            Unicode => self.consume_primitive_unicode(t.1),
            Symbol if t.1 == "[" => self.maybe_assign_destruct(),
            Symbol | CloseBracket => {
                let f = symbols::Symbol::get_symbol(t.1).unwrap().getfn();
                Ok(Node::Function(f))
            }
            // // separate first numbers for rank
            // Operator if t.1 == "@" => {
            //     let mut v = vec![];
            //     let mut floats = false;
            //     for _ in 0..2 {
            //         if let Some(t) = self
            //             .tokens
            //             .next_if(|&(t, _)| *t == TokenTag::Number || *t == TokenTag::Float)
            //         {
            //             self.i += 1;
            //             floats = floats || t.0 == TokenTag::Float;
            //             v.push(t);
            //         }
            //     }
            //
            //     let o = operators::Operator::get_operator(t.1).unwrap();
            //     if v.len() > 0 {
            //         Self::parse_nums(v, floats)
            //             .map(|t| Node::Two(Node::DyadicOp(OpHead::Operator(o)).into(), t.into()))
            //     } else {
            //         Ok(Node::DyadicOp(OpHead::Operator(o)))
            //     }
            // }
            Operator => {
                let o = operators::Operator::get_operator(t.1).unwrap();
                if o.is_monadic() {
                    self.monadic_op(OpHead::Operator(o))
                } else {
                    self.dyadic_op(OpHead::Operator(o))
                }
            }
            Literal => self.maybe_accessor(AccessorHead::Literal(t.1)),
            Newline | CloseParen | Tab => Ok(Node::Line),
            OpenBracket => self.maybe_tag(t.1),
            OpenParen => self.consume_group(),
            OpenCurly => self.consume_block(Tag::CloseCurly),
            Colon => self.maybe_assign(false),
            Colons => self.maybe_assign(true),
            EOF => return None,
            _ => err!(Syntax, format!("Unexpected token {:?}.", t.1)),
        })
    }

    fn maybe_tag(&mut self, start: &'a str) -> Status<Node<'a>> {
        let sym = symbols::Symbol::get_symbol("[").unwrap().getfn();

        // A bit of a hack, but whatever
        if let Some(next) = self.tokens.peek()
            && next.0 != Tag::CloseParen
            && next.0 != Tag::CloseCurly
        {
            match next {
                Token(Tag::CloseBracket, end)
                    if end.as_ptr().addr() - start.as_ptr().addr() == 1 =>
                {
                    let _ = self.tokens.next();
                    self.i += 1;
                    self.consume_internal()
                }
                Token(Tag::Newline, _) => Ok(Node::Function(sym)),
                Token(t, tag) if tag.as_ptr().addr() - start.as_ptr().addr() == 1 => {
                    if let Some(Token(Tag::CloseBracket, end)) = self.orig.get(self.i + 1)
                        && end.as_ptr().addr() - tag.as_ptr().addr() == 1
                    {
                        let _ = self.tokens.next();
                        let _ = self.tokens.next();
                        self.i += 2;
                        self.consume_tag(*t, tag)
                    } else {
                        Ok(Node::Function(sym))
                    }
                }
                _ => Ok(Node::Function(sym)),
            }
        } else {
            Ok(Node::Function(sym))
        }
    }

    // NOTE: There might be a bug still in here, TODO: Check
    fn maybe_assign_destruct(&mut self) -> Status<Node<'a>> {
        let sym = symbols::Symbol::get_symbol("[").unwrap().getfn();
        let start = self.i;
        if let Token(Tag::Literal, n) = &self.orig[self.i] {
            self.buf.push(*n);
        } else if matches!(self.orig[self.i].0, Tag::Colon | Tag::Colons) {
            self.buf.push("");
            self.i -= 1; // hack
        } else {
            return Ok(Node::Function(sym));
        }

        let mut valid = true;
        while self.i < self.orig.len() - 2 {
            let head = &self.orig[self.i + 1];
            if head.0 == Tag::Colon || head.0 == Tag::Colons {
                if head.0 == Tag::Colons {
                    self.buf.push("");
                }

                match &self.orig[self.i + 2] {
                    Token(Tag::Literal, n) => {
                        self.i += 2;
                        self.buf.push(*n);
                    }
                    Token(Tag::CloseBracket, _) => {
                        self.i += 2;
                        self.buf.push("");
                        break;
                    }
                    Token(Tag::Colon | Tag::Colons, _) => {
                        self.i += 1;
                        self.buf.push("");
                    }
                    _ => {
                        valid = false;
                        break;
                    }
                }
            } else if head.0 == Tag::CloseBracket {
                self.i += 1;
                break;
            } else {
                valid = false;
                break;
            }
        }

        let trailing_colon = self.i < self.orig.len() - 1
            && matches!(self.orig[self.i + 1].0, Tag::Colon | Tag::Colons);
        if !valid || !trailing_colon {
            // invalid
            self.i = start;
            self.buf.clear();
            Ok(Node::Function(sym))
        } else {
            // valid
            self.i += 2; // colon + next char
            for _ in start..self.i {
                self.tokens.next();
            }
            let assign = Assignment::Destruct(self.buf.drain(..).collect());
            self.consume_assign_generic(assign, self.orig[self.i - 1].0 == Tag::Colons)
        }
    }

    fn maybe_assign(&mut self, is_global: bool) -> Status<Node<'a>> {
        if self.nodes.is_empty() {
            return match is_global {
                false => Ok(Node::Colon),
                true => {
                    std::hint::cold_path();
                    err!(Syntax, "Invalid use of '::' token.")
                }
            };
        }

        let top = unsafe { self.nodes.pop().unwrap_unchecked() };
        match top {
            Node::Literal(s) => self.consume_assign(s, false, is_global),
            Node::LiteralInternal(s) => self.consume_assign(s, true, is_global),
            Node::Tag(_) | Node::Function(_) | Node::If { .. } | Node::Line | Node::Colon => {
                err!(Syntax, "Invalid use of colon")
            }
            Node::Accessor(head, body) => {
                self.consume_assign_generic(Assignment::Accessor(head, body), is_global)
            }
            //Node::MonadicOp(OpHead::Assigned(a)) => self.consume_assign_generic(a),
            //Node::DyadicOp(OpHead::Assigned(a)) => self.consume_assign_generic(a),
            _ => self.consume_if(top),
        }
    }

    fn maybe_accessor(&mut self, head: AccessorHead<'a>) -> Status<Node<'a>> {
        // TODO: Support variadic accessing?
        while self.next_if(Tag::Dot).is_some() {
            self.i += 1;
            let Some(Token(_, lit)) = self.next_if(Tag::Literal) else {
                return err!(Syntax, "Empty accessor");
            };
            self.i += 1;
            self.buf.push(lit);
        }
        if self.buf.is_empty() {
            match head {
                AccessorHead::Literal(head) => self.handle_unknown(Node::Literal(head)),
                AccessorHead::Internal(head) => self.handle_unknown(Node::LiteralInternal(head)),
            }
        } else {
            let build = self.buf.drain(..).collect();
            self.handle_unknown(Node::Accessor(head, build))
        }
    }

    // Handles unknown nodes (generally literals defined as ops or ops themselves)
    fn handle_unknown(&mut self, head: Node<'a>) -> Status<Node<'a>> {
        match head {
            Node::Literal("xx") => {
                self.ops |= 1;
                Ok(Node::BlockOpL)
            }
            Node::Literal("yy") => {
                self.ops |= 3;
                Ok(Node::BlockOpR)
            }
            node if matches!(self.tokens.peek(), Some(Token(Tag::Colon, _))) => Ok(node), // Assign
            Node::Literal(l) => match self.op_arity(l) {
                Some(1) => self.monadic_op(OpHead::Assigned(Assignment::Literal(l))),
                Some(2) => self.dyadic_op(OpHead::Assigned(Assignment::Literal(l))),
                _ => Ok(Node::Literal(l)),
            },
            Node::LiteralInternal(l) => match self.op_arity_internal(l) {
                Some(1) => self.monadic_op(OpHead::Assigned(Assignment::Internal(l))),
                Some(2) => self.dyadic_op(OpHead::Assigned(Assignment::Internal(l))),
                _ if let Ok(Type::Function(f @ Function::Builtin(_))) =
                    self.scope.borrow().internals.borrow().get(l).cloned() =>
                {
                    Ok(Node::Function(f))
                }
                _ => Ok(Node::LiteralInternal(l)),
            },
            Node::Accessor(head, body) => match self.op_arity_accessor(&head, &body) {
                Some(1) => self.monadic_op(OpHead::Assigned(Assignment::Accessor(head, body))),
                Some(2) => self.dyadic_op(OpHead::Assigned(Assignment::Accessor(head, body))),
                _ => Ok(Node::Accessor(head, body)),
            },
            Node::MonadicOp(op) => self.monadic_op(op),
            Node::DyadicOp(op) => self.dyadic_op(op),
            node => Ok(node),
        }
    }

    fn consume_primitive_num(&mut self, s: &'a Token<'a>) -> Status<Node<'a>> {
        let mut floats = s.0 == Tag::Float;
        let mut tokens = vec![s];
        while let Some(tok) =
            self.tokens.next_if(|t| matches!(t.0, Tag::Number | Tag::Float | Tag::Radix))
        {
            self.i += 1;
            tokens.push(tok);
            if !floats && tok.0 == Tag::Float {
                std::hint::cold_path();
                floats = true;
            }
        }

        Self::parse_nums(tokens, floats)
    }

    fn monadic_op(&mut self, op: OpHead<'a>) -> Status<Node<'a>> {
        match self.nodes.pop() {
            Some(left) => Ok(Node::Op(op, Box::new(left), None)),
            None => Ok(Node::MonadicOp(op)),
        }
    }

    fn dyadic_op(&mut self, op: OpHead<'a>) -> Status<Node<'a>> {
        let mut swap = false;
        let (left, right) = match self.nodes.pop() {
            Some(left) => match self.tokens.next() {
                Some(Token(Tag::Operator, "`")) => {
                    swap = true;
                    self.i += 1;
                    match self.tokens.next() {
                        None => {
                            self.nodes.push(left);
                            return Ok(Node::DyadicOp(op));
                        }
                        Some(tok) => (left, tok),
                    }
                }
                Some(Token(Tag::Operator, _)) => {
                    std::hint::cold_path();
                    return err!(Syntax, "Missing operator parameter.");
                }
                Some(tok) => (left, tok),
                None => {
                    self.nodes.push(left);
                    return Ok(Node::DyadicOp(op));
                }
            },
            None => return Ok(Node::DyadicOp(op)),
        };

        self.i += 1;
        match self.consume_node(right) {
            None => {
                self.nodes.push(left);
                Ok(Node::DyadicOp(op))
            }
            Some(err @ Err(_)) => err,
            Some(Ok(Node::Line)) => {
                self.nodes.push(left);
                self.nodes.push(Node::DyadicOp(op));
                Ok(Node::Line)
            }
            Some(Ok(right)) if !swap => Ok(Node::Op(op, Box::new(left), Some(Box::new(right)))),
            Some(Ok(right)) => Ok(Node::Op(op, Box::new(right), Some(Box::new(left)))),
        }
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
                        tokens.iter().map(|Token(tag, s)| match tag {
                            Tag::Number => parse_float(s),
                            Tag::Float => parse_float(s),
                            Tag::Radix => parse_radix(s)?.to_float(),
                            _ => std::hint::unreachable_unchecked(),
                        }),
                    )
                    .map(|n| Node::Type(List::Doubles(n).into()))
                }
            }
        } else if tokens.len() == 1 && tokens[0].0 == Tag::Number {
            Ok(Node::Type(Array::<i64>::scalar(parse_number(tokens[0].1)?).into()))
        } else if tokens.len() == 1 {
            Ok(Node::Type(Array::<i64>::scalar(parse_radix(tokens[0].1)?).into()))
        } else {
            unsafe {
                Array::<i64>::try_alloc_iter(
                    &[tokens.len()],
                    tokens.iter().map(|Token(tag, s)| match tag {
                        Tag::Number => parse_number(s),
                        Tag::Radix => parse_radix(s),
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
        .filter(|&x| x > 0)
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
        while let Some(Token(_, s)) = self.next_if(Tag::String) {
            self.i += 1;
            self.buf.push(s);
        }

        if self.buf.len() == 1 {
            let x = unsafe { *self.buf.get_unchecked(0) };
            self.buf.clear();
            let escaped = escape_str(x);
            Ok(Node::Type(lstr!(escaped)))
        } else {
            Ok(Node::Type(
                Array::<Boxed>::new_1d(
                    self.buf
                        .drain(..)
                        .map(|s| {
                            let escaped = escape_str(s);
                            scalar::boxed_t(&self.arena, lstr!(escaped))
                        })
                        .collect::<Status<std::rc::Rc<[Boxed]>>>()?,
                )
                .into(),
            ))
        }
    }

    fn consume_primitive_unicode(&mut self, t: &'a str) -> Status<Node<'a>> {
        self.buf.push(t);
        while let Some(Token(_, s)) = self.next_if(Tag::Unicode) {
            self.i += 1;
            self.buf.push(s);
        }

        if self.buf.len() == 1 {
            let x = unsafe { *self.buf.get_unchecked(0) };
            self.buf.clear();
            let escaped = escape_str(x);

            let rc: Rc<[i64]> = escaped.chars().map(|c| c as i64).collect();
            Ok(Node::Type(Type::List(Array::new_1d(rc))))
        } else {
            Ok(Node::Type(
                Array::<Boxed>::new_1d(
                    self.buf
                        .drain(..)
                        .map(|s| {
                            let escaped = escape_str(s);
                            let rc: Rc<[i64]> = escaped.chars().map(|c| c as i64).collect();
                            scalar::boxed(&self.arena, Array::new_1d(rc))
                        })
                        .collect::<Status<std::rc::Rc<[Boxed]>>>()?,
                )
                .into(),
            ))
        }
    }

    #[inline]
    fn check_arity_inner(&mut self, acc: &String, (key, value): (&&str, &Type)) {
        if let Type::Function(f) = value {
            match f.op_arity() {
                Some(a) if !OPS_DEFINED.get() => {
                    std::hint::cold_path();
                    OPS_DEFINED.set(true);
                    let mut name = acc.clone();
                    name.push('.');
                    name.push_str(key);
                    self.ops_store.insert(OpKey::Acc(mstat(name.as_str())), a);
                }
                Some(a) => {
                    let mut name = acc.clone();
                    name.push('.');
                    name.push_str(key);
                    self.ops_store.insert(OpKey::Acc(mstat(name.as_str())), a);
                }
                None => {}
            }
        } else if let Type::Map(m) = value {
            let mut s = acc.clone();
            s.push('.');
            s.push_str(key);
            self.recurse_check_arity(s, m);
        }
    }

    fn recurse_check_arity(&mut self, acc: String, map: &crate::types::map::Map) {
        for pair in &map.internal {
            self.check_arity_inner(&acc, pair)
        }
    }

    fn consume_assign(
        &mut self, head: &'a str, is_internal: bool, is_global: bool,
    ) -> Status<Node<'a>> {
        let mut body = self.consume_upto_tag(Tag::Newline)?;

        if !is_internal && let [Node::Type(Type::Map(m))] = body.as_slice() {
            // Account for things like:
            // ```
            // Ops: []import 'ops'
            // Ops._while_ -- Missing operands
            // ```
            self.recurse_check_arity(head.to_string(), m);
        } else if !is_internal && let Some(a) = self.block_op_arity(&body) {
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
            global: is_global,
            head: if is_internal { Assignment::Internal(head) } else { Assignment::Literal(head) },
            body,
        })
    }

    fn consume_assign_generic(
        &mut self, head: Assignment<'a>, is_global: bool,
    ) -> Status<Node<'a>> {
        let mut body = self.consume_upto_tag(Tag::Newline)?;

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
            } else if let [Node::Type(Type::Map(m))] = body.as_slice() {
                // Same as above and below
                self.recurse_check_arity(head.to_string(), m);
            } else if OPS_DEFINED.get() {
                // FIXME: Pretty sure the below is true and needs fixing
                // ```
                // Ops: []import 'ops'
                // Ops: [:] { }
                // -- Ops._while_ is still in `ops_store`
                // ```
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
        } else if let Assignment::Destruct(vals) = &head
            && let [Node::Type(Type::Map(m))] = body.as_slice()
        {
            // Account for things like:
            // ```
            // [first:second]: [:] { first: Ops._while_; second: 10 }
            // first -- Missing operands
            // ```
            for key in vals {
                let value = m.get(key);
                if let Ok(Type::Function(f)) = value {
                    match f.op_arity() {
                        Some(a) if !OPS_DEFINED.get() => {
                            std::hint::cold_path();
                            OPS_DEFINED.set(true);
                            self.ops_store.insert(OpKey::Lit(key), a);
                        }
                        Some(a) => {
                            self.ops_store.insert(OpKey::Lit(key), a);
                        }
                        None => {}
                    }
                } else if let Ok(Type::Map(m)) = value {
                    self.recurse_check_arity(key.to_string(), m);
                }
            }
        }
        Ok(Node::Assign { global: is_global, head, body })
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
        // NOTE: This can't be found by the `self.consume_node` calls that would break if this
        // pattern occurs
        self.nodes.push(Node::If { cond: cond.into(), body, otherwise });
        Ok(Node::Line)
    }

    fn consume_tag(&mut self, ident: Tag, tag: &'a str) -> Status<Node<'a>> {
        if ident == Tag::Symbol && tag == "{" {
            // block: [{] x + y
            self.consume_block(Tag::Newline)
        } else if ident == Tag::Colon {
            // map: [:] { a: 1; b: 2 }
            match self.tokens.next_if(|t| matches!(t.0, Tag::Colon | Tag::Colons)) {
                None => self.consume_map(),
                Some(Token(Tag::Colon, _)) => {
                    self.i += 1;
                    self.consume_assign_generic(Assignment::Destruct(vec![]), false)
                }
                Some(_) => {
                    self.i += 1;
                    self.consume_assign_generic(Assignment::Destruct(vec![]), true)
                }
            }
        } else {
            Ok(Node::Tag(Token(ident, tag)))
        }
    }

    #[inline]
    fn consume_internal(&mut self) -> Status<Node<'a>> {
        if let Some(Token(_, lit)) = self.next_if(Tag::Literal) {
            self.i += 1;
            self.maybe_accessor(AccessorHead::Internal(lit))
        } else {
            err!(Syntax, "Invalid use of internal indicator.")
        }
    }

    #[inline]
    fn consume_group(&mut self) -> Status<Node<'a>> {
        let nodes = self.consume_upto_tag(Tag::CloseParen)?;
        self.tokens.next(); // consume_upto does not consume the closing token
        self.i += 1;
        if nodes.is_empty() {
            Ok(Node::Type(Type::List(List::empty())))
        } else if nodes.len() == 1 {
            Ok(nodes.into_iter().next().unwrap())
        } else if nodes.iter().skip(1).all(|n| matches!(n, Node::Line)) {
            Ok(nodes.into_iter().next().unwrap())
        } else {
            Ok(Node::Group(nodes))
        }
    }

    #[inline]
    fn consume_block(&mut self, end: Tag) -> Status<Node<'a>> {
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
        if end != Tag::Newline {
            self.tokens.next();
            self.i += 1;
        }

        match ops {
            2.. => self.dyadic_op(OpHead::Callable(generate_callable(nodes, child, 2))),
            1 => self.monadic_op(OpHead::Callable(generate_callable(nodes, child, 1))),
            _ => Ok(Node::Function(generate_block(nodes, child))),
        }
    }

    #[inline]
    fn consume_map(&mut self) -> Status<Node<'a>> {
        if self.tokens.next_if(|t| t.0 == Tag::Symbol && t.1 == "{").is_none() {
            return err!(Syntax, "Expected '{'");
        }

        self.i += 1;
        let mut body = Vec::new();
        while let Some(tok) = self.tokens.next_if(|t| t.0 != Tag::Symbol || t.1 != "}") {
            self.i += 1;
            if let Token(Tag::Literal, name) = tok {
                if self.tokens.next_if(|t| t.0 == Tag::Colon).is_none() {
                    return err!(Syntax, "Expected ':'");
                }
                self.i += 1;
                let mut nodes = Vec::new();
                std::mem::swap(&mut nodes, &mut self.nodes);
                while let Some(tok) =
                    self.tokens.next_if(|t| t.0 != Tag::Symbol || t.1 != ";" && t.1 != "}")
                {
                    self.i += 1;
                    match self.consume_node(tok) {
                        None => break,
                        Some(node) => self.nodes.push(node?),
                    }
                }
                self.tokens.next_if(|t| t.1 == ";");
                Self::second_pass(&mut self.buf2, &mut self.nodes, &self.arena, &self.scope)?;
                std::mem::swap(&mut nodes, &mut self.nodes);
                if nodes.len() == 1 {
                    body.push((*name, nodes.remove(0)));
                } else {
                    body.push((*name, Node::Group(nodes)));
                }
            } else if matches!(tok.0, Tag::Newline | Tag::Tab) {
                // skip
            } else {
                return err!(Syntax, "Unexpected token in map");
            }
        }
        self.tokens.next();
        self.i += 1;

        Ok(Node::Map(body))
    }

    #[inline]
    fn next_if(&mut self, n: Tag) -> Option<&'a Token<'a>> {
        self.tokens.next_if(|t| t.0 == n)
    }

    // Swaps nodes temporarily to support certain parsing
    #[inline]
    fn consume_upto_tag(&mut self, tag: Tag) -> Status<Vec<Node<'a>>> {
        self.upto_store.push(tag);
        let mut nodes = Vec::new();
        std::mem::swap(&mut nodes, &mut self.nodes);
        // If we are looking for a newline, it is a definition, which groups and blocks can override
        // the one line restriction.
        while let Some(tok) = self.tokens.next_if(|Token(t, _)| {
            self.upto_store.iter().all(|g| *g == Tag::Newline && tag != Tag::Newline || *g != *t)
        }) {
            self.i += 1;
            match self.consume_node(tok) {
                None => break,
                Some(node) => self.nodes.push(node?),
            }
        }
        self.upto_store.pop();
        Self::second_pass(&mut self.buf2, &mut self.nodes, &self.arena, &self.scope)?;
        std::mem::swap(&mut nodes, &mut self.nodes);
        Ok(nodes)
    }

    #[inline]
    fn consume_upto(&mut self, check: impl Fn(&Node<'a>) -> bool) -> Status<Vec<Node<'a>>> {
        let mut nodes = Vec::new();
        std::mem::swap(&mut nodes, &mut self.nodes);
        while let Some(tok) =
            self.tokens.next_if(|t| self.upto_store.last().is_none_or(|g| *g != t.0))
        {
            self.i += 1;
            match self.consume_node(tok) {
                None => break,
                Some(node) => self.nodes.push(node?),
            }
            if check(unsafe { self.nodes.get_unchecked(self.nodes.len() - 1) }) {
                self.nodes.pop();
                break;
            }
        }
        Self::second_pass(&mut self.buf2, &mut self.nodes, &self.arena, &self.scope)?;
        std::mem::swap(&mut nodes, &mut self.nodes);
        Ok(nodes)
    }

    // NOTE: Same as below, this can cause weird bugs.
    #[inline(never)]
    fn second_pass<'b: 'a>(
        out: &mut Vec<Node<'b>>, nodes: &mut Vec<Node<'b>>, arena: &Arena, scope: &Scope,
    ) -> Status {
        if !Self::should_pass(nodes) {
            return Ok(());
        }

        out.clear();
        std::mem::swap(nodes, out);
        // "Second" second pass to evaluate instant expressions.
        while !out.is_empty() {
            let node = out.pop().unwrap();
            let right = if !Self::is_fn(nodes.last()) && Self::is_const(&node) {
                Self::unwrap(node)
            } else {
                nodes.push(node);
                continue;
            };

            let b = match out.pop() {
                Some(Node::Function(Function::Builtin(builtin))) if builtin.s.is_foldable() => {
                    builtin
                }
                Some(node) => {
                    nodes.push(Node::Type(right));
                    out.push(node);
                    continue;
                }
                None => {
                    nodes.push(Node::Type(right));
                    break;
                }
            };
            let left = match out.pop() {
                Some(node) if Self::is_const(&node) => Self::unwrap(node),
                Some(node) if !Self::is_fn_strict(Some(&node)) => {
                    nodes.push(Node::Type(right));
                    nodes.push(Node::Function(Function::Builtin(b)));
                    nodes.push(node);
                    continue;
                }
                Some(node) => {
                    out.push(node);
                    out.push(Node::Type(b.monadic_call(&arena, &scope, right)?));
                    continue;
                }
                None => {
                    nodes.push(Node::Type(b.monadic_call(&arena, &scope, right)?));
                    break;
                }
            };

            out.push(Node::Type(b.dyadic_call(&arena, &scope, left, right)?));
        }

        nodes.reverse();
        Ok(())
    }

    #[inline]
    fn is_const(n: &Node<'a>) -> bool {
        matches!(n, Node::Type(_))
    }

    #[inline]
    fn should_pass(nodes: &[Node<'a>]) -> bool {
        nodes.iter().enumerate().any(|(j, n)| {
            matches!(n, Node::Function(Function::Builtin(_)))
                && matches!(nodes.get(j + 1), Some(Node::Type(_)))
                && !Self::is_fn(nodes.get(j + 2))
                && (j == 0
                    || matches!(nodes[j - 1], Node::Type(_))
                    || Self::is_fn_strict(Some(&nodes[j - 1])))
        })
    }

    // NOTE: Some weird fucking bugs can occur from this being wrong
    #[inline]
    fn is_fn(node: Option<&Node<'a>>) -> bool {
        Self::is_fn_strict(node)
            || matches!(
                node,
                Some(Node::Literal(_) | Node::LiteralInternal(_) | Node::Accessor(_, _))
            )
    }

    #[inline]
    fn is_fn_strict(node: Option<&Node<'a>>) -> bool {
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
            Node::Assign { head, body, global: false } => {
                write!(f, "{head} : {body:?}")
            }
            Node::Assign { head, body, global: true } => {
                write!(f, "{head} :: {body:?}")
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
        }
    }
}

#[cfg(feature = "fmt-functions")]
impl<'a> fmt::Display for Node<'a> {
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
                if let Some(r) = &r {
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
            Node::Assign { head, body, global: false } => {
                write!(f, "{head} : ")?;
                for n in body {
                    write!(f, "{n}")?;
                }
                Ok(())
            }
            Node::Assign { head, body, global: true } => {
                write!(f, "{head} :: ")?;
                for n in body {
                    write!(f, "{n}")?;
                }
                Ok(())
            }
            Node::Map(keys) => {
                write!(f, "[:] {{ ")?;
                for (key, value) in keys {
                    write!(f, "{key} : ")?;
                    write!(f, "{value}")?;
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
