use crate::array::each;
use crate::function::{Function, function};
use crate::types::Type;
use crate::types::list::{Array, List};
use crate::types::scalar::{self, Scalar};
use crate::utils::error::{Status, err};
use crate::utils::list::iter_ints;
use crate::utils::symbols::build_rc;

use smallvec::smallvec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(C)]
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
}

// FIXME: Rank isn't passed through these
#[inline]
pub(crate) fn atop_bind(l: Type, r: Type) -> Status<Function> {
    if l.is_instant() && r.is_instant() {
        return err!(Domain);
    }

    if l.is_instant() {
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(
            @op; move |a, b, o| r.dyadic_call(o.a, o.s, l.clone(), b.unwrap_or(a))
        ))
    } else if r.is_instant() {
        let l = unsafe { l.to_function_unchecked() };
        Ok(function!(
            @op; move |a, _, o| l.dyadic_call(o.a, o.s, a, r.clone())
        ))
    } else {
        let l = unsafe { l.to_function_unchecked() };
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(
            @op; move |a, b, o| l.monadic_call(o.a, o.s, r.call_fn(o.a, o.s, a, b)?)
        ))
    }
}

#[inline]
pub(crate) fn hook_default(l: Type, r: Type) -> Status<Function> {
    if l.is_instant() && r.is_instant() {
        return err!(Domain);
    }

    if l.is_instant() {
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(
            @op; move |a, b, o| if let Some(b) = b {
                r.dyadic_call(o.a, o.s, a, b)
            } else { r.dyadic_call(o.a, o.s, l.clone(), a) }
        ))
    } else if r.is_instant() {
        let l = unsafe { l.to_function_unchecked() };
        Ok(function!(
            @op; move |a, b, o|
                l.dyadic_call(o.a, o.s, a, b.unwrap_or_else(|| r.clone()))
        ))
    } else {
        let l = unsafe { l.to_function_unchecked() };
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(
            @op; move |a, b, o| if let Some(b) = b {
                l.dyadic_call(o.a, o.s, a, r.monadic_call(o.a, o.s, b)?)
            } else { l.dyadic_call(o.a, o.s, a.clone(), r.monadic_call(o.a, o.s, a)?) }
        ))
    }
}

#[inline]
pub(crate) fn over_rank(l: Type, r: Type) -> Status<Function> {
    if l.is_instant() {
        return err!(Domain);
    }

    if r.is_instant() {
        let l = unsafe { l.to_function_unchecked() };
        let r = r.to_list()?;

        if r.is_empty() || r.len() > 2 {
            return err!(Domain);
        } else if r.is_scalar() {
            let mut n = iter_ints!(r, |it| it.next().unwrap());
            if n > 99 {
                n = 99
            }
            if n < 0 {
                return err!(Domain);
            }
            l.apply_rm(n as u8);
            l.apply_rd([n as u8, n as u8]);
        } else if r.len() == 2 {
            let mut a;
            let mut b;
            iter_ints!(r, |it| {
                a = it.next().unwrap();
                b = it.next().unwrap();
            });
            if a > 99 {
                a = 99
            }
            if b > 99 {
                b = 99
            }
            if a < 0 || b < 0 {
                return err!(Domain);
            }
            l.apply_rd([a as u8, b as u8]);
        } else {
            return err!(Domain);
        }
        Ok(l)
    } else {
        let l = unsafe { l.to_function_unchecked() };
        let r = unsafe { r.to_function_unchecked() };
        Ok(function!(
            @op; move |a, b, o| l.call_fn(o.a, o.s,
                r.monadic_call(o.a, o.s, a)?,
                b.map(|b| r.monadic_call(o.a, o.s, b)).transpose()?,
            )
        ))
    }
}

#[inline]
pub fn otherwise(l: Type, b: Type) -> Status<Function> {
    let f = l.to_function()?;

    if b.is_instant() {
        Ok(function!(
            @op; move |a, bb, o| {
                let mut f = f.clone();
                if let Some(bb) = bb {
                    if o.rd != [99, 99] {
                        std::hint::cold_path();
                        f = f.apply_rd(o.rd);
                    }
                    match f.dyadic_call(o.a, o.s, a, bb) {
                        Err(_) => Ok(b.clone()),
                        ok => ok,
                    }
                } else {
                    if o.rm != 99 {
                        std::hint::cold_path();
                        f = f.apply_rm(o.rm);
                    }
                    match f.monadic_call(o.a, o.s, a) {
                        Err(_) => Ok(b.clone()),
                        ok => ok,
                    }
                }
            }
        ))
    } else {
        let of = unsafe { b.to_function_unchecked() };
        Ok(function!(
            @op; move |a, bb, o| {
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
            }
        ))
    }
}

