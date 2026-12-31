#![allow(unused_variables)]

use std::collections::{HashMap, HashSet};
use std::hint::{self, cold_path};
use std::ops::*;
use std::rc::Rc;

use crate::array::arith::*;
use crate::array::cast::Castable;
use crate::array::each;
use crate::array::manip;
use crate::array::ord;
#[cfg(feature = "rand")]
use crate::array::rand::{
    shuffle as array_shuffle, shuffle_inner, shuffle_inner_upto, shuffle_upto,
};

use crate::check;
use crate::function::Opts;
use crate::types::Type;
use crate::types::list::{Array, INLINE_SIZE, List};
use crate::types::map::Map;
use crate::types::scalar::{self, Boxed, Scalar};

use crate::utils;
use utils::error::{Status, err};
use utils::function::*;
use utils::list::*;
use utils::number::ZERO;
use utils::symbols::*;

use List::*;

use ordered_float::{Float, OrderedFloat};
#[cfg(feature = "rand")]
use rand::RngExt;
use smallvec::{SmallVec, smallvec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Symbol {
    /// `+`
    Plus = 0, // NOTE: Don't make this non-zero
    /// `+:`
    PlusColon,
    /// `-`
    Dash,
    /// `-:`
    DashColon,
    /// `*`
    Star,
    /// `%`
    Percent,
    /// `%:`
    PercentColon,
    /// `|`
    Pipe,
    /// `|:`
    PipeColon,
    /// `|.`
    PipeDot,
    /// `!`
    Exclamation,
    /// `<`
    LeftArrow,
    /// `<:`
    LeftArrowColon,
    /// `<.`
    LeftArrowDot,
    /// `>`
    RightArrow,
    /// `>:`
    RightArrowColon,
    /// `>.`
    RightArrowDot,
    /// `^`
    Caret,
    /// `$`
    Dollar,
    /// `[`
    LeftBracket,
    /// `]`
    RightBracket,
    /// `?`
    Question,
    /// `?:`
    QuestionColon,
    /// `?.`
    QuestionDot,
    /// `=`
    Equal,
    /// `~`
    Tilde,
    /// `~:`
    TildeColon,
    /// `,`
    Comma,
    /// `,:`
    CommaColon,
    /// `;`
    Semicolon,
    /// `#`
    Hashtag,
    /// `#:`
    HashtagColon,
    /// `#.`
    HashtagDot,
    /// `{`
    LeftCurly,
    /// `}`
    RightCurly,
}

// plusm | + | 0 | Absolute value / Cast to int
pub(super) fn abs(a: List, _: &Opts) -> Status<List> {
    match a {
        Integers(mut l) => {
            for_0!(l; [v] = v.abs());
            Ok(Integers(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = v.abs());
            l.cast_i64().map(Integers)
        }
        Booleans(b) => b.cast_i64().map(Integers),
        String(s) => s.cast_i64().map(Integers),
        Boxes(b) => unsafe {
            Array::alloc_iter(b.rank(), b.list().into_iter().map(|b| b.addr() as i64))
        },
    }
}

// plusd | + | 0, 0 | Addition
pub(super) fn add(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else {
        maybe_apply!([scalar] o, a, b, add::generic_op(a, b))
    }
}

// pluscolonm | +: | 0 | Double
pub(super) fn double(a: List, _: &Opts) -> Status<List> {
    match a {
        Integers(mut l) => {
            for_0!(l; [v] = *v * 2);
            Ok(Integers(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = *v * 2.);
            Ok(Doubles(l))
        }
        Booleans(b) => unsafe {
            Array::alloc_iter(b.rank(), b.list().into_iter().map(|b| *b as u8 as i64 * 2))
        },
        String(mut s) => {
            for_0!(s; [v] = *v * 2);
            Ok(String(s))
        }
        Boxes(b) => err!(Box),
    }
}

// pluscolond | +: | 0, 0 | Wrapping add / Boolean XOR
pub(super) fn abssum(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else if a.get_type() == b'B' && b.get_type() == b'B' {
        maybe_apply!([scalar] o, a, b, unsafe { each::scalar_xor(a, b) })
    } else {
        maybe_apply!([scalar] o, a, b, wrapping_add::generic_op(a, b))
    }
}

// dashm | - | 0 | Negate / Swap case / Boolean NOT
pub(super) fn negate(a: List, _: &Opts) -> Status<List> {
    match a {
        Integers(mut l) => {
            for_0!(l; [v] = v.neg());
            Ok(Integers(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = v.neg());
            Ok(Doubles(l))
        }
        Booleans(mut b) => {
            for_0!(b; [v] = !*v);
            Ok(Booleans(b))
        }
        String(mut s) => {
            for_0!(s; [v] = if v.is_ascii_uppercase() {
                v.to_ascii_lowercase()
            } else {
                v.to_ascii_uppercase()
            });
            Ok(String(s))
        }
        Boxes(b) => err!(Box),
    }
}

// dashd | - | 0, 0 | Subtraction
pub(super) fn sub(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else {
        maybe_apply!([scalar] o, a, b, sub::generic_op(a, b))
    }
}

// dashcolonm | -: | 0 | Halve
pub(super) fn halve(a: List, _: &Opts) -> Status<List> {
    match a {
        Integers(l) => unsafe {
            // NOTE: Should this preserve being an integer?
            // casting then mutating is 2 passes vs. this, which is 1.
            Array::alloc_iter(l.rank(), l.list().into_iter().map(|v| v.to_float().unwrap() / 2.))
        },
        Doubles(mut l) => {
            for_0!(l; [v] = *v / 2.);
            Ok(Doubles(l))
        }
        Booleans(b) => unsafe {
            Array::alloc_iter(
                b.rank(),
                b.list().into_iter().map(|b| OrderedFloat(if *b { 0.5 } else { 0. })),
            )
        },
        String(mut s) => {
            for_0!(s; [v] = *v / 2);
            Ok(String(s))
        }
        Boxes(b) => err!(Box),
    }
}

// dashcolond | -: | 0, 0 | Abs diff
pub(super) fn absdiff(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else {
        // NOTE: Currently this is a bit inefficient, not to mention it
        // does not work correctly for strings
        maybe_apply!([scalar] o, a, b, {
            let mut res = sub::generic_op(a, b)?;
            if let Ok(ints) = res.listi_mut() {
                for i in ints.iter_mut() {
                    *i = i.abs();
                }
            } else if let Ok(floats) = res.listf_mut() {
                for i in floats.iter_mut() {
                    *i = i.abs();
                }
            }

            Ok(res)
        })
    }
}

// starm | * | 0 | Sign / Case
pub(super) fn signum(a: List, _: &Opts) -> Status<List> {
    match a {
        Integers(mut l) => {
            for_0!(l; [v] = v.signum());
            Ok(Integers(l))
        }
        Doubles(mut l) => {
            // NOTE: This would be better as a single pass. `cast_i64_with(|v| v.signum())`
            for_0!(l; [v] = v.signum());
            l.cast_i64().map(Integers)
        }
        Booleans(b) => b.cast_i64().map(Integers),
        String(s) => unsafe {
            Array::alloc_iter(
                s.rank(),
                s.list().into_iter().map(|c| match c {
                    b'A'..=b'Z' => 1i64,
                    b'a'..=b'z' => -1i64,
                    _ => 0i64,
                }),
            )
        },
        Boxes(b) => unsafe { Array::alloc_iter(b.rank(), std::iter::repeat_n(0i64, b.len())) },
    }
}

// stard | * | 0, 0 | Multiplication / Boolean AND
pub(super) fn mul(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else if a.get_type() == b'B' && b.get_type() == b'B' {
        maybe_apply!([scalar] o, a, b, unsafe { each::scalar_and(a, b) })
    } else {
        maybe_apply!([scalar] o, a, b, mul::generic_op(a, b))
    }
}

// percentm | % | 0 | Reciprocal / Mask
pub(super) fn reciprocal(a: List, o: &Opts) -> Status<List> {
    match a {
        Integers(l) => {
            let mut l = l.cast_f64().unwrap();
            for_0!(l; [v] = v.recip());
            Ok(Doubles(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = v.recip());
            Ok(Doubles(l))
        }
        // NOTE: Could drop `ranked` for `build_rc` directly
        Booleans(b) => {
            let ranks = b.ranked(1)?;
            match b.rank()[0] {
                0..=8 => {
                    let mut rank = SmallVec::from_slice(&b.rank()[1..]);
                    if rank.is_empty() {
                        rank.push(1);
                    }

                    let rc: Rc<[u8]> = ranks
                        .iter()
                        .map(|a| {
                            let len = a.len() - 1;
                            a.list()
                                .iter()
                                .enumerate()
                                .fold(0u8, |acc, (i, &b)| acc | ((b as u8) << (len - i)))
                        })
                        .collect();
                    Ok(String(Array::new(rc, rank.len(), rank)))
                }
                9..=64 => {
                    let mut rank = SmallVec::from_slice(&b.rank()[1..]);
                    if rank.is_empty() {
                        rank.push(1);
                    }

                    let rc: Rc<[i64]> = ranks
                        .iter()
                        .map(|a| {
                            let len = a.len() - 1;
                            a.list()
                                .iter()
                                .enumerate()
                                .fold(0i64, |acc, (i, &b)| acc | ((b as u8 as i64) << (len - i)))
                        })
                        .collect();
                    Ok(Integers(Array::new(rc, rank.len(), rank)))
                }
                n => err!(Domain, format!("'%' invalid length of boolean mask: {n} > 64.")),
            }
        }
        String(s) => {
            let mut l = s.cast_f64().unwrap();
            for_0!(l; [v] = v.recip());
            Ok(Doubles(l))
        }
        Boxes(b) => err!(Box),
    }
}

// percentd | % | 0, 0 | Division
pub(super) fn div(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else {
        maybe_apply!([scalar] o, a, b, div::generic_op(a, b))
    }
}

// percentcolonm | %: | 0 | Sqrt
pub(super) fn sqrt(a: List, o: &Opts) -> Status<List> {
    match a {
        Integers(l) => {
            let mut l = l.cast_f64().unwrap();
            for_0!(l; [v] = v.sqrt());
            Ok(Doubles(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = v.sqrt());
            Ok(Doubles(l))
        }
        Booleans(b) => {
            err!(Internal, "TODO: %: A | [`B] A")
        }
        String(mut s) => {
            for_0!(s; [v] = v.isqrt());
            Ok(String(s))
        }
        Boxes(b) => err!(Box),
    }
}

// percentcolond | %: | 0, 0 | Nth root
pub(super) fn nth_root(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else {
        // TODO: Maybe change this? A bit inefficient
        let recips = reciprocal(a, o)?;
        maybe_apply!([scalar] o, recips, b, pow::generic_op(b, recips))
    }
}

// pipem | | | 0 | Boolean NOT
pub(super) fn not(a: List, _: &Opts) -> Status<List> {
    match a {
        Integers(l) => {
            let mut l = l.cast_bool().unwrap();
            for_0!(l; [v] = !*v);
            Ok(Booleans(l))
        }
        Doubles(l) => {
            let mut l = l.cast_bool().unwrap();
            for_0!(l; [v] = !*v);
            Ok(Booleans(l))
        }
        Booleans(mut b) => {
            for_0!(b; [v] = !*v);
            Ok(Booleans(b))
        }
        String(mut s) => {
            // `!(<u8 as Scalar>::to_bool)` is the same as the below `== 0`
            for_0!(s; [v] = (*v == 0) as u8);
            // SAFETY: above loop will copy if non-unique
            let b: Array<bool> = unsafe { std::mem::transmute(s) };
            Ok(Booleans(b))
        }
        Boxes(b) => err!(Box),
    }
}

// piped | | | 0, 0 | Residue (Modulus) / Boolean OR
pub(super) fn residue(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else if a.get_type() == b'B' && b.get_type() == b'B' {
        maybe_apply!([scalar] o, a, b, unsafe { each::scalar_or(a, b) })
    } else {
        maybe_apply!([scalar] o, a, b, rem::generic_op(b, a))
    }
}

// pipecolonm | |: | 0 | Descend
pub(super) fn descend(a: List, o: &Opts) -> Status<List> {
    let s = o.s.borrow();
    let i = s.internals.borrow();
    let rangei = i.get_internal_rangei();

    maybe_apply!([scalar] o, a, {
        if a.is_scalar() {
            if a.get_type() == b'C' {
                let end = unsafe { a.listc_unchecked()[0] };
                Array::<u8>::range(if end < 97 { b'A' } else { b'a' }, end, true)
            } else if a.get_type() == b'I' {
                let end = unsafe { a.listi_unchecked()[0] };
                Array::<i64>::range(rangei as u8 as i64, end, true, rangei)
            } else {
                iter_ints!(a, |it| {
                    let end = it.next().unwrap();
                    Array::<i64>::range(rangei as u8 as i64, end, true, rangei)
                })
            }
        } else if a.get_type() == b'C' {
            unsafe {
                let list = a.listc_unchecked();
                Array::try_alloc_iter(a.rank(), list.iter().map(|&end| {
                    scalar::boxed(&o.a, Array::<u8>::range(if end < 97 { b'A' } else { b'a' }, end, true)?)
                })).map(Boxes)
            }
        } else if a.get_type() == b'I' {
            unsafe {
                let list = a.listi_unchecked();
                Array::try_alloc_iter(a.rank(), list.iter().map(|&end| {
                    scalar::boxed(&o.a, Array::<i64>::range(rangei as u8 as i64, end, true, rangei)?)
                })).map(Boxes)
            }
        } else {
            iter_ints!(a, |list| unsafe {
                Array::try_alloc_iter(a.rank(), list.map(|end| {
                    scalar::boxed(&o.a, Array::<i64>::range(rangei as u8 as i64, end, true, rangei)?)
                })).map(Boxes)
            })
        }
    })
}

// pipecolond | |: | 1, 99 | Axes
pub(super) fn axes(a: List, b: List, o: &Opts) -> Status<List> {
    maybe_apply!([within] o, a, b, {
        let rank = b.rank();
        let mut f = Vec::with_capacity(a.len());
        iter_ints!(a, |indices| {
            for (i, idx) in indices.enumerate() {
                if i >= b.dims() || idx < 0 {
                    return err!(Domain, "'|:' provided invalid axes.");
                }
                let idx = idx as usize;
                f.push(rank[idx]);
            }
        });
        b.with_rank(&f)
    })
}

// pipedotm | |. | 99 | Reverse
pub(super) fn rev(mut a: List, o: &Opts) -> Status<List> {
    if a.len() <= 1 || o.rm == 0 {
        cold_path();
        return Ok(a);
    }

    if o.rm as usize >= a.dims() {
        let dims = a.dims();
        let size: usize = a.len() / a.rank()[dims - 1];
        with_list!(&mut a, |a| {
            let mut runs = a.list_mut().chunks_exact_mut(size);
            while let (Some(l), Some(r)) = (runs.next(), runs.next_back()) {
                unsafe {
                    // SAFETY: chunks_exact_mut returns non-overlapping mutable slices of size based
                    // on provided rank, this is calculated from the returned `r`, ensuring the size
                    // is correct.
                    std::ptr::swap_nonoverlapping(l.as_mut_ptr(), r.as_mut_ptr(), size);
                }
            }
        })
    } else {
        let rm = o.rm as usize;
        let lsize = a.rank()[..rm].iter().product();
        let tsize = lsize / a.rank()[rm - 1];
        with_list!(&mut a, |a| {
            for chunk in a.list_mut().chunks_exact_mut(lsize) {
                let mut runs = chunk.chunks_exact_mut(tsize);
                while let (Some(l), Some(r)) = (runs.next(), runs.next_back()) {
                    unsafe {
                        // SAFETY: See above
                        std::ptr::swap_nonoverlapping(l.as_mut_ptr(), r.as_mut_ptr(), tsize);
                    }
                }
            }
        })
    }

    Ok(a)
}

// pipedotd | |. | 0, 99 | Rotate
pub(super) fn rot(a: List, b: List, o: &Opts) -> Status<List> {
    maybe_apply!(o.rd[1] as usize >= b.dims(), &o.a, b, o.rd[1], {
        let trailing_rank = a.rank();
        let dims = b.dims() as u8;
        with_list!(b, |b| {
            let mut b = b;
            let v = build_rc(a.len() * b.len(), |v| {
                let (runs, r) = applym(&mut b, dims - 1);
                let size: usize = r.iter().product();
                iter_ints!(a, |it| for c in it {
                    let c = c.to_num()?;
                    let rev = c < 0;
                    let l = runs.len();
                    let i = c.abs() as usize % l;
                    if !rev {
                        for j in (i..l).chain(0..i) {
                            v.extend(runs[j]);
                        }
                    } else {
                        for j in (l - i..l).chain(0..l - i) {
                            v.extend(runs[j])
                        }
                    }
                });
                Ok(())
            })?;
            let mut rank = SmallVec::from_slice(b.rank());
            if trailing_rank != &[1] {
                rank.extend_from_slice(trailing_rank);
            }
            Ok(List::from(Array::new(v, rank.len(), rank)))
        })
    })
}

// exclamationm | ! | 0 | Factorial
pub(super) fn factorial(a: List, o: &Opts) -> Status<List> {
    match a {
        Integers(mut i) => {
            for_0!(i; [n] = match *n {
                ..0 => {
                    hint::cold_path();
                    return err!(NaN, "'!' on negative number.");
                }
                0 => 1,
                n => (1..=n).product(),
            });
            Ok(Integers(i))
        }
        Doubles(d) => {
            let mut i = d.cast_i64().unwrap();
            for_0!(i; [n] = match *n {
                ..0 => {
                    hint::cold_path();
                    return err!(NaN, "'!' on negative number.");
                }
                0 => 1,
                n => (1..=n).product(),
            });
            Ok(Integers(i))
        }
        a => {
            let rank = a.rank();
            iter_ints!(a, |it| unsafe {
                Array::try_alloc_iter(
                    rank,
                    it.map(|n| match n {
                        ..0 => {
                            hint::cold_path();
                            err!(NaN, "'!' on negative number.")
                        }
                        0 => Ok(1),
                        n => Ok((1..=n).product()),
                    }),
                )
            }
            .map(List::from))
        }
    }
}

// exclamationd | ! | 0, 0 | Binomial / Join / Find / Map / Format
pub(super) fn binom(a: Type, b: Type, o: &Opts) -> Status<Type> {
    // Join
    if a.is_map() && b.is_map() {
        let mut a = unsafe { a.to_map_unchecked() };
        let b = unsafe { b.to_map_unchecked() };
        for (key, value) in b.into_inner() {
            if a.has(&key) {
                continue;
            }
            a.insert(key, value);
        }
        return Ok(Type::Map(a));
    // Find
    } else if a.is_map() {
        let a = unsafe { a.to_map_unchecked() };
        let b = b.to_list()?;

        // NOTE: currently `u'..'` needs to be boxed. There aren't flags for lists,
        // so this is probably better behavior anyways, as there is no difference
        // internally between `u'..'` and something like `~5`
        return match b {
            Boxes(mut b) => {
                for_0!(b; [k] = {
                    let key = k.unbox().as_list()?.as_str()?;
                    let value = a.get(&key)?;
                    scalar::boxed_t(o.a, value.clone())?
                });
                Ok(Type::List(Boxes(b)))
            }
            String(s) => {
                let value = a.get(str::from_utf8(s.list())?)?;
                Ok(Type::List(Array::scalar(scalar::boxed_t(o.a, value.clone())?)))
            }
            _ => err!(Domain, "'!' invalid type of list, expected [`X]."),
        };
    }

    match (a.to_list()?, b.to_list()?) {
        // Map
        (Boxes(a), Boxes(b)) => {
            if a.len() != b.len() {
                hint::cold_path();
                return err!(Domain, "'!' keys and values must match in length.");
            }
            let mut map = Map::new();
            for (a, b) in a.list().iter().zip(b.list()) {
                let key = a.unbox().as_list()?.as_str()?;
                let value = b.unbox();
                map.insert(&key, value.clone());
            }
            Ok(Type::Map(map))
        }
        (String(a), String(b)) => manip::format_string(a, Ok(b)).map(|a| Type::List(String(a))),
        (String(a), Boxes(b)) => manip::format_string(a, Err(b)).map(|a| Type::List(String(a))),
        // Binomial
        (a, b) => binomial(a, b, o).map(Type::List),
    }
}

#[inline(never)]
fn binomial(a: List, b: List, o: &Opts) -> Status<List> {
    maybe_apply!([scalar] o, a, b, binom::generic_op(a, b))
}

// leftarrowm | < | 99 | Box
pub(crate) fn boxed(a: Type, o: &Opts) -> Status<Type> {
    Ok(scalar::boxed_t(&o.a, a)?.into())
}

// leftarrowd | < | 0, 0 | Less than
pub(crate) fn lt(a: List, b: List, o: &Opts) -> Status<List> {
    ord::lt(a, b, o)
}

// leftarrowcolonm | <: | 99 | Grade Up
pub(crate) fn gradeup(a: List, o: &Opts) -> Status<List> {
    maybe_apply!([within] o, a, {
        if a.is_scalar() {
            return Ok(a);
        }
        let len = a.rank()[a.dims() - 1];
        let indices = build_rc(len, |v| {
            for i in 0..len as i64 {
                v.push(i);
            }
            Ok(())
        })?;

        // SAFETY: indices isn't shared, so this is fine (to the degree that is expected from this
        // awful code)
        let s = unsafe {
            std::slice::from_raw_parts_mut(indices.as_ptr() as *mut i64, len)
        };

        let l = a.ranked(a.dims() - 1)?;
        s.sort_by(|&i, &j| unsafe {
            check!(i >= 0 && j >= 0);
            l.get_unchecked(i as usize).cmp(l.get_unchecked(j as usize))
        });

        Ok(Array::new_1d(indices))
    })
}

// leftarrowcolond | <: | 0, 0 | LTE
pub(crate) fn lte(a: List, b: List, o: &Opts) -> Status<List> {
    ord::lte(a, b, o)
}

// leftarrowdotm | <. | 0 | Floor
pub(super) fn floor(a: List, _: &Opts) -> Status<List> {
    match a {
        Boxes(b) => {
            cold_path();
            err!(Box)
        }
        Doubles(mut l) => {
            for_0!(l; [v] = v.floor());
            Ok(Doubles(l))
        }
        list => Ok(list),
    }
}

// leftarrowdotd | <. | 0, 0 | Min
pub(super) fn min(a: List, b: List, o: &Opts) -> Status<List> {
    if o.rd != [0, 0] {
        cold_path();
        return maybe_apply!([within] o, a, b, Ok(std::cmp::min(a, b)));
    }

    min::generic_op(a, b)
}

// rightarrowm | > | 99 | Unbox / First
pub(crate) fn unbox(a: Type, o: &Opts) -> Status<Type> {
    let mut a = a.to_list()?;
    if a.get_type() == b'X' && a.is_scalar() {
        let f = unsafe { a.listx_unchecked().get_unchecked(0) };
        Ok(unsafe { f.get() })
    } else if a.is_empty() {
        cold_path();
        Ok(a.into())
    } else {
        Ok(Type::from(a.nth(0)))
    }
}

// rightarrowd | > | 0, 0 | Greater than
pub(crate) fn gt(a: List, b: List, o: &Opts) -> Status<List> {
    ord::gt(a, b, o)
}

// rightarrowcolonm | >: | 99 | Grade Down
pub(crate) fn gradedown(a: List, o: &Opts) -> Status<List> {
    maybe_apply!([within] o, a, {
        if a.is_scalar() {
            return Ok(a);
        }
        let len = a.rank()[a.dims() - 1];
        let indices = build_rc(len, |v| {
            for i in 0..len as i64 {
                v.push(i);
            }
            Ok(())
        })?;

        // SAFETY: indices isn't shared, so this is fine (to the degree that is expected from this
        // awful code)
        let s = unsafe {
            std::slice::from_raw_parts_mut(indices.as_ptr() as *mut i64, len)
        };

        let l = a.ranked(a.dims() - 1)?;
        s.sort_by(|&i, &j| unsafe {
            check!(i >= 0 && j >= 0);
            l.get_unchecked(j as usize).cmp(l.get_unchecked(i as usize))
        });

        Ok(Array::new_1d(indices))
    })
}

// rightarrowcolond | >: | 0, 0 | GTE
pub(crate) fn gte(a: List, b: List, o: &Opts) -> Status<List> {
    ord::gte(a, b, o)
}

// rightarrowdotm | >. | 0 | Ceil
pub(super) fn ceil(a: List, _: &Opts) -> Status<List> {
    match a {
        Boxes(b) => {
            cold_path();
            err!(Box)
        }
        Doubles(mut l) => {
            for_0!(l; [v] = v.ceil());
            Ok(Doubles(l))
        }
        list => Ok(list),
    }
}

// rightarrowdotd | >. | 0, 0 | Max
pub(super) fn max(a: List, b: List, o: &Opts) -> Status<List> {
    if o.rd != [0, 0] {
        cold_path();
        return maybe_apply!([within] o, a, b, Ok(std::cmp::max(a, b)));
    }

    max::generic_op(a, b)
}

// caretm | ^ | 0 | Exponential
pub(super) fn exp(a: List, o: &Opts) -> Status<List> {
    match a {
        Integers(l) => unsafe {
            Array::alloc_iter(l.rank(), l.list().into_iter().map(|&b| b.to_float().unwrap().exp()))
        },
        Doubles(mut l) => {
            for_0!(l; [v] = v.exp());
            Ok(Doubles(l))
        }
        Booleans(b) => unsafe {
            Array::alloc_iter(
                b.rank(),
                b.list().into_iter().map(|&b| OrderedFloat(b as u8 as f64).exp()),
            )
        },
        String(s) => unsafe {
            Array::alloc_iter(s.rank(), s.list().into_iter().map(|&c| OrderedFloat(c as f64).exp()))
        },
        Boxes(b) => err!(Box),
    }
}

// caretd | ^ | 0, 0 | Pow
pub(super) fn pow(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(b)
    } else if b.is_empty() {
        cold_path();
        Ok(a)
    } else {
        maybe_apply!([scalar] o, a, b, pow::generic_op(b, a))
    }
}

// dollarm | $ | 99 | Shape
pub(crate) fn shape(a: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        Ok(Array::scalar(0_i64))
    } else {
        maybe_apply!(o.rm as usize >= a.dims(), &o.a, a, o.rm, unsafe {
            Array::alloc_iter(&[a.dims()], a.rank().iter().map(|n| *n as i64))
        })
    }
}

// For dyadic '$'
macro_rules! calc_shape {
    ($a:ident, $b:ident) => {{
        iter_floats!($a, |r| {
            // Check for interpreted rank values
            let mut rank: SmallVec<[usize; $crate::types::list::INLINE_SIZE]> =
                SmallVec::with_capacity($a.len());
            let mut prod = 1;
            let mut i = None;
            for (j, r) in r.enumerate() {
                if r != OrderedFloat::infinity() && r != OrderedFloat::neg_infinity() && r != -1. {
                    let r: usize = Ord::max(ZERO, r).to_num()? as usize;
                    rank.push(r);
                    prod *= r;
                } else {
                    rank.push(0);
                    i = Some(j);
                }
            }
            i.map_or(Ok(()), |i| {
                if $b.len() % prod != 0 {
                    err!(Rank, "'$' shape cannot be inferred")
                } else {
                    rank[i] = $b.len() / prod;
                    Ok(())
                }
            })?;
            rank
        })
    }};
}

// dollard | $ | 1, 99 | Reshape
pub(crate) fn reshape(a: List, b: List, o: &Opts) -> Status<List> {
    if a.dims() <= o.rd[0] as usize {
        let mut rank = calc_shape!(a, b);
        if b.dims() <= o.rd[1] as usize {
            return b.with_rank(&rank);
        } else {
            with_list!(b, |b| {
                let r = &b.rank()[0..o.rd[1] as usize];
                let v = build_rc(
                    b.len() / r.iter().product::<usize>() * rank.iter().product::<usize>(),
                    |v| {
                        for_n!(b, o.rd[1] as usize; [(b, r)] {
                            let size = rank.iter().product();
                            v.extend_iter(b.into_iter().copied().cycle().take(size));
                        });
                        Ok(())
                    },
                )?;
                rank.extend(b.rank()[o.rd[1] as usize..].iter().copied());
                return Ok(List::from(Array::new(v, rank.len(), rank)));
            });
        }
    }

    apply_loosed(&o.a, a, b, o.rd, |a, b| {
        let rank = calc_shape!(a, b);
        b.with_rank(&rank)
    })
}

// lbracketm / rbracketm | [ / ] | 99 | Identity
pub(super) const fn identity(a: Type, o: &Opts) -> Status<Type> {
    Ok(a)
}

// lbracketd | [ | 99, 99 | Left
#[inline(always)]
pub(super) fn left(a: Type, b: Type, o: &Opts) -> Status<Type> {
    if o.rd == [99, 99] || !a.is_list() && !b.is_list() {
        Ok(a)
    } else if !b.is_list() {
        cold_path();
        Ok(a)
    } else if !a.is_list() {
        cold_path();
        let b = b.to_list()?;
        let boxed = scalar::boxed_t(&o.a, a)?;
        maybe_apply!(o.rd[1] as usize >= b.dims(), &o.a, b, o.rd[1], Ok(Array::scalar(boxed)))
            .map(Type::List)
    } else {
        let a = a.to_list()?;
        let b = b.to_list()?;
        maybe_apply!([within] o, a, b, Ok(a)).map(Type::List)
    }
}

// rbracketd | ] | 99, 99 | Right
#[inline(always)]
pub(super) fn right(a: Type, b: Type, o: &Opts) -> Status<Type> {
    if o.rd == [99, 99] || !a.is_list() && !b.is_list() {
        Ok(b)
    } else if !b.is_list() {
        cold_path();
        let a = a.to_list()?;
        let boxed = scalar::boxed_t(&o.a, b)?;
        maybe_apply!(o.rd[0] as usize >= a.dims(), &o.a, a, o.rd[0], Ok(Array::scalar(boxed)))
            .map(Type::List)
    } else if !a.is_list() {
        cold_path();
        Ok(b)
    } else {
        let a = a.to_list()?;
        let b = b.to_list()?;
        maybe_apply!([within] o, a, b, Ok(b)).map(Type::List)
    }
}

// questionm | ? | 99 | Dedup
pub(super) fn dedup(a: List, o: &Opts) -> Status<List> {
    if o.rm == 0 || a.dims() == 1 {
        with_list!(a, |a| {
            let mut m = HashSet::new();
            let it = a.list().iter().copied().filter(|s| m.insert(*s)).collect::<Rc<_>>();
            Ok(List::from(Array::new_1d(it)))
        })
    } else {
        with_list!(a, |a| {
            let rank = a.rank();
            let ldims = usize::min(o.rm as usize, usize::max(a.dims(), 1) - 1);
            let runs = a.ranked(ldims)?;
            let mut m = HashSet::new();
            let mut is = Vec::with_capacity(runs.len());
            for (i, l) in runs.iter().enumerate() {
                if m.insert(l) {
                    is.push(i);
                }
            }
            let rc = build_rc(
                m.len() * &rank[..ldims].iter().chain(std::iter::once(&1)).product::<usize>(),
                |v| {
                    for l in is {
                        v.extend(runs[l].list());
                    }
                    Ok(())
                },
            )?;

            let mut rank = SmallVec::from_slice(&rank[..ldims]);
            if rank.is_empty() {
                rank.push(1);
            }
            rank.push(m.len());
            Ok(List::from(Array::new(rc, a.dims(), rank)))
        })
    }
}

// questiond | ? | 99, 1 | Group
pub(super) fn group(a: List, b: List, o: &Opts) -> Status<List> {
    if b.is_empty() {
        return err!(Domain, "'?' was provided empty group indices.");
    }
    if a.is_empty() {
        return Ok(a);
    }

    let ldims = usize::min(o.rm as usize, usize::max(a.dims(), 1) - 1);
    let rank: SmallVec<[usize; 4]> = SmallVec::from(a.rank());
    let dims = a.dims();
    let runs = a.ranked(ldims)?;

    let mut build: Vec<List> = Vec::with_capacity(b.len() / b.rank()[0]);
    let r = b.rank()[0];
    for b in b.ranked(1)? {
        if rank[ldims] != b.len() {
            return err!(Domain, "'A ? B': #B must match #A.");
        }
        let mut map: HashMap<i64, Vec<List>> = HashMap::new();
        let bucket = iter_ints!(b, |it| it.collect::<Vec<i64>>());
        for i in 0..=*bucket.iter().max().unwrap() {
            map.insert(i, vec![]);
        }

        for (i, run) in runs.iter().cloned().enumerate() {
            if bucket[i] < 0 {
                continue; // discard negative groups
            }
            map.get_mut(&bucket[i]).unwrap().push(run);
        }

        let len = map.len();
        let mut construct = vec![List::empty(); len];
        for (key, value) in map.into_iter() {
            if !value.is_empty() {
                construct[key as usize] = List::unranked(&o.a, ldims, &rank[..ldims], value)?;
            };
        }
        build.push(Boxes(unsafe {
            Array::try_alloc_iter(&[len], construct.into_iter().map(|n| scalar::boxed(&o.a, n)))?
        }));
    }

    if build.len() == 1 {
        let b = build.remove(0);
        Ok(b)
    } else {
        List::unranked(&o.a, dims, &rank, build)
    }
}

// questioncolonm | ?: | 99 | Shuffle
#[cfg(feature = "rand")]
pub(super) fn shuffle(a: List, o: &Opts) -> Status<List> {
    if a.is_empty() || o.rm == 0 {
        cold_path();
        return Ok(a);
    }

    let mut rng = rand::rng();
    let rm = o.rm as usize;
    if rm >= a.dims() {
        let last = a.dims() - 1;
        array_shuffle(&mut rng, a, last)
    } else {
        with_list!(a, |a| {
            let rc = build_rc(a.len(), |v| {
                for sub in a.ranked(rm)? {
                    v.extend(shuffle_inner(&mut rng, sub, rm - 1)?.list());
                }
                Ok(())
            })?;
            Ok(List::from(Array::new(rc, a.dims(), SmallVec::from_slice(a.rank()))))
        })
    }
}
#[cfg(not(feature = "rand"))]
pub(super) fn shuffle(_: List, _: &Opts) -> Status<List> {
    err!(Internal, "'?:' 'rand' feature disabled.")
}

// questioncolond | ?: | 99, 99 | Without
// NOTE: Lazy implementation, could be better
pub(super) fn without(a: List, b: List, o: &Opts) -> Status<List> {
    let ldims = usize::min(o.rd[0] as usize, usize::max(a.dims(), 1) - 1);
    let rdims = usize::min(o.rd[1] as usize, usize::max(a.dims(), 1) - 1);
    let vals = a.ranked(ldims)?;
    let filter = b.ranked(rdims)?;
    let mut m = HashSet::new();
    for f in filter {
        m.insert(f);
    }

    let vals = vals.into_iter().filter(|v| !m.contains(v)).collect();
    List::unranked(&o.a, 0, &[], vals)
}

// questiondotm | ?. | 0 | Roll
#[cfg(feature = "rand")]
pub(super) fn roll(a: List, o: &Opts) -> Status<List> {
    let mut v = Vec::with_capacity(a.len());
    let mut rng = rand::rng();
    iter_ints!(a, |it| for num in it {
        match num {
            0 => v.push(Array::scalar(rng.random::<bool>())),
            1 => v.push(Array::scalar(OrderedFloat(rng.random::<f64>()))),
            n => v.push(Array::scalar(rng.random_range(0..n))),
        }
    });

    List::unranked(&o.a, 0, a.rank(), v)
}
#[cfg(not(feature = "rand"))]
pub(super) fn roll(_: List, _: &Opts) -> Status<List> {
    err!(Internal, "'?.' 'rand' feature disabled.")
}

// questiondotd | ?. | 0, 99 | Deal
#[cfg(feature = "rand")]
pub(super) fn deal(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        return Ok(b);
    } else if o.rd[0] != 0 {
        cold_path();
        return err!(Domain, "'?.' left rank must be 0.");
    }

    let mut rng = rand::rng();
    maybe_apply!([within] o, a, b, {
        let m = iter_ints!(a, |it| it.next().unwrap());
        if b.is_scalar() {
            let n = iter_ints!(b, |it| it.next().unwrap());
            if 0 > m || m > n {
                cold_path();
                return err!(Domain, format!("'?.' invalid bounds: {m} ?. {n}"));
            }
            let m = m as usize;

            // NOTE: Range always exclusive, starts from '0' irregardless of `[]RANGEI`
            let Ok(Integers(range)) = Array::<i64>::range(0, n, false, false) else {
                unreachable!();
            };
            shuffle_inner_upto(&mut rng, range, 0, m).map(Integers)
        } else {
            let last = b.dims() - 1;
            if 0 > m || m as usize > b.rank()[last] {
                cold_path();
                return err!(Domain, format!("'?.' invalid deal count: '{m}'"));
            }
            let m = m as usize;

            shuffle_upto(&mut rng, b, last, m)
        }
    })
}
#[cfg(not(feature = "rand"))]
pub(super) fn deal(_: List, _: List, _: &Opts) -> Status<List> {
    err!(Internal, "'?.' 'rand' feature disabled.")
}

macro_rules! equalm_return {
    ($trailing:ident, $leading:ident, $rank:ident, $name:ident) => {{
        let size = $rank.iter().product();
        Array::new(
            unsafe {
                $trailing[0]
                    .$name()
                    .iter()
                    .zip(0..)
                    .flat_map(|(_, i)| $trailing.iter().map(move |v| v.$name()[i]))
                    .take(size)
                    .collect::<Rc<[_]>>()
            },
            $leading,
            $rank.into(),
        )
        .into()
    }};
}

// equalm | = | 2 / 99 | Transpose / Keys
pub(super) fn transpose_keys(a: Type, o: &Opts) -> Status<Type> {
    if a.is_empty() {
        return Ok(a);
    }

    if let Ok(a) = a.as_map() {
        return a.keys(&o.a).map(Type::from);
    }

    let a = unsafe { a.to_list_unchecked() };
    let dims = a.dims();
    let leading = usize::min(dims, o.rm as usize);
    if leading < 1 {
        return err!(Domain, "'=' cannot operate on scalar rank.");
    }

    let rank = a.rank().to_vec();
    if dims == 1 {
        return a.with_rank(&[1, rank[0]]).map(Type::from);
    } else if leading == 1 {
        return List::unranked(
            &o.a,
            dims,
            &[],
            a.ranked(leading)?
                .into_iter()
                .map(|v| v.with_rank(&[1, rank[0]]))
                .collect::<Status<Vec<List>>>()?,
        )
        .map(Type::from);
    }

    apply_loosem(&o.a, a, leading as u8, |a| {
        check!(a.dims() >= 2, "'=' monad lost some checks.");
        let leading = a.dims();
        let mut rank = SmallVec::from(a.rank());
        rank.swap(leading - 2, leading - 1);
        if (rank[leading - 2] == 1) != (rank[leading - 1] == 1) {
            return a.with_rank(&rank);
        }

        let trailing = a.ranked(leading - 1)?;
        Ok(match trailing[0].get_type() {
            b'I' => equalm_return!(trailing, leading, rank, listi_unchecked),
            b'F' => equalm_return!(trailing, leading, rank, listf_unchecked),
            b'B' => equalm_return!(trailing, leading, rank, listb_unchecked),
            b'C' => equalm_return!(trailing, leading, rank, listc_unchecked),
            b'X' => equalm_return!(trailing, leading, rank, listx_unchecked),
            _ => unreachable!(),
        })
    })
    .map(Type::from)
}

// equald | = | 0, 0 | Equals
#[inline(always)]
pub(super) fn equal(a: List, b: List, o: &Opts) -> Status<List> {
    ord::eq(a, b, o)
}

// tildem | ~ | 0 | 1-range / Rising alphabet
pub(super) fn range(a: List, o: &Opts) -> Status<List> {
    let s = o.s.borrow();
    let i = s.internals.borrow();
    let r = i.get_internal_rangei();

    maybe_apply!([scalar] o, a, {
        if a.is_scalar() {
            if a.get_type() == b'C' {
                let end = unsafe { a.listc_unchecked()[0] };
                Array::<u8>::range(if end < 97 { b'A' } else { b'a' }, end, false)
            } else if a.get_type() == b'I' {
                let end = unsafe { a.listi_unchecked()[0] };
                Array::<i64>::range(r as u8 as i64, end, false, r)
            } else {
                iter_ints!(a, |it| {
                    let end = it.next().unwrap();
                    Array::<i64>::range(r as u8 as i64, end, false, r)
                })
            }
        } else if a.get_type() == b'C' {
            unsafe {
                let list = a.listc_unchecked();
                Array::try_alloc_iter(a.rank(), list.iter().map(|&end| {
                    scalar::boxed(&o.a, Array::<u8>::range(if end < 97 { b'A' } else { b'a' }, end, false)?)
                })).map(Boxes)
            }
        } else if a.get_type() == b'I' {
            unsafe {
                let list = a.listi_unchecked();
                Array::try_alloc_iter(a.rank(), list.iter().map(|&end| {
                    scalar::boxed(&o.a, Array::<i64>::range(r as u8 as i64, end, false, r)?)
                })).map(Boxes)
            }
        } else {
            iter_ints!(a, |list| unsafe {
                Array::try_alloc_iter(a.rank(), list.map(|end| {
                    scalar::boxed(&o.a, Array::<i64>::range(r as u8 as i64, end, false, r)?)
                })).map(Boxes)
            })
        }
    })
}

// tilded | ~ | 99, 0 | Index
pub(super) fn index(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        return err!(Domain, "'~' cannot index into empty instant.");
    } else if o.rd[1] != 0 {
        cold_path();
        return err!(Domain, "'~' indices must be scalars.");
    }
    let s = o.s.borrow();
    let io = s.internals.borrow().get_internal_io();

    if b.get_type() != b'X' {
        apply_loosed(&o.a, a, b, o.rd, |a, index| {
            let i = iter_ints!(index, |it| it.next().unwrap()) - io;
            if i < 0 {
                cold_path();
                return err!(Domain, "'~' index out of bounds (low).");
            }
            let i = i as usize;
            let rank: SmallVec<[usize; 4]> = if a.dims() < 2 {
                smallvec![1]
            } else {
                a.rank().iter().copied().take(a.dims() - 1).collect()
            };
            let r: usize = rank.iter().product();
            if i >= unsafe { *a.rank().last().unwrap_unchecked() } {
                cold_path();
                return err!(Domain, "'~' index out of bounds (high).");
            }
            let values = a.sliced(i * r, i * r + r, &rank);
            Ok(values)
        })
    } else {
        apply_loosed(&o.a, a, b, o.rd, |a, index| {
            let list = unsafe { index.listx_unchecked()[0].unbox() }.as_list()?;
            let index = iter_ints!(list, |it| {
                it.map(|n| {
                    if n - io < 0 {
                        cold_path();
                        err!(Domain, "'~' index out of bounds (low).")
                    } else {
                        Ok((n - io) as usize)
                    }
                })
                .collect::<Status<Vec<usize>>>()
            })?;

            if a.dims() < index.len() {
                cold_path();
                return err!(
                    Domain,
                    format!("'~' attempt to index {} dim. from {} dims.", index.len(), a.dims())
                );
            }
            let rank = a.rank();

            let mut i = 0;
            let mut prefix: usize = rank.iter().product();
            for j in 0..index.len() {
                prefix /= rank[rank.len() - j - 1];
                i += index[j] * prefix;
            }

            let rank = &rank[0..a.dims() - index.len()];
            let ct: usize = rank.iter().product();
            if ct == 0 {
                Ok(a.sliced(i, i + 1, &[1]))
            } else {
                let values = a.sliced(i, i + ct, &rank);
                Ok(values)
            }
        })
    }
}

// tildecolonm | ~: | 0 | Id
pub(crate) fn id(a: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        cold_path();
        return Ok(a);
    }

    if o.rm == 0 {
        let v = iter_ints!(a, |it| it
            .map(|v| match v {
                i64::MIN..0 => {
                    cold_path();
                    err!(Domain, "'~:' takes positive values.")
                }
                0 => Ok(Booleans(Array::<bool>::empty())),
                1 => Ok(Array::scalar(true)),
                v => {
                    let v = v as usize;
                    let mut a = unsafe {
                        Array::alloc_iter(&[v, v], std::iter::repeat_n(false, v * v))
                            .unwrap_unchecked()
                            .arrayb_unchecked()
                    };
                    for i in a.list_mut().iter_mut().step_by(v + 1) {
                        *i = true;
                    }
                    Ok(Booleans(a))
                }
            })
            .collect::<Status<_>>())?;
        List::unranked(o.a, 0, a.rank(), v)
    } else {
        let runs = a.ranked(1)?;
        let mut v = Vec::with_capacity(runs.len());
        for run in runs {
            let rank = iter_ints!(run, |it| it
                .map(|n| {
                    let n = n.to_num()?;
                    if n < 0 { err!(Domain, "'~:' takes positive values.") } else { Ok(n as usize) }
                })
                .collect::<Status<SmallVec<[usize; 2]>>>())?;
            let size = rank.iter().product();
            let mut a = unsafe {
                Array::alloc_iter(&rank, std::iter::repeat_n(false, size))
                    .unwrap_unchecked()
                    .arrayb_unchecked()
            };
            for i in a.list_mut().iter_mut().step_by(rank[0] + 1) {
                *i = true;
            }
            v.push(Booleans(a));
        }
        List::unranked(o.a, 0, &a.rank()[1..], v)
    }
}

// NOTE: Maybe change to not error on index not found?
// tildecolond | ~: | 99, 0 | Index of
pub(crate) fn find(a: List, b: List, o: &Opts) -> Status<List> {
    if b.is_empty() {
        cold_path();
        return Ok(b);
    } else if a.is_empty() {
        cold_path();
        return err!(Value, "'~:' element not found, empty list.");
    }

    let s = o.s.borrow();
    let io = s.internals.borrow().get_internal_io();

    maybe_apply!([within] o, a, b, {
        let s = if b.is_scalar() { 0 } else { b.dims() };
        if a.dims() < b.dims() || &a.rank()[..s] != &b.rank()[..s] {
            cold_path();
            return err!(Domain, "'~:' element not found, invalid shape.");
        }

        let (inner, outer) = a.rank().split_at(s);
        let Some(mut c) = a.ranked(s)?.into_iter().position(|c| c == b) else {
            return err!(Value, "'~:' element not found.");
        };

        let idx = build_rc(outer.len(), |v: &mut EcoView<i64>| {
            let mut i = outer.len();
            for &d in outer {
                i -= 1;
                unsafe { v.ptr.add(i).write((c % d) as i64 + io) };
                c /= d;
            }
            v.i = outer.len();
            Ok(())
        })?;

        let array = Array::new_1d(idx);
        if outer.len() == 1 {
            return Ok(array)
        }
        Ok(Array::scalar(scalar::boxed(o.a, array)?))
    })
}

// commam | , | 99 | Ravel / Values
pub(crate) fn ravel(a: Type, o: &Opts) -> Status<Type> {
    if a.is_empty() {
        cold_path();
        return Ok(a);
    } else if let Ok(m) = a.as_map() {
        cold_path();
        return m.values().map(Type::from);
    } else if a.is_scalar() {
        return Ok(a);
    }

    let a = unsafe { a.to_list_unchecked() };
    let size = a.len();
    a.with_rank(&[size]).map(Type::List)
}

// commad | , | 1, 1 | Concatenate
pub(crate) fn concat(mut al: List, mut bl: List, o: &Opts) -> Status<List> {
    if al.is_empty() {
        return Ok(bl);
    } else if bl.is_empty() {
        return Ok(al);
    }

    let boxit = al.get_type() != bl.get_type();
    let box_a = boxit && al.get_type() != b'X';
    let box_b = boxit && bl.get_type() != b'X';

    if box_a {
        al = Boxes(with_list!(al, |a| a.box_elems(&o.a)?));
    }
    if box_b {
        bl = Boxes(with_list!(bl, |b| b.box_elems(&o.a)?));
    }

    // SAFETY: See above, if they are not the same, they are cast to boxes and
    // there now the same
    let tag = al.get_type();
    treat_as!(tag, al: Array = unsafe { al.treat_as() }, {
        manip::concat(al, unsafe { bl.treat_as() }, o).map(List::from)
    })
}

// commacolonm | ,: | 99 | Squish
pub(crate) fn squish(a: List, o: &Opts) -> Status<List> {
    maybe_apply!([within] o, a, {
        let lists = a.ranked(a.dims() - 1)?;
        unsafe {
            Array::try_alloc_iter(&[lists.len()], lists.into_iter().map(|n| scalar::boxed(&o.a, n)))
                .map(Boxes)
        }
    })
}

// commacolond | ,: | 99, 99 | Membership
pub(crate) fn membership(a: List, b: List, o: &Opts) -> Status<List> {
    maybe_apply!([within] o, a, b, {
        if a.dims() != b.dims() {
            let len = a.rank()[a.dims() - 1];
            let rc = build_rc(len, |v| {
                for i in 0..len {
                    v.push(false);
                }
                Ok(())
            })?;
            return Ok(Array::new_1d(rc));
        }

        let entries = a.ranked(a.dims() - 1)?;
        let items = b.ranked(b.dims() - 1)?;

        let mut set = HashSet::with_capacity(items.len());
        for item in items {
            set.insert(item);
        }

        let rc = build_rc(entries.len(), |v| {
            for entry in &entries {
                v.push(set.contains(entry));
            }
            Ok(())
        })?;
        Ok(Array::new_1d(rc))
    })
}

// semicolonm | ; | 1 | Mold
pub(crate) fn mold(a: List, _: &Opts) -> Status<List> {
    if a.is_empty() {
        return Ok(a);
    } else if a.get_type() != b'X' {
        return Ok(a);
    }

    let lists = unsafe {
        a.as_arrayx_unchecked()
            .list()
            .iter()
            .map(|b| (&***b).as_list())
            .collect::<Status<Vec<&List>>>()?
    };

    let tag = lists[0].get_type();
    if tag == b'X' && lists.iter().any(|v| !v.is_empty()) {
        cold_path();
        return err!(Value, "No fill character exists for boxes");
    }

    let mut rank: SmallVec<[usize; INLINE_SIZE]> = SmallVec::new();
    for list in &lists {
        if list.get_type() != tag {
            cold_path();
            return err!(Value, "';' cannot mold lists of different types.");
        }

        for i in 0..list.dims() {
            if i == rank.len() {
                rank.push(1);
            }
            rank[i] = usize::max(rank[i], list.rank()[i]);
        }
    }

    let last = rank.len() - 1;
    // 1 dimensional lists don't need padding
    if last == 0 {
        treat_as!(
            tag,
            flattened = lists
                .iter()
                .map(|v| unsafe { v.treat_as_ref().list() })
                .flatten()
                .copied()
                .collect(),
            {
                let len = flattened.len();
                Ok(Array::new_1d(flattened))
            }
        )
    } else {
        treat_as!(
            tag,
            flattened = lists
                .iter()
                .map(|v| {
                    let (v, r) =
                        pad_rank((unsafe { v.treat_as_ref().list() }, v.rank()), &rank).unwrap();
                    rank[last] += unsafe { *r.get_unchecked(last) }; // SAFETY: r is same length as rank
                    v
                })
                .flatten()
                .collect(),
            {
                // rank.push(flattened.len() / rank.iter().product::<usize>());
                Ok(List::from(Array::new(flattened, rank.len(), rank)))
            }
        )
    }
}

// semicolond | ; | 99, 99 | Table
pub(crate) fn table(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        return Ok(b);
    } else if b.is_empty() {
        return Ok(a);
    }

    if a.get_type() != b.get_type() {
        return Ok(Boxes(Array::new(
            build_rc(2, |v| {
                v.extend(&[scalar::boxed(&o.a, a)?, scalar::boxed(&o.a, b)?]);
                Ok(())
            })?,
            1,
            smallvec![2],
        )));
    }

    // SAFETY: Type is checked
    unsafe {
        match a.get_type() {
            b'I' => {
                maybe_apply!([within] o, a, b,
                    manip::table(a.treat_as::<i64>(), b.treat_as::<_>()).map(Integers)
                )
            }
            b'F' => {
                maybe_apply!([within] o, a, b,
                    manip::table(a.treat_as::<OrderedFloat<f64>>(), b.treat_as::<_>()).map(Doubles)
                )
            }
            b'C' => {
                maybe_apply!([within] o, a, b,
                    manip::table(a.treat_as::<u8>(), b.treat_as::<_>()).map(String)
                )
            }
            b'B' => {
                maybe_apply!([within] o, a, b,
                    manip::table(a.treat_as::<bool>(), b.treat_as::<_>()).map(Booleans)
                )
            }
            b'X' => {
                maybe_apply!([within] o, a, b,
                    manip::table(a.treat_as::<Boxed>(), b.treat_as::<_>()).map(Boxes)
                )
            }
            _ => hint::unreachable_unchecked(),
        }
    }
}

