pub mod error;
pub mod function;
pub mod heap;
pub mod list;
pub mod number;
pub mod symbols;

use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

use super::function::{Callable, Function};
use super::parse::{AccessorHead, Node};
use super::scope::Scope;
use super::types::Type;
use super::utils::error::{Status, err};
use super::utils::number::ZERO;

use ordered_float::{FloatCore, OrderedFloat};

pub type Arena = Rc<RefCell<heap::Heap>>;

/// `debug_assert` with a hint for release builds.
#[macro_export]
macro_rules! check {
    ($cond:expr $(,)?) => {
        if ::std::cfg!(debug_assertions) {
            ::std::assert!($cond);
        } else {
            #[allow(unused_unsafe)]
            unsafe { ::std::hint::assert_unchecked($cond) }
        }
    };

    ($cond:expr, $($arg:tt)*) => {
        if ::std::cfg!(debug_assertions) {
            ::std::assert!($cond, $($arg)*);
        } else {
            #[allow(unused_unsafe)]
            unsafe { ::std::hint::assert_unchecked($cond) }
        }
    };
}

#[inline(always)]
pub fn maybe_utf8(v: Type) -> Status<String> {
    if !v.is_empty() && v.is_list() && unsafe { v.as_list_unchecked().get_type() == b'C' } {
        let list = unsafe { v.as_list_unchecked() };
        let lines = unsafe { list.listc_unchecked() };
        for line in lines.chunks_exact(list.rank()[0]) {
            if str::from_utf8(line).is_err() {
                return err!(Value, "Attempt to display invalid UTF-8 string.");
            }
        }
        Ok(format!("{list}"))
    } else {
        Ok(format!("{v}"))
    }
}

#[inline]
pub fn escape_str<'a>(s: &'a str) -> Cow<'a, str> {
    if let Some(i) = s.find('\\') { escape_str_inner(s, i) } else { Cow::Borrowed(s) }
}

fn escape_str_inner<'a>(s: &'a str, i: usize) -> Cow<'a, str> {
    let mut build = String::with_capacity(s.len());
    build.push_str(&s[..i]);

    let mut chars = s[i..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => build.push('\n'),
                Some('t') => build.push('\t'),
                Some('s') => build.push(' '),
                Some('0') => build.push('\0'),
                Some('\'') => build.push('\''),
                Some(n) => {
                    build.push('\\');
                    build.push(n);
                }
                None => build.push('\\'),
            },
            c => build.push(c),
        }
    }

    Cow::Owned(build)
}

