use std::collections::VecDeque;
use std::hint;

use crate::function::Opts;
use crate::types::list::{Array, List};
use crate::types::scalar::{self, Boxed, Scalar};

use super::Arena;
use super::error::Status;

use smallvec::{SmallVec, smallvec};

// Returns a vector of `ListView`s, i.e. mutable slices pointing to adjacent values of rank `n`.
// Assumes the result is rank equivalent to the input
#[inline]
pub fn applym<'a, T>(l: &'a mut Array<T>, r: u8) -> (VecDeque<&'a mut [T]>, SmallVec<[usize; 4]>)
where
    T: Scalar,
{
    if l.is_empty() {
        hint::cold_path();
        return (vec![].into(), smallvec![0]);
    }

    let r = usize::min(r as usize, l.dims());
    let mut rank: SmallVec<[usize; 4]> = l.rank()[..r].into();
    if r == 0 {
        rank.push(1);
    }
    let skip: usize = rank.iter().product();

    let l = l.list_mut();
    let mut v = VecDeque::with_capacity(l.len() / skip);
    for chunk in l.chunks_exact_mut(skip) {
        v.push_back(chunk);
    }
    (v, rank)
}

// Applies optionally monadic or dyadic
#[inline]
pub fn apply_loose<T>(o: &Opts, a: List, b: Option<List>, f: T) -> Status<List>
where
    T: Fn(List, Option<List>) -> Status<List>,
{
    if let Some(b) = b {
        apply_loosed(&o.a, a, b, o.rd, |a, b| f(a, Some(b)))
    } else {
        apply_loosem(&o.a, a, o.rm, |a| f(a, None))
    }
}

// Applies function generally over monadic input. Does not make any assumptions
#[inline]
pub fn apply_loosem<T>(arena: &Arena, l: List, r: u8, f: T) -> Status<List>
where
    T: FnMut(List) -> Status<List>,
{
    let r = usize::min(r as usize, l.dims());
    let dims = l.dims();
    let rank = l.rank().to_vec();
    let lists = l.ranked(r as usize)?;
    let result = lists.into_iter().map(f).collect::<Status<Vec<List>>>()?;
    let res = List::unranked(arena, dims, &rank[r as usize..], result);
    // Drop after windows are collected and memcpy'd
    drop(l);
    res
}

// Applies function generally over dyadic input. Does not make assumptions
#[inline]
pub fn apply_loosed<T>(arena: &Arena, a: List, b: List, r: [u8; 2], mut f: T) -> Status<List>
where
    T: FnMut(List, List) -> Status<List>,
{
    if a.is_empty() {
        std::hint::cold_path();
        return Ok(b);
    } else if b.is_empty() {
        std::hint::cold_path();
        return Ok(a);
    }

    let r = [usize::min(r[0] as usize, a.dims()), usize::min(r[1] as usize, b.dims())];
    let left = a.ranked(r[0])?;
    let right = b.ranked(r[1])?;
    let no_swap = left.len() >= right.len();
    let from;
    let values: Vec<List> = if no_swap {
        from = (a.dims(), a.rank(), r[0]);
        left.iter()
            .zip(right.iter().cycle())
            .map(|(l, r)| {
                let l = l.clone();
                let r = r.clone();
                f(l, r)
            })
            .collect::<Status<_>>()?
    } else {
        from = (b.dims(), b.rank(), r[1]);
        right
            .iter()
            .zip(left.iter().cycle())
            .map(|(r, l)| {
                let l = l.clone();
                let r = r.clone();
                f(l, r)
            })
            .collect::<Status<_>>()?
    };

    let r = values[0].rank().to_owned();
    let mut boxit = false;
    for v in values.iter().skip(1) {
        if v.rank() != r || values[0].get_type() != v.get_type() {
            boxit = true;
            break;
        }
    }
    let res = if boxit {
        List::Boxes(unsafe {
            Array::<Boxed>::try_alloc_iter(
                &[values.len()],
                values.into_iter().map(|v| scalar::boxed(arena, v)),
            )?
        })
    } else {
        unsafe { List::unranked_unchecked(&from.1[from.2..], values)? }
    };
    drop(a);
    drop(b);
    Ok(res)
}