// hashtagm | # | 99 | Tally
pub(crate) fn tally(a: Type, o: &Opts) -> Status<Type> {
    if a.is_empty() {
        cold_path();
        return Ok(Array::scalar(0i64).into());
    }

    if let Ok(m) = a.as_map() {
        cold_path();
        return Ok(Array::scalar(m.internal.len() as i64).into());
    }

    let a = unsafe { a.to_list_unchecked() };
    if o.rm as usize >= a.dims() {
        Ok(Array::scalar(unsafe { *a.rank().last().unwrap_unchecked() } as i64).into())
    } else {
        unsafe {
            Array::alloc_iter(
                &a.rank()[o.rm as usize..],
                std::iter::repeat_n(
                    i64::max(1, a.rank()[..o.rm as usize].iter().product::<usize>() as i64),
                    a.rank()[o.rm as usize..].iter().product(),
                ),
            )
            .map(Type::List)
        }
    }
}

// hashtagd | # | 99, 1 | Replicate
pub(crate) fn replicate(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() {
        return Ok(a);
    }

    apply_loosed(&o.a, a, b, o.rd, |a, b| {
        let mut counts = iter_ints!(b, |it| it
            .map(|n| if n >= 0 { Ok(n) } else { err!(Domain, "'#' takes positive counts.") })
            .collect::<Status<Vec<i64>>>())?;
        let size: usize = a.rank()[0..a.dims() - 1].iter().chain(&[1]).product();

        let iters = a.len() / size;
        if counts.len() != iters {
            if iters % counts.len() != 0 {
                cold_path();
                return err!(Domain, "'#' cannot match rank of left and right.");
            } else {
                let mut i = 0;
                counts.reserve(iters - counts.len());
                while counts.len() != iters {
                    counts.push(counts[i]);
                    i += 1;
                }
            }
        }

        let total = counts.iter().sum::<i64>() as usize;
        let mut tallies = counts.into_iter();
        with_list!(a, |a| {
            let v = build_rc(total * size, |v| {
                for window in a.list().chunks_exact(size) {
                    for _ in 0..tallies.next().unwrap() {
                        v.extend(window);
                    }
                }
                Ok(())
            })?;

            let mut r = SmallVec::from(&a.rank()[..a.dims() - 1]);
            r.push(total);
            Ok(List::from(Array::new(v, r.len(), r)))
        })
    })
}

