use std::rc::Rc;

use crate::function::Opts;
use crate::types::list::{Array, INLINE_SIZE};
use crate::types::scalar::{Boxed, Scalar};

use crate::utils::error::{Status, err};
use crate::utils::symbols::*;

use smallvec::{SmallVec, smallvec};

#[inline(never)]
pub(crate) fn concat<T: Scalar>(a: Array<T>, b: Array<T>, o: &Opts) -> Status<Array<T>> {
    if o.rd[0] == 1 && o.rd[1] == 1 {
        if a.dims() < 2 && b.dims() < 2 {
            let v = build_rc(a.len() + b.len(), |v| {
                v.extend(a.list());
                v.extend(b.list());
                Ok(())
            })?;
            let len = v.len();
            return Ok(Array::new(v, 1, smallvec![len]));
        } else if b.dims() < 2 {
            let mut rank = SmallVec::from(a.rank());
            rank[0] += b.len();
            let build = build_rc(rank.iter().product(), |build| {
                let bl = b.list();
                for_1!(a; [r, _rk] {
                    build.extend(r);
                    build.extend(bl);
                });
                Ok(())
            })?;
            return Ok(Array::new(build, a.dims(), rank));
        } else if a.dims() < 2 {
            let mut rank = SmallVec::from(b.rank());
            rank[0] += a.len();
            let build = build_rc(rank.iter().product(), |build| {
                let al = a.list();
                for_1!(b; [r, _rk] {
                    build.extend(al);
                    build.extend(r);
                });
                Ok(())
            })?;
            return Ok(Array::new(build, b.dims(), rank));
        }
    } else if a.dims() == b.dims() {
        if a.dims() <= o.rd[0] as usize && b.dims() <= o.rd[1] as usize {
            let mut r = SmallVec::from(a.rank());
            let last = r.len() - 1;
            if r[0..last].iter().zip(&b.rank()[0..last]).any(|(a, b)| a != b) {
                return err!(Rank, "',' dyadic.");
            }
            r[last] += b.rank()[last];

            let v = build_rc(a.len() + b.len(), |v| {
                v.extend(a.list());
                v.extend(b.list());
                Ok(())
            })?;
            return Ok(Array::new(v, r.len(), r));
        } else if b.dims() <= o.rd[1] as usize && o.rd[0] == 1 {
            let mut r = SmallVec::from(a.rank());
            let last = b.dims() - 1;
            if r[0..last].iter().zip(&b.rank()[0..last]).any(|(a, b)| a != b) {
                return err!(Rank, "',' dyadic.");
            }
            r[last] += b.rank()[last];

            let v = build_rc(r.iter().product(), |v| {
                let bl = b.list();
                for_1!(a; [l, _rk] {
                    v.extend(l);
                    v.extend(bl);
                });
                Ok(())
            })?;
            return Ok(Array::new(v, a.dims(), r));
        } else if a.dims() <= o.rd[0] as usize && o.rd[1] == 1 {
            let mut r = SmallVec::from(b.rank());
            let last = a.dims() - 1;
            if r[0..last].iter().zip(&a.rank()[0..last]).any(|(a, b)| a != b) {
                return err!(Rank, "',' dyadic.");
            }
            r[last] += a.rank()[last];

            let v = build_rc(r.iter().product(), |v| {
                let al = a.list();
                for_1!(b; [l, _rk] {
                    v.extend(al);
                    v.extend(l);
                });
                Ok(())
            })?;
            return Ok(Array::new(v, b.dims(), r));
        }
    }

    let ad = usize::min(a.dims(), o.rd[0] as usize);
    let bd = usize::min(b.dims(), o.rd[1] as usize);

    let (ca, fa) = a.rank().split_at(ad);
    let (cb, fb) = b.rank().split_at(bd);
    let counter = usize::max(fa.iter().chain(&[1]).product(), fb.iter().chain(&[1]).product());
    let size_a: usize = ca.iter().chain(&[1]).product();
    let size_b: usize = cb.iter().chain(&[1]).product();

    // Some sanity checks
    let trailing_a: usize = fa.iter().product();
    let trailing_b: usize = fb.iter().product();
    let (frame, short, long) = if trailing_a >= trailing_b { (fa, fb, fa) } else { (fb, fa, fb) };
    let lo = trailing_a.min(trailing_b);
    let hi = trailing_a.max(trailing_b);

    let sc = fa.len() <= 1 && fb.len() <= 1;
    let ok = if lo == 1 {
        true // scalar can always be appended
    } else if sc {
        lo == 0 && hi == 0 || lo != 0 && hi % lo == 0
    } else {
        // NOTE: Drop for trailing_a == trailing_b && fa == fb extra cond.
        // then something like `10 20 30 ,@0 ]2 3$~6` would be accepted
        long.starts_with(short)
    };
    if !ok {
        return err!(Rank, "',' dyadic, conflicting shape.");
    }

    if ad.abs_diff(bd) > 1 {
        return err!(Rank, "',' dyadic, conflicting dims.");
    }
    let r = ad.max(bd).max(1);
    let at = |c: &[usize], i: usize| c.get(i).copied().unwrap_or(1);

    if (0..r - 1).any(|i| at(ca, i) != at(cb, i)) {
        return err!(Rank, "',' dyadic, conflicting shape.");
    }

    let al = a.list();
    let bl = b.list();
    let v = build_rc(counter * (size_a + size_b), |v| {
        for i in 0..counter {
            let ia = i % trailing_a;
            let ib = i % trailing_b;
            v.extend(&al[size_a * ia..size_a * (ia + 1)]);
            v.extend(&bl[size_b * ib..size_b * (ib + 1)]);
        }
        Ok(())
    })?;

    let mut rk: SmallVec<[usize; INLINE_SIZE]> = SmallVec::new();
    rk.extend((0..r - 1).map(|i| at(ca, i)));
    rk.push(at(ca, r - 1) + at(cb, r - 1));
    rk.extend_from_slice(frame);

    Ok(Array::new(v, rk.len(), rk))
}

