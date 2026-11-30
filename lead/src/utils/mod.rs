pub mod error;
pub mod heap;
pub mod function;
pub mod list;
pub mod number;
pub mod symbols;

use std::cell::RefCell;
use std::fmt::Write;
use std::hint::assert_unchecked;
use std::rc::Rc;

use super::exec::Exec;
use super::function::Function;
use super::parse::Node;
use super::scope::Scope;
use super::types::Type;
use super::types::list::List;
use super::utils::error::{Status, err};
use function::apply_loose;

use num_traits::Zero;
use ordered_float::{FloatCore, OrderedFloat};

pub type Arena = Rc<RefCell<heap::Heap>>;

#[inline(always)]
pub fn maybe_utf8(v: Type) -> Status<String> {
    if v.is_list() && unsafe { v.as_list_unchecked().get_type() == b'C' } {
        let list = unsafe { v.as_list_unchecked() };
        let lines = unsafe { list.listc_unchecked() };
        for line in lines.chunks_exact(list.rank()[0]) {
            if str::from_utf8(line).is_err() {
                return err!(ValueS, "Attempt to display invalid UTF-8 string.");
            }
        }
        Ok(format!("{list}"))
    } else {
        Ok(format!("{v}"))
    }
}

// NOTE: I'm pretty sure there's nowhere to replace with this in the codebase
//   - 11/30/26
#[inline]
pub fn compatible(a: usize, b: usize) -> bool {
    a >= b && a % b == 0 || a < b && b % a == 0
}

#[inline]
pub fn is_instant(node: &Node<'_>, scope: &Scope) -> bool {
    use Node::*;
    match node {
        Primitive(_) => true,
        PrimitiveString(_) => true,
        PrimitiveBoxes(_) => true,
        Assign { body, .. } if body.last().is_none_or(|n| is_instant(n, scope)) => true,
        Literal(s) => scope.borrow().get(s).is_some_and(|m| m.is_instant()),
        LiteralInternal(s) => scope.borrow().internals.borrow().is_instant(s),
        Group(body) => body.last().is_none_or(|n| is_instant(n, scope)),
        // lmao
        Accessor(head, body) => scope.borrow().get(head).is_some_and(|n| {
            n.as_map()
                .ok()
                .is_some_and(|n| n.get_into(&body[0], &body[1..]).is_some_and(|n| n.is_instant()))
        }),
        If { .. } => true, // Statements (almost) always yield something
        Map(_) => true,
        _ => false,
    }
}

// Shorthand for this ridiculous code block
macro_rules! run_block {
    (true, $a:expr, $b:expr, $o:ident, $n:ident) => {{
        let sc = $o.s.clone();
        let mut s = sc.borrow_mut();
        // See comment below
        let mut new = ::std::collections::HashMap::new();
        new = s.swap_inner(new);
        if let Some(b) = $b {
            s.set_instant("x", $a);
            s.set_instant("y", b);
        } else {
            s.set_instant("y", $a);
        }
        s.set_function("v", generate_block($n.clone(), $o.s.clone(), $o.a.clone()));
        drop(s);
        let mut e = Exec::new_imm($o.a.clone(), $o.s.clone());
        e.exec($n.clone())?;
        // Each call of a block uses the same parent/child relationships, but shouldn't share scopes
        // between calls. Each call has a "fresh" scope
        _ = $o.s.borrow_mut().swap_inner(new);
        e.right.unwrap_or(List::empty().into())
    }};
    (false, $a:expr, $b:expr, $o:ident, $n:ident) => {{ run_block!(true, $a, $b, $o, $n).to_list() }};
}

#[inline]
pub fn generate_block(nodes: Vec<Node<'_>>, scope: Scope, arena: Arena) -> Function {
    // SAFETY: All inputs are leaked by the Lexer, and all Nodes take slices from that input.
    let n: Vec<Node<'static>> = unsafe { std::mem::transmute(nodes) };

    // TODO: Blocks can support map
    crate::function::function!(
        99, [99, 99], true, true, move |a, b, o| {
            let a = a.to_list()?;
            let b = b.map(|b| b.to_list()).transpose()?;
            let cond = if let Some(b) = &b {
                o.rd[0] as usize >= a.dims() && o.rd[1] as usize >= b.dims()
            } else {
                o.rm as usize >= a.dims()
            };

            if cond {
                Ok(run_block!(true, a, b, o, n))
            } else {
                apply_loose(&o, a, b, |a, b| run_block!(false, a, b, o, n)).map(Type::from)
            }
        };
        arena,
        scope
    )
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
    let x = if y == 0 { 0 } else { lines[0].chars().count() };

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
        assert_unchecked(mask < 16);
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
    } else if x < OrderedFloat::zero() {
        format!("_{}", x.abs()).into()
    } else {
        format!("{x}").into()
    }
}

#[inline(always)]
pub const fn unlikely(b: bool) -> bool {
    if b {
        std::hint::cold_path();
    }
    b
}