// hashtagcolonm | #: | 0 | Encode Binary
pub(crate) fn encbin(a: List, _: &Opts) -> Status<List> {
    let max = unsafe {
        match a.get_type() {
            b'I' => {
                u64::BITS
                    - a.listi_unchecked().iter().fold(0u64, |a, &x| a | x as u64).leading_zeros()
            }
            b'F' => {
                u64::BITS
                    - a.listf_unchecked()
                        .iter()
                        .fold(0u64, |a, &x| a | x.into_inner() as u64)
                        .leading_zeros()
            }
            b'C' => {
                u8::BITS - a.listc_unchecked().iter().fold(0u8, |a, &x| a | x as u8).leading_zeros()
            }
            b'B' => 1,
            b'X' => return err!(Box),
            _ => unreachable!(),
        }
    };

    let rc = build_rc(max as usize * a.len(), |v| unsafe {
        match a.get_type() {
            b'I' => {
                let nums = a.listi_unchecked();
                for &n in nums {
                    v.extend_iter((0..max).rev().map(|i| (n >> i) & 1 == 1));
                }
            }
            b'F' => {
                let nums = a.listf_unchecked();
                for &n in nums {
                    v.extend_iter((0..max).rev().map(|i| (n.into_inner() as u64 >> i) & 1 == 1));
                }
            }
            b'C' => {
                let nums = a.listc_unchecked();
                for &n in nums {
                    v.extend_iter((0..max).rev().map(|i| (n >> i) & 1 == 1));
                }
            }
            b'B' => {
                v.extend(a.listb_unchecked());
            }
            _ => unreachable!(),
        }
        Ok(())
    })?;

    let mut rank = smallvec![max as usize];
    rank.extend_from_slice(a.rank());
    Ok(Booleans(Array::<bool>::new(rc, rank.len(), rank)))
}