#[inline(never)]
pub(crate) fn table<T: Scalar>(a: Array<T>, b: Array<T>) -> Status<Array<T>> {
    if a.rank() == b.rank() {
        let v = build_rc(a.len() + b.len(), |v| {
            v.extend(a.list());
            v.extend(b.list());
            Ok(())
        })?;
        let mut r = SmallVec::from_slice(a.rank());
        r.push(2);
        return Ok(Array::new(v, a.dims() + 1, r));
    }

    let dims = a.dims().max(b.dims()).max(2);
    let mut rank = SmallVec::with_capacity(dims);
    for i in 0..dims - 1 {
        rank.push(*a.rank().get(i).unwrap_or(&1).max(b.rank().get(i).unwrap_or(&1)));
    }

    rank.push(a.rank().get(dims - 1).unwrap_or(&1) + b.rank().get(dims - 1).unwrap_or(&1));
    let v = build_rc(rank.iter().product(), |v| unsafe {
        // SAFETY: It will always be valid for non-boxes
        if const { T::TYPE != b'X' } {
            v.extend_iter(pad_rank((a.list(), a.rank()), &rank).unwrap_unchecked().0);
            v.extend_iter(pad_rank((b.list(), b.rank()), &rank).unwrap_unchecked().0);
        } else {
            v.extend_iter(pad_rank((a.list(), a.rank()), &rank)?.0);
            v.extend_iter(pad_rank((b.list(), b.rank()), &rank)?.0);
        }
        Ok(())
    })?;
    Ok(Array::new(v, dims, rank))
}

#[inline(never)]
pub(crate) fn format_string(
    fmt: Array<u8>, words: Result<Array<u8>, Array<Boxed>>,
) -> Status<Array<u8>> {
    let mut words = match words {
        Ok(word) => vec![word.as_str()?.to_string()],
        Err(words) => words.list().iter().rev().map(|n| n.unbox().to_string()).collect(),
    };

    let mut build = String::new();
    let fmt = fmt.as_str()?;
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.next_if(|c| *c == '%').is_some() => {
                build.push('%');
            }
            '%' => {
                build.push_str(
                    words
                        .pop()
                        .ok_or_else(|| err!(Domain, "'!' too few values to format."; ?))?
                        .as_str(),
                );
            }
            c => build.push(c),
        }
    }

    Ok(Array::new(build.bytes().collect::<Rc<[u8]>>(), 1, smallvec![build.len()]))
}