#[inline]
pub fn is_instant_slice(nodes: &[Node<'_>], scope: &Scope) -> bool {
    nodes.last().is_none_or(|n| is_instant(n, scope))
}

pub fn is_instant(node: &Node<'_>, scope: &Scope) -> bool {
    use Node::*;
    match node {
        Type(_) => true,
        Assign { body, .. } if body.last().is_none_or(|n| is_instant(n, scope)) => true,
        Literal(s) => scope.borrow().with(s, |m| m.is_instant()).is_some_and(|n| n),
        LiteralInternal(s) => scope.borrow().internals.borrow().is_instant(s),
        Group(body) => is_instant_slice(body, scope),
        // lmao
        Accessor(AccessorHead::Literal(head), body) => scope
            .borrow()
            .with(head, |n| {
                n.as_map()
                    .is_ok_and(|n| n.get_into(&body[0], &body[1..]).is_ok_and(|n| n.is_instant()))
            })
            .is_some_and(|n| n),
        Accessor(AccessorHead::Internal(head), body) => {
            scope.borrow().internals.borrow().get(head).is_ok_and(|n| {
                n.as_map()
                    .is_ok_and(|n| n.get_into(&body[0], &body[1..]).is_ok_and(|n| n.is_instant()))
            })
        }
        If { .. } => true, // Statements (almost) always yield something
        Map(_) => true,
        _ => false,
    }
}

#[inline]
pub fn generate_callable(nodes: Vec<Node<'_>>, scope: Scope, arity: u8) -> Rc<Callable> {
    // SAFETY: All inputs are leaked by the Lexer, and all Nodes take slices from that input.
    let n: Vec<Node<'static>> = unsafe { std::mem::transmute(nodes) };
    if arity > 0 {
        crate::scope::OPS_DEFINED.set(true);
    }

    let r = Default::default();
    Rc::new(Callable { f: n.into(), r, s: scope, a: arity, o: None })
}

#[inline]
pub fn generate_block(nodes: Vec<Node<'_>>, scope: Scope) -> Function {
    // SAFETY: All inputs are leaked by the Lexer, and all Nodes take slices from that input.
    let n: Vec<Node<'static>> = unsafe { std::mem::transmute(nodes) };

    let r = Default::default();
    Function::Callable(Rc::new(Callable { f: n.into(), r, s: scope, a: 0, o: None }), r)
}

#[cfg(all(feature = "file", unix))]
pub(crate) fn with_file<R>(fd: std::os::fd::RawFd, f: impl FnOnce(&mut std::fs::File) -> R) -> R {
    use std::fs::File;
    use std::mem::ManuallyDrop;
    use std::os::fd::FromRawFd;
    let mut file = ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
    f(&mut file)
}

#[cfg(all(feature = "file", windows))]
pub(crate) fn with_file<R>(
    handle: std::os::windows::io::RawHandle, f: impl FnOnce(&mut std::fs::File) -> R,
) -> R {
    use std::fs::File;
    use std::mem::ManuallyDrop;
    use std::os::windows::io::FromRawHandle;
    let mut file = ManuallyDrop::new(unsafe { File::from_raw_handle(handle) });
    f(&mut file)
}

#[cfg(feature = "file")]
pub(crate) fn read_bytes(
    file: &mut std::fs::File, size: Option<usize>,
) -> std::io::Result<Vec<u8>> {
    use std::io::Read;

    let mut v = Vec::new();
    match size {
        Some(n) => {
            v.reserve(n.min(1 << 20));
            file.by_ref().take(n as u64).read_to_end(&mut v)?;
        }
        None => {
            let size = file.metadata().map(|m| m.len() as usize).unwrap_or(0);
            v.reserve(size);
            file.read_to_end(&mut v)?;
        }
    }
    Ok(v)
}

// BOXES_TL = 0, 3, 0, 3, 0, 3, 0, 3, 1, 4, 1, 4, 1, 4, 1, 4
// BOXES_TR = 2, 5, 1, 4, 2, 5, 1, 4, 2, 5, 1, 4, 2, 5, 1, 4
// BOXES_BR = 8, 8, 7, 7, 5, 5, 4, 4, 8, 8, 7, 7, 5, 5, 4, 4
// BOXES_BL = 6, 6, 6, 6, 3, 3, 3, 3, 7, 7, 7, 7, 4, 4, 4, 4
pub static mut BOXES: [char; 11] = ['┌', '┬', '┐', '├', '┼', '┤', '└', '┴', '┘', '│', '─'];
pub static mut BOXES_TL: [char; 16] =
    ['┌', '├', '┌', '├', '┌', '├', '┌', '├', '┬', '┼', '┬', '┼', '┬', '┼', '┬', '┼'];
pub static mut BOXES_TR: [char; 16] =
    ['┐', '┤', '┬', '┼', '┐', '┤', '┬', '┼', '┐', '┤', '┬', '┼', '┐', '┤', '┬', '┼'];
pub static mut BOXES_BR: [char; 16] =
    ['┘', '┘', '┴', '┴', '┤', '┤', '┼', '┼', '┘', '┘', '┴', '┴', '┤', '┤', '┼', '┼'];
pub static mut BOXES_BL: [char; 16] =
    ['└', '└', '└', '└', '├', '├', '├', '├', '┴', '┴', '┴', '┴', '┼', '┼', '┼', '┼'];

pub(crate) fn display_boxed_lines(
    lines: Vec<&str>, mx: Option<usize>, my: Option<usize>, mask: u8,
) -> Result<Vec<String>, std::fmt::Error> {
    //     ╓─╖╙─╜║┌┬┐├┼┤└┴┘│─
    let y = lines.len();
    let x = if y == 0 { 0 } else { lines.iter().map(|l| l.chars().count()).max().unwrap() };

    let my = my.unwrap_or(y);
    let mx = mx.unwrap_or(x);
    let mut collected = Vec::with_capacity(my + 4);
    for _ in 0..my + 2 {
        collected.push(String::with_capacity(mx + 4));
    }

    let (hori, vert);
    unsafe {
        hori = BOXES[10];
        vert = BOXES[9];
        let mask = mask as usize;
        check!(mask < 16);
        collected[0].push(BOXES_TL[mask]);
        collected[my + 1].push(BOXES_BL[mask]);
        for _ in 0..mx + 2 {
            collected[0].push(hori);
            collected[my + 1].push(hori);
        }
        collected[0].push(BOXES_TR[mask]);
        collected[my + 1].push(BOXES_BR[mask]);
    }

    let yoff = (my - lines.len()) / 2;
    for i in 0..my {
        let f = &mut collected[1 + i];
        let line = if yoff > i || lines.len() + yoff <= i { "" } else { &lines[i - yoff] };
        let l = line.chars().count();
        let xoff = (mx - l + 2) / 2;
        if (mx - l) % 2 != 0 {
            write!(f, "{vert}{}{}{}{vert}", " ".repeat(xoff), line, " ".repeat(xoff + 1))?;
        } else {
            write!(f, "{vert}{0}{1}{0}{vert}", " ".repeat(xoff), line)?;
        }
    }

    Ok(collected)
}

// Display boxed value
#[inline]
pub(crate) fn display_boxed<T: AsRef<str>>(
    inner: T, mx: Option<usize>, my: Option<usize>,
) -> Result<String, std::fmt::Error> {
    //     private boxes: string = "╓─╖╙─╜║┌┬┐├┼┤└┴┘│─";
    let inner = inner.as_ref().trim_end();
    let lines = inner.split('\n');

    display_boxed_lines(lines.collect(), mx, my, 0b0000).map(|n| n.join("\n"))
}

#[inline]
pub(crate) fn fmt_num(x: i64) -> String {
    if x < 0 { format!("_{}", x * -1) } else { format!("{x}") }
}

#[inline]
pub(crate) fn fmt_float(x: OrderedFloat<f64>) -> std::borrow::Cow<'static, str> {
    if x == OrderedFloat::infinity() {
        "_".into()
    } else if x == OrderedFloat::neg_infinity() {
        "__".into()
    } else if x < ZERO {
        format!("_{}", x.abs()).into()
    } else {
        format!("{x}").into()
    }
}

macro_rules! _len {
    () => { 0 };
    ($obj:expr) => { 1 };
    ($obj:expr, $($objs:expr),+) => { 1 + $crate::utils::_len!($($objs),+) }
}

pub(crate) use _len;
