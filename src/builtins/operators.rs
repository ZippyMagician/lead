use crate::array::each;
use crate::function::{Function, function};
use crate::types::Type;
use crate::types::list::{Array, List};
use crate::types::scalar::{self, Scalar};

use crate::exec::Exec;
use crate::lex::Lexer;
use crate::parse::Parser;
use crate::scope::Scope;

use crate::utils::error::{Status, err};
use crate::utils::list::iter_ints;
use crate::utils::symbols::{build_rc, for_0};
use crate::utils::{Arena, is_instant};

use smallvec::smallvec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Operator {
    #[default]
    Null,
    /// `&`
    AtopBind,
    /// `&:`
    HookDefault,
    /// `@`
    OverRank,
    /// `@:`
    Otherwise,
    /// `/`
    Fold,
    /// `\\`
    ScanTable,
    /// `\``
    TieCommute,
    /// `"`
    Each,
    /// `":`
    EachAtom,
    /// `".`
    RepeatUntil,
    /// `$.`
    Wrapped,
}

// FIXME: Rank isn't passed through these
#[inline]
pub(crate) fn atop_bind(l: Type, r: Type, _: &Arena, _: &Scope) -> Status<Function> {
    if l.is_instant() && r.is_instant() {
        return err!(Domain, "'&' cannot bind 2 instants.");
    }

    if l.is_instant() {
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(uses = [l, r.into()], move |a, b, o| unsafe {
            crate::check!(o.c.len() == 2);
            let r = o.c[1].as_function_unchecked();
            r.dyadic_call(o.a, o.s, o.c[0].clone(), b.unwrap_or(a))
        }))
    } else if r.is_instant() {
        let l = unsafe { l.to_function_unchecked() };
        Ok(function!(uses = [l.into(), r], |a, _, o| unsafe {
            crate::check!(o.c.len() == 2);
            let l = o.c[0].as_function_unchecked();
            l.dyadic_call(o.a, o.s, a, o.c[1].clone())
        }))
    } else {
        let l = unsafe { l.to_function_unchecked() };
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(uses = [l.into(), r.into()], |a, b, o| unsafe {
            crate::check!(o.c.len() == 2);
            let l = o.c[0].as_function_unchecked();
            let r = o.c[1].as_function_unchecked();
            l.monadic_call(o.a, o.s, r.call_fn(o.a, o.s, a, b)?)
        }))
    }
}

#[inline]
pub(crate) fn hook_default(l: Type, r: Type, _: &Arena, _: &Scope) -> Status<Function> {
    if l.is_instant() && r.is_instant() {
        return err!(Domain, "'&:' cannot bind 2 instants.");
    }

    if l.is_instant() {
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(uses = [l, r.into()], |a, b, o| unsafe {
            crate::check!(o.c.len() == 2);
            let r = o.c[1].as_function_unchecked();
            if let Some(b) = b {
                r.dyadic_call(o.a, o.s, a, b)
            } else {
                r.dyadic_call(o.a, o.s, o.c[0].clone(), a)
            }
        }))
    } else if r.is_instant() {
        let l = unsafe { l.to_function_unchecked() };
        Ok(function!(uses = [l.into(), r], move |a, b, o| unsafe {
            crate::check!(o.c.len() == 2);
            let l = o.c[0].as_function_unchecked();
            l.dyadic_call(o.a, o.s, a, b.unwrap_or_else(|| o.c[1].clone()))
        }))
    } else {
        let l = unsafe { l.to_function_unchecked() };
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(uses = [l.into(), r.into()], |a, b, o| unsafe {
            crate::check!(o.c.len() == 2);
            let l = o.c[0].as_function_unchecked();
            let r = o.c[1].as_function_unchecked();
            if let Some(b) = b {
                l.dyadic_call(o.a, o.s, a, r.monadic_call(o.a, o.s, b)?)
            } else {
                l.dyadic_call(o.a, o.s, a.clone(), r.monadic_call(o.a, o.s, a)?)
            }
        }))
    }
}