// hashtagcolond | #: | 1, 0 | Encode
pub(crate) fn enc(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() || b.is_empty() {
        cold_path();
        return Ok(b);
    }

    // FIXME: Remove inner application
    maybe_apply!(o.rd == [1, 0], &o.a, a, b, o.rd, {
        maybe_apply!(a.dims() == 1, &o.a, a, 1, {
            let digits: Vec<(usize, _)> = iter_floats!(a, |it| it.enumerate().rev().collect());
            let mut c = vec![ZERO; digits.len()];
            let rc = build_rc(digits.len() * b.len(), |v| {
                iter_floats!(b, |it| for mut n in it {
                    // From J's antibase
                    for &(i, radix) in &digits {
                        let (d, nxt) = if radix == ZERO {
                            (n, ZERO)
                        } else {
                            let d = n - radix * (n / radix).floor();
                            (d, (n - d) / radix)
                        };
                        c[i] = d;
                        n = nxt;
                    }
                    v.extend(&c);
                    c.fill(ZERO);
                });
                Ok(())
            })?;

            let mut rank = smallvec![digits.len()];
            if !b.is_scalar() {
                rank.extend_from_slice(b.rank());
            }
            Ok(Doubles(Array::new(rc, rank.len(), rank)))
        })
    })
}

// NOTE: Assumes user provided valid binary
// hashtagdotm | #. | 1 | Decode Binary
pub(crate) fn decbin(a: List, o: &Opts) -> Status<List> {
    if a.is_empty() || o.rm == 0 {
        cold_path();
        return Ok(a);
    }

    let mut rank = SmallVec::from_slice(&a.rank()[1..]);
    let size = a.len() / a.rank()[0];
    let rc = match a.get_type() {
        b'I' | b'F' => unsafe {
            // SAFETY: `i64` and `b'I'` match, ints and floats always succeed in this cast.
            let runs = a.to_cast_const::<i64>().unwrap_unchecked();
            build_rc(runs.len(), |v| {
                for_1!(runs; [digits, _r] {
                    v.push(digits.iter().fold(0i64, |acc, &d| acc * 2 + d));
                });
                Ok(())
            })?
        },
        b'B' | b'C' => unsafe {
            // SAFETY: See above, same logic
            let runs = a.to_cast_const::<bool>().unwrap_unchecked();
            build_rc(size, |v| {
                for_1!(runs; [digits, _r] {
                    v.push(digits.iter().fold(0i64, |acc, &d| acc * 2 + d as u8 as i64));
                });
                Ok(())
            })?
        },
        b'X' => return err!(Box),
        _ => unreachable!(),
    };

    if rank.is_empty() {
        rank.push(1);
    }
    Ok(Integers(Array::new(rc, rank.len(), rank)))
}