#[inline]
pub fn fold(f: Type) -> Status<Function> {
    let f = f.to_function()?;

    Ok(function!(1, [0, 99], true, true, move |a, b, o| {
        if let Some(b) = b {
            each::reduce_groups(&f, a, b, o)
        } else {
            each::reduce(&f, a, o)
        }
    }))
}

#[inline]
pub(crate) fn scan_table(f: Type) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(move |a, b, o| {
        if let Some(b) = b {
            each::table(&f, a, b, o)
        } else {
            each::scan(&f, a, o)
        }
    }))
}

#[inline]
pub(crate) fn tie_commute(f: Type) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(move |a, b, o| {
        if let Some(b) = b {
            f.dyadic_call(o.a, o.s, b, a)
        } else {
            f.dyadic_call(o.a, o.s, a.clone(), a)
        }
    }))
}

#[inline]
pub(crate) fn each(f: Type) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(move |a, b, o| {
        let mut f = f.clone();
        let keys_a = if a.is_map() { a.to_map()?.key_values(o.a) } else { a.to_list() }?;
        if let Some(b) = b {
            let keys_b = if b.is_map() { b.to_map()?.key_values(o.a) } else { b.to_list() }?;
            let da = usize::max(1, usize::min(o.rd[0] as usize, keys_a.dims()));
            let db = usize::max(1, usize::min(o.rd[1] as usize, keys_b.dims()));
            f = f.apply_rd([da as u8 - 1, db as u8 - 1]);
            f.dyadic_call(o.a, o.s, Type::List(keys_a), Type::List(keys_b))
        } else {
            let da = usize::max(1, usize::min(o.rm as usize, keys_a.dims()));
            f = f.apply_rm(da as u8 - 1);
            f.monadic_call(o.a, o.s, Type::List(keys_a))
        }
    }))
}

#[inline]
pub(crate) fn eachatom(f: Type) -> Status<Function> {
    let f = f.to_function()?;
    Ok(function!(0, [0, 0], true, true, move |a, b, o| {
        if let Some(b) = b {
            each::each_atom_dyad(&f, a, b, o)
        } else {
            each::each_atom_monad(&f, a, o)
        }
    }))
}

#[inline]
pub(crate) fn repeat_until(l: Type, r: Type) -> Status<Function> {
    let f = l.to_function()?;

    if r.is_scalar() {
        let count = iter_ints!(unsafe { r.to_list_unchecked() }, |it| it.next().unwrap());
        if count < 0 {
            return err!(Domain);
        }

        Ok(function!(move |mut a, b, o| {
            let mut f = f.clone();
            if let Some(mut b) = b {
                if o.rd != [99, 99] {
                    f = f.apply_rd(o.rd);
                }
                for _ in 0..count {
                    b = f.dyadic_call(o.a, o.s, a.clone(), b)?;
                }
                Ok(b)
            } else {
                if o.rm != 99 {
                    f = f.apply_rm(o.rm);
                }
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
                return err!(Domain);
            }
        }

        Ok(function!(move |a, b, o| {
            let mut f = f.clone();
            if let Some(b) = b {
                if o.rd != [99, 99] {
                    f = f.apply_rd(o.rd);
                }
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
                if o.rm != 99 {
                    f.apply_rm(o.rm);
                }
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
        let cond = unsafe { r.as_function_unchecked().clone() };
        Ok(function!(move |mut a, b, o| {
            let mut f = f.clone();
            if let Some(b) = b {
                if o.rd != [99, 99] {
                    f = f.apply_rd(o.rd);
                }
                let mut p = f.dyadic_call(o.a, o.s, a, b.clone())?;
                loop {
                    p = f.dyadic_call(o.a, o.s, p, b.clone())?;
                    let list = cond.monadic_call(o.a, o.s, p.clone())?.to_list()?;
                    if list.is_truthy() {
                        break;
                    }
                }
                Ok(p)
            } else {
                let mut p;
                if o.rm != 99 {
                    f = f.apply_rm(o.rm);
                }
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
        err!(Domain)
    }
}