#[inline]
pub(crate) fn over_rank(l: Type, r: Type, _: &Arena, _: &Scope) -> Status<Function> {
    if l.is_instant() {
        return err!(Domain, "'@' left function cannot be instant.");
    }

    if r.is_instant() {
        let l = unsafe { l.to_function_unchecked() };
        let r = r.to_list()?;

        if r.is_empty() || r.len() > 2 {
            return err!(Domain, "'@' invalid length of rank [1-2].");
        } else if r.is_scalar() {
            let mut n = iter_ints!(r, |it| it.next().unwrap());
            if n > 99 || n < 0 {
                n = 99
            }
            let n = n as u8;
            Ok(l.apply_r(n, [n, n]))
        } else {
            // r.len() == 2
            let mut a;
            let mut b;
            iter_ints!(r, |it| {
                a = it.next().unwrap();
                b = it.next().unwrap();
            });
            if a > 99 || a < 0 {
                a = 99
            }
            if b > 99 || b < 0 {
                b = 99
            }
            Ok(l.apply_rd([a as u8, b as u8]))
        }
    } else {
        let l = unsafe { l.to_function_unchecked() };
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(uses = [l.into(), r.into()], |a, b, o| unsafe {
            crate::check!(o.c.len() == 2);
            let l = o.c[0].as_function_unchecked();
            let r = o.c[1].as_function_unchecked();
            if let Some(b) = b {
                l.dyadic_call(o.a, o.s, r.monadic_call(o.a, o.s, a)?, r.monadic_call(o.a, o.s, b)?)
            } else {
                l.monadic_call(o.a, o.s, r.monadic_call(o.a, o.s, a)?)
            }
        }))
    }
}

#[inline]
pub fn otherwise(l: Type, b: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = l.to_function()?;

    if b.is_instant() {
        Ok(function!(uses = [f.into(), b], 99, [99, 99], move |a, bb, o| unsafe {
            crate::check!(o.c.len() == 2);
            let f = o.c[0].as_function_unchecked();
            if let Some(bb) = bb {
                match f.apply_rd(o.rd).dyadic_call(o.a, o.s, a, bb) {
                    Err(_) => Ok(o.c[1].clone()),
                    ok => ok,
                }
            } else {
                match f.apply_rm(o.rm).monadic_call(o.a, o.s, a) {
                    Err(_) => Ok(o.c[1].clone()),
                    ok => ok,
                }
            }
        }))
    } else {
        let of = unsafe { b.to_function_unchecked() };
        Ok(function!(uses = [f.into(), of.into()], 99, [99, 99], |a, bb, o| unsafe {
            crate::check!(o.c.len() == 2);
            let f = o.c[0].as_function_unchecked();
            let of = o.c[1].as_function_unchecked();
            if let Some(bb) = bb {
                if o.rd != [99, 99] {
                    let f = f.apply_rd(o.rd);
                    match f.dyadic_call(o.a, o.s, a.clone(), bb.clone()) {
                        Err(_) => {
                            let of = of.apply_rd(o.rd);
                            of.dyadic_call(o.a, o.s, a, bb)
                        }
                        ok => ok,
                    }
                } else {
                    match f.dyadic_call(o.a, o.s, a.clone(), bb.clone()) {
                        Err(_) => of.dyadic_call(o.a, o.s, a, bb),
                        ok => ok,
                    }
                }
            } else {
                if o.rm != 99 {
                    let f = f.apply_rm(o.rm);
                    match f.monadic_call(o.a, o.s, a.clone()) {
                        Err(_) => {
                            let of = of.apply_rm(o.rm);
                            of.monadic_call(o.a, o.s, a)
                        }
                        ok => ok,
                    }
                } else {
                    match f.monadic_call(o.a, o.s, a.clone()) {
                        Err(_) => of.monadic_call(o.a, o.s, a),
                        ok => ok,
                    }
                }
            }
        }))
    }
}

#[inline]
pub fn fold(f: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = f.to_function()?;

    Ok(function!(uses = [f.into()], 1, [0, 99], |a, b, o| unsafe {
        crate::check!(o.c.len() == 1);
        let f = o.c[0].as_function_unchecked();
        if let Some(b) = b { each::reduce_groups(&f, a, b, o) } else { each::reduce(&f, a, o) }
    }))
}

#[inline]
pub(crate) fn scan_table(f: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(uses = [f.into()], 99, [99, 99], |a, b, o| unsafe {
        crate::check!(o.c.len() == 1);
        let f = o.c[0].as_function_unchecked();
        if let Some(b) = b { each::table(&f, a, b, o) } else { each::scan(&f, a, o) }
    }))
}