// FIXME: This can be far more optimized
// hashtagdotd | #. | 1, 1 | Decode
pub(crate) fn decode(mut a: List, mut b: List, o: &Opts) -> Status<List> {
    if a.is_empty() || b.is_empty() {
        cold_path();
        return Ok(b);
    }

    // most cases, both are 64 bit int/float, so this is very cheap
    // as long as repeated calls are avoided, which is normal for an
    // array language anyways
    if a.get_type() == b'F' && b.get_type() != b'F' {
        b = Doubles(unsafe { b.to_cast_const::<OrderedFloat<f64>>()? });
    } else if b.get_type() == b'F' && a.get_type() != b'F' {
        a = Doubles(unsafe { a.to_cast_const::<OrderedFloat<f64>>()? });
    } else if a.get_type() != b'F' {
        if a.get_type() != b'I' {
            a = Integers(unsafe { a.to_cast_const::<i64>()? });
        }
        if b.get_type() != b'F' {
            b = Integers(unsafe { b.to_cast_const::<i64>()? });
        }
    }

    let single = a.rank()[0] == 1;

    maybe_apply!(o.rd == [1, 1], &o.a, a, b, o.rd, {
        let mut rank = SmallVec::from_slice(&a.rank()[1..]);
        if rank.is_empty() {
            rank.push(1);
        }

        let size = usize::max(a.len() / a.rank()[0], b.len() / b.rank()[0]);
        if a.get_type() == b'F' {
            let a = unsafe { a.arrayf_unchecked() };
            let b = unsafe { b.arrayf_unchecked() };
            let rc = build_rc(size, |v| {
                if single {
                    for_n2!(1, b, 1, a; [(digits, _r1), (radices, _r2)] {
                        let radix = radices[0];
                        v.push(digits.iter().fold(ZERO, |acc, &d| acc * radix + d));
                    });
                } else {
                    for_n2!(1, b, 1, a; [(digits, _r1), (radices, _r2)] {
                        v.push(
                            radices
                                .iter()
                                .zip(digits)
                                .fold(ZERO, |acc, (&r, &d)| acc * r + d),
                        )
                    });
                }
                Ok(())
            })?;
            Ok(Doubles(Array::new(rc, rank.len(), rank)))
        } else {
            let a = unsafe { a.arrayi_unchecked() };
            let b = unsafe { b.arrayi_unchecked() };
            let rc = build_rc(size, |v| {
                if single {
                    for_n2!(1, b, 1, a; [(digits, _r1), (radices, _r2)] {
                        let radix = radices[0];
                        v.push(digits.iter().fold(0, |acc, &d| acc * radix + d));
                    });
                } else {
                    for_n2!(1, b, 1, a; [(digits, _r1), (radices, _r2)] {
                        v.push(radices.iter().zip(digits).fold(0, |acc, (r, d)| acc * r + d))
                    });
                }
                Ok(())
            })?;
            Ok(Integers(Array::new(rc, rank.len(), rank)))
        }
    })
}