#[inline]
pub(crate) fn tie_commute(f: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(uses = [f.into()], |a, b, o| unsafe {
        crate::check!(o.c.len() == 1);
        let f = o.c[0].as_function_unchecked();
        if let Some(b) = b {
            f.dyadic_call(o.a, o.s, b, a)
        } else {
            f.dyadic_call(o.a, o.s, a.clone(), a)
        }
    }))
}

#[inline]
pub(crate) fn each(f: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(uses = [f.into()], 99, [99, 99], |a, b, o| unsafe {
        crate::check!(o.c.len() == 1);
        let f = o.c[0].as_function_unchecked();
        let keys_a = if a.is_map() { a.to_map()?.key_values(o.a) } else { a.to_list() }?;
        if let Some(b) = b {
            let keys_b = if b.is_map() { b.to_map()?.key_values(o.a) } else { b.to_list() }?;
            let da = usize::max(1, usize::min(o.rd[0] as usize, keys_a.dims()));
            let db = usize::max(1, usize::min(o.rd[1] as usize, keys_b.dims()));
            f.apply_rd([da as u8 - 1, db as u8 - 1]).dyadic_call(
                o.a,
                o.s,
                Type::List(keys_a),
                Type::List(keys_b),
            )
        } else {
            let da = usize::max(1, usize::min(o.rm as usize, keys_a.dims()));
            f.apply_rm(da as u8 - 1).monadic_call(o.a, o.s, Type::List(keys_a))
        }
    }))
}

#[inline]
pub(crate) fn eachatom(f: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(uses = [f.into()], 0, [0, 0], |a, b, o| unsafe {
        crate::check!(o.c.len() == 1);
        let f = o.c[0].as_function_unchecked();
        if let Some(b) = b {
            each::each_atom_dyad(&f, a, b, o)
        } else {
            each::each_atom_monad(&f, a, o)
        }
    }))
}

#[inline]
pub(crate) fn repeat_until(l: Type, r: Type, _: &Arena, _: &Scope) -> Status<Function> {
    let f = l.to_function()?;

    if r.is_scalar() {
        let count = iter_ints!(unsafe { r.to_list_unchecked() }, |it| it.next().unwrap());
        if count < 0 {
            return err!(Domain, "'\".' cannot take negative count.");
        }

        Ok(function!(uses = [f.into()], 99, [99, 99], move |mut a, b, o| unsafe {
            crate::check!(o.c.len() == 1);
            let f = o.c[0].as_function_unchecked();
            let applied;
            if let Some(mut b) = b {
                let f = if o.rd != [99, 99] {
                    applied = f.apply_rd(o.rd);
                    &applied
                } else {
                    &f
                };
                for _ in 0..count {
                    b = f.dyadic_call(o.a, o.s, a.clone(), b)?;
                }
                Ok(b)
            } else {
                let f = if o.rm != 99 {
                    applied = f.apply_rm(o.rm);
                    &applied
                } else {
                    &f
                };
                for _ in 0..count {
                    a = f.monadic_call(o.a, o.s, a)?;
                }
                Ok(a)
            }
        }))
    } else if r.is_list() {
        let counts = iter_ints!(unsafe { r.to_list_unchecked() }, |it| it.collect::<Vec<i64>>());
        for c in &counts {
            if *c < 0 {
                return err!(Domain, "'\".' cannot take negative count(s).");
            }
        }

        Ok(function!(uses = [f.into()], 99, [99, 99], move |a, b, o| unsafe {
            crate::check!(o.c.len() == 1);
            let f = o.c[0].as_function_unchecked();
            let applied;
            if let Some(b) = b {
                let f = if o.rd != [99, 99] {
                    applied = f.apply_rd(o.rd);
                    &applied
                } else {
                    &f
                };
                let v = build_rc(counts.len(), |v| {
                    for &count in counts.iter() {
                        let mut b = b.clone();
                        for _ in 0..count {
                            b = f.dyadic_call(o.a, o.s, a.clone(), b)?;
                        }
                        v.push(scalar::boxed_t(o.a, b)?);
                    }
                    Ok(())
                })?;
                Ok(Type::List(List::Boxes(Array::new(v, 1, smallvec![counts.len()]))))
            } else {
                let f = if o.rm != 99 {
                    applied = f.apply_rm(o.rm);
                    &applied
                } else {
                    &f
                };
                let v = build_rc(counts.len(), |v| {
                    for &count in counts.iter() {
                        let mut a = a.clone();
                        for _ in 0..count {
                            a = f.monadic_call(o.a, o.s, a)?;
                        }
                        v.push(scalar::boxed_t(o.a, a)?);
                    }
                    Ok(())
                })?;
                Ok(Type::List(List::Boxes(Array::new(v, 1, smallvec![counts.len()]))))
            }
        }))
    } else if r.is_function() {
        //let cond = unsafe { r.as_function_unchecked().clone() };
        Ok(function!(uses = [f.into(), r], 99, [99, 99], |mut a, b, o| unsafe {
            let applied;
            crate::check!(o.c.len() == 2);
            let f = o.c[0].as_function_unchecked();
            let cond = o.c[1].as_function_unchecked();
            if let Some(b) = b {
                let f = if o.rd != [99, 99] {
                    applied = f.apply_rd(o.rd);
                    &applied
                } else {
                    f
                };
                let mut p = f.dyadic_call(o.a, o.s, a, b.clone())?;
                loop {
                    let list = cond.monadic_call(o.a, o.s, p.clone())?.to_list()?;
                    if list.is_truthy() {
                        break;
                    }
                    p = f.dyadic_call(o.a, o.s, p, b.clone())?;
                }
                Ok(p)
            } else {
                let f = if o.rm != 99 {
                    applied = f.apply_rm(o.rm);
                    &applied
                } else {
                    f
                };
                let mut p;
                loop {
                    p = a.clone();
                    a = f.monadic_call(o.a, o.s, a)?;
                    let list = cond.dyadic_call(o.a, o.s, p, a.clone())?.to_list()?;
                    if list.is_truthy() {
                        break;
                    }
                }
                Ok(a)
            }
        }))
    } else {
        err!(Domain, "'\".' invalid operands.")
    }
}