// leftcurlym | { | 0 | Increment
pub(crate) fn inc(a: List, o: &Opts) -> Status<List> {
    match a {
        Integers(mut l) => {
            for_0!(l; [v] = *v + 1);
            Ok(Integers(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = *v + 1.);
            Ok(Doubles(l))
        }
        Booleans(b) => unsafe {
            Array::alloc_iter(b.rank(), b.list().into_iter().map(|&b| b as u8 as i64 + 1))
        },
        String(mut s) => {
            for_0!(s; [v] = *v + 1);
            Ok(String(s))
        }
        Boxes(b) => err!(Box),
    }
}

// leftcurlyd | { | 1, 99 | Take
pub(crate) fn take(a: List, b: List, o: &Opts) -> Status<List> {
    if o.rd[0] as usize > 1 {
        return err!(Domain, "'{' left rank cannot be above 1");
    }
    maybe_apply!(o.rd[0] as usize >= a.dims() && o.rd[1] as usize >= b.dims(), &o.a, a, b, o.rd, {
        let indices = iter_ints!(a, |it| it
            .map(|n| if n >= 0 { Ok(n as usize) } else { err!(Domain, "'{' indices must be >0.") })
            .collect::<Status<Vec<usize>>>())?;
        let rank = b.rank();

        if indices.len() == 1 {
            let size = indices[0];
            let count = rank[0];
            if size <= count {
                return b.with_rank(&[size]);
            } else {
                with_list!(&b, |b| {
                    let fill = Array::get_fill()?;
                    let v = build_rc(size, |v| {
                        v.extend(b.list());
                        for _ in 0..size - count {
                            v.push(fill);
                        }
                        Ok(())
                    })?;
                    return Ok(Array::new_1d(v));
                })
            }
        }

        let sizes = [1]
            .into_iter()
            .chain(rank.iter().scan(1, |acc, x| {
                *acc = *acc * *x;
                Some(*acc)
            }))
            .collect::<Vec<usize>>();
        let total = indices.iter().product::<usize>() as usize;
        let min = usize::min(indices.len(), rank.len());

        with_list!(&b, |b| {
            let bucket = b.list();
            let fill = Array::get_fill()?;
            let v = build_rc(total, |v| {
                for i in 0..total {
                    let mut idx: SmallVec<[usize; 3]> = SmallVec::with_capacity(indices.len());
                    let mut k = i;
                    for j in 0..indices.len() {
                        idx.push(k % indices[j]);
                        k /= indices[j];
                    }

                    let mut j = 0;
                    let mut within = true;
                    for k in 0..min {
                        if idx[k] >= rank[k] {
                            within = false;
                            break;
                        }
                        j += sizes[k] * idx[k];
                    }
                    if min < indices.len() {
                        for j in min..indices.len() {
                            if idx[j] != 0 {
                                within = false;
                                break;
                            }
                        }
                    }

                    v.push(if within { bucket[j] } else { fill });
                }
                Ok(())
            })?;

            Ok(List::from(Array::new(v, indices.len(), indices.into())))
        })
    })
}

// rightcurlym | } | 0 | Decrement
pub(crate) fn dec(a: List, o: &Opts) -> Status<List> {
    match a {
        Integers(mut l) => {
            for_0!(l; [v] = *v - 1);
            Ok(Integers(l))
        }
        Doubles(mut l) => {
            for_0!(l; [v] = *v - 1.);
            Ok(Doubles(l))
        }
        Booleans(b) => unsafe {
            Array::alloc_iter(b.rank(), b.list().into_iter().map(|&b| b as u8 as i64 - 1))
        },
        String(mut s) => {
            for_0!(s; [v] = if *v == 0 {
                cold_path();
                return err!(NaN, "'}' on [`C] 0.");
            } else {
                *v - 1
            });
            Ok(String(s))
        }
        Boxes(b) => err!(Box),
    }
}

// rightcurlyd | } | 1, 99 | Drop
pub(crate) fn drop(a: List, b: List, o: &Opts) -> Status<List> {
    if a.is_empty() || b.is_empty() {
        cold_path();
        return Ok(b);
    }
    let nums = iter_ints!(a, |it| it.collect::<Vec<i64>>());
    let mut rank = SmallVec::from_slice(b.rank());
    let sizes = std::iter::once(1)
        .chain(rank.iter().scan(1, |acc, x| {
            *acc = *acc * *x;
            Some(*acc)
        }))
        .collect::<Vec<usize>>();
    let dims = b.dims();

    if nums.len() > usize::max(dims, 1) {
        cold_path();
        return err!(Domain, format!("'}}' cannot drop more than {} axes.", usize::max(dims, 1)));
    }

    let mut dropped: SmallVec<[i64; 3]> = smallvec![0i64; dims];
    for (i, n) in nums.iter().enumerate() {
        // SAFETY: Bounds are good, check them yourself. Too lazy to check asm and confirm
        // compiler optimizes the checks away itself, thus this
        unsafe {
            *dropped.get_unchecked_mut(i) = *n * (*sizes.get_unchecked(dims - i - 1) as i64);
            *rank.get_unchecked_mut(dims - i - 1) -= n.abs() as usize;
        }
    }

    let size = rank.iter().product::<usize>();
    if size > b.len() {
        return Ok(List::empty());
    }

    let mut start = 0;
    let mut end = b.len();

    let ignore_last = dropped.len() == dims;
    if dims > 1 {
        for &drop in
            dropped.iter().take(if ignore_last { dropped.len() - 1 } else { dropped.len() })
        {
            if drop < 0 {
                end -= drop.abs() as usize;
            } else {
                start += drop as usize;
            }
        }
    }

    // 8 * 2 * 3 = 48 bytes on stack
    let mut indices: SmallVec<[(usize, usize); 3]> = smallvec![];
    if ignore_last || dims < 2 {
        let last = *dropped.last().unwrap();
        let row_len = sizes[1];
        let mut i = start;
        while i < end {
            if last < 0 {
                indices.push((i, i + row_len - (last.abs() as usize)));
            } else {
                indices.push((i + (last as usize), i + row_len));
            }
            i += row_len;
        }
    }

    with_list!(b, |b| {
        let values = b.list();
        let bucket = build_rc(size, |bucket| {
            for (start, end) in indices {
                bucket.extend(&values[start..end]);
            }
            Ok(())
        })?;

        Ok(List::from(Array::new(bucket, rank.len(), rank)))
    })
}