#[inline]
pub(crate) fn wrapped(f: Type, a: &Arena, s: &Scope) -> Status<Function> {
    match f {
        Type::Function(f) => Ok(f),
        Type::List(List::String(line)) => unsafe {
            let line = str::from_utf8(line.list())?;
            let mut lex = Lexer::new_hl(line);
            lex.tokenize()?;
            let mut parse = Parser::new(a.clone(), s.clone(), lex.tokens());
            parse.parse()?;
            let mut nodes = parse.nodes();
            nodes.pop(); // NOTE: Expects single line
            let mut exec = Exec::new_imm(a.clone(), s.clone());

            if nodes.last().is_none_or(|n| is_instant(&n, &s)) {
                // SAFETY: This is dropped following this, so it doesn't need to be `static.
                // However, the compiler doesn't know that.
                exec.exec_block(std::mem::transmute(nodes.as_slice()))?;
                exec.right
                    .take()
                    .map(Function::scalar)
                    .ok_or_else(|| err!(Domain, "'$.' expected instant value."; ?))
            } else {
                exec.exec_train(nodes.as_slice())
            }
        },
        Type::Map(map) => Ok(function!(uses = [map.into()], 99, [99, 99], |a, b, o| unsafe {
            if b.is_some() {
                return err!(Argument, "'[:]{}$.' takes one arg.");
            }
            crate::check!(o.c.len() == 1);
            let map = o.c[0].as_map_unchecked();
            return match a.to_list()? {
                List::Boxes(mut b) => {
                    for_0!(b; [k] = {
                        let key = k.unbox().as_list()?.as_str()?;
                        let value = map.get(key)?;
                        scalar::boxed_t(o.a, value.clone())?
                    });
                    Ok(Type::List(List::Boxes(b)))
                }
                List::String(s) => {
                    let value = map.get(str::from_utf8(s.list())?)?;
                    Ok(Type::List(Array::scalar(scalar::boxed_t(o.a, value.clone())?)))
                }
                _ => err!(Domain, "'!' invalid type of list, expected [`X]."),
            };
        })),
        _ => err!(Internal, "TODO(?): More functionality for '$.'."),
    }
}
