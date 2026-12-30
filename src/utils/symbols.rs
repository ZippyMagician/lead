use super::error::Status;
use crate::types::list::INLINE_SIZE;
use crate::types::scalar::Scalar;

use smallvec::SmallVec;

macro_rules! for_0 {
    // NOTE: For some reason beyond my understanding, there are cases where
    // this is slower than writing it out manually. One such instance is when
    // the expression, `$b`, reuses a scalar value over and over again.. but
    // only in some such cases.. For instance, in a mathematical operation,
    // the scalar value being used on the LHS is much slower than if you manually
    // zip a cycled iter over said value to the main iteration component. I have
    // no fucking clue why. It's pretty significant too, scalar operations become
    // ~50% slower when a scalar number is on the LHS. Fucking programming, I guess.
    ($a:ident; [$v:ident] = $b:expr) => {{
        for $v in $a.list_mut() {
            *$v = $b;
        }
    }};

    ($a:ident; [$v:ident] $b:expr) => {{
        for $v in $a.list().iter() {
            $b;
        }
    }};
}

macro_rules! for_1 {
    ($a:ident; [$v:ident, $r:ident] $b:expr) => {
        '_for_1: {
            if $a.is_empty() {
                break '_for_1;
            }

            let lists = $a.list();
            let size = $a.rank()[0];
            $crate::check!(lists.len() % size == 0);
            for i in 0..lists.len() / size {
                let $v = &lists[i * size..i * size + size];
                let $r = size;
                {
                    $b
                };
            }
        }
    };
}

macro_rules! for_n {
    ($a:ident, $n:expr; [($v:ident, $r:ident)] $b:expr) => {
        '_for_n: {
            if $a.is_empty() {
                break '_for_n;
            }

            let lists = $a.list();
            let axis = usize::min($a.dims(), $n);
            let $r = &$a.rank()[0..axis];
            let size: usize = $r.iter().product();
            $crate::check!(lists.len() % size == 0);
            for $v in lists.chunks_exact(size) {
                {
                    $b
                };
            }
        }
    };
}

macro_rules! for_n2 {
    ($n1:expr, $a:ident, $n2:expr, $b:ident; [($l:ident, $lr:ident), ($r:ident, $rr:ident)] $bl:expr) => {
        '_for_n2: {
            if $a.is_empty() || $b.is_empty() {
                break '_for_n2;
            }

            let size_a = $a.rank()[0..$n1].iter().product();
            let tail_a = $a.rank()[$n1..].iter().product();
            let size_b = $b.rank()[0..$n2].iter().product();
            let tail_b = $b.rank()[$n2..].iter().product();

            let al = $a.list();
            let bl = $b.list();
            if tail_a == tail_b {
                let $lr = &$a.rank()[0..$n1];
                let $rr = &$b.rank()[0..$n2];
                for i in 0..tail_a {
                    let $l = &al[i * size_a..i * size_a + size_a];
                    let $r = &bl[i * size_b..i * size_b + size_b];
                    {
                        $bl
                    };
                }
            } else if tail_a == 0 {
                let $l = al;
                let $lr = $a.rank();
                let $rr = &$b.rank()[0..$n2];
                for i in 0..tail_b {
                    let $r = &bl[i * size_b..i * size_b + size_b];
                    {
                        $bl
                    };
                }
            } else if tail_b == 0 {
                let $r = bl;
                let $lr = &$a.rank()[0..$n1];
                let $rr = $b.rank();
                for i in 0..tail_a {
                    let $l = &al[i * size_a..i * size_a + size_a];
                    {
                        $bl
                    };
                }
            } else if tail_a % tail_b == 0 {
                let mut bucket = bl.chunks_exact(size_b).cycle();
                let $lr = &$a.rank()[0..$n1];
                let $rr = &$b.rank()[0..$n2];
                for i in 0..tail_a {
                    let $l = &al[i * size_a..i * size_a + size_a];
                    let $r = bucket.next().unwrap();
                    {
                        $bl
                    };
                }
            } else if tail_b % tail_a == 0 {
                let mut bucket = al.chunks_exact(size_a).cycle();
                let $lr = &$a.rank()[0..$n1];
                let $rr = &$b.rank()[0..$n2];
                for i in 0..tail_b {
                    let $r = &bl[i * size_b..i * size_b + size_b];
                    let $l = bucket.next().unwrap();
                    {
                        $bl
                    };
                }
            } else {
                return $crate::err!(Rank, "somewhere oooo");
            }
        }
    };
}

pub(crate) use for_0;
pub(crate) use for_1;
pub(crate) use for_n;
pub(crate) use for_n2;

// FIXME: Currently there are some parts where you can't return `Type`
macro_rules! maybe_apply {
    // Same as below but for monads
    ([scalar] $o:ident, $a:ident, $body:expr) => {
        maybe_apply!($o.rm == 0 || $o.rm as usize >= $a.dims(), &$o.a, $a, $o.rm, $body)
    };

    ($cond:expr, $arena:expr, $a:ident, $rm:expr, $body:expr) => {
        if $cond {
            (|| $body)()
        } else {
            #[allow(unused_mut)]
            $crate::utils::function::apply_loosem($arena, $a, $rm, |mut $a| $body)
        }
    };

    // Dyadic conditional application for underlying scalar ops
    ([scalar] $o:ident, $a:ident, $b:ident, $body:expr) => {
        maybe_apply!(
            $o.rd == [0, 0] || $o.rd[0] as usize >= $a.dims() && $o.rd[1] as usize >= $a.dims(),
            &$o.a,
            $a,
            $b,
            $o.rd,
            $body
        )
    };

    ($cond:expr, $arena:expr, $a:ident, $b:ident, $rd:expr, $body:expr) => {
        if $cond {
            (|| $body)()
        } else {
            #[allow(unused_mut)]
            $crate::utils::function::apply_loosed($arena, $a, $b, $rd, |mut $a, mut $b| $body)
        }
    };

    ([within] $o:ident, $a:ident, $body:expr) => {
        maybe_apply!($o.rm as usize >= $a.dims(), &$o.a, $a, $o.rm, $body)
    };

    ([within] $o:ident, $a:ident, $b:ident, $body:expr) => {
        maybe_apply!(
            $o.rd[0] as usize >= $a.dims() && $o.rd[1] as usize >= $b.dims(),
            &$o.a,
            $a,
            $b,
            $o.rd,
            $body
        )
    };

    ([op] $o:ident, $a:ident, $body:expr) => {
        unsafe {
            if !$a.is_list() || $o.rm as usize >= $a.as_list_unchecked().dims() {
                (|| $body)()
            } else {
                #[allow(unused_mut)]
                $crate::utils::function::apply_loosem($o.a, $a.to_list_unchecked(), $o.rm, |$a| {
                    {
                        let mut $a = Type::List($a);
                        $body
                    }?
                    .to_list()
                })
                .map(Type::from)
            }
        }
    };

    ([op] $o:ident, $a:ident, $b:ident, $body:expr) => {
        unsafe {
            if !$a.is_list()
                || !$b.is_list()
                || $o.rd[0] as usize >= $a.as_list_unchecked().dims()
                    && $o.rd[1] as usize >= $b.as_list_unchecked().dims()
            {
                (|| $body)()
            } else {
                #[allow(unused_mut)]
                $crate::utils::function::apply_loosed(
                    $o.a,
                    $a.to_list_unchecked(),
                    $b.to_list_unchecked(),
                    $o.rd,
                    |$a, $b| {
                        {
                            let mut $a = Type::List($a);
                            let mut $b = Type::List($b);
                            $body
                        }?
                        .to_list()
                    },
                )
                .map(Type::from)
            }
        }
    };
}

pub(crate) use maybe_apply;

// NOTE: `$bytes` outdated
macro_rules! scalar_op {
    ($bytes:expr, $op:expr, $a:ident, $b:ident, $d:ident) => {
        scalar_op!($bytes, $op, $a, $b,
            [l, r] = { l.$d(*r) }; { l.$d(*r) }; { l.$d(*r) };
        )
    };

    ($bytes:expr, $op:expr, $a:ident, $b:ident, [$l:ident, $r:ident] = $bl:block) => {
        scalar_op!($bytes, $op, $a, $b, [$l, $r] = $bl; $bl; $bl;)
    };

    ($bytes:expr, $op:expr, $a:ident, $b:ident, [$l:ident, $r:ident] = $e1:block; $e2:block; $e3:block;) => {{
        if $a.len() == $b.len() {
            $a.zip_apply($b.list(), |$l, $r| $e1);
            Ok($a)
        } else if $a.is_empty() {
            Ok($b)
        } else if $b.is_empty() {
            Ok($a)
        } else if $a.is_scalar() {
            let value = unsafe { $a.list().as_ptr().read() }; // get unchecked
            $b.zip_apply_scalar(&value, |$r, $l| $e2);
            Ok($b)
        } else if $b.is_scalar() {
            let value = unsafe { $b.list().as_ptr().read() };
            $a.zip_apply_scalar(&value, |$l, $r| $e3);
            Ok($a)
        } else if $a.len() % $b.len() == 0 {
            $a.zip_apply_cycle($b.list(), |$l, $r| $e1);
            Ok($a)
        } else if $b.len() % $a.len() == 0 {
            $b.zip_apply_cycle($a.list(), |$r, $l| $e1);
            Ok($b)
        } else {
            err!(Rank, concat!($op, " dyadic."))
        }
    }};
}

macro_rules! scalar_map {
    ($op:expr, $a:ident, $b:ident, [$l:ident, $r:ident] = $e1:block; $e2:block; $e3:block;) => {{
        if $a.len() == $b.len() {
            let values = $a.list();
            let rank = if $a.dims() >= $b.dims() { $a.rank() } else { $b.rank() };
            Ok(unsafe {
                Array::alloc_iter_inner(rank, values.iter().zip($b.list()).map(|($l, $r)| $e1))
            })
        } else if $a.is_empty() {
            Ok(Array::empty())
        } else if $b.is_empty() {
            Ok(Array::empty())
        } else if $a.is_scalar() {
            let $l = $a.list()[0];
            let rank = $b.rank();
            Ok(unsafe {
                Array::alloc_iter_inner(
                    rank,
                    $b.list().iter().zip(::std::iter::repeat_n($l, $b.len())).map(|($l, $r)| $e2),
                )
            })
        } else if $b.is_scalar() {
            let $r = $b.list()[0];
            let rank = $a.rank();
            Ok(unsafe {
                Array::alloc_iter_inner(
                    rank,
                    $a.list().iter().zip(::std::iter::repeat_n($r, $a.len())).map(|($l, $r)| $e3),
                )
            })
        } else if $a.len() % $b.len() == 0 {
            let m = $a.list();
            let o = $b.list();
            let rank = $a.rank();
            Ok(unsafe {
                Array::alloc_iter_inner(rank, m.iter().zip(o.iter().cycle()).map(|($l, $r)| $e1))
            })
        } else if $b.len() % $a.len() == 0 {
            let m = $b.list();
            let o = $a.list();
            let rank = $b.rank();
            Ok(unsafe {
                Array::alloc_iter_inner(rank, m.iter().zip(o.iter().cycle()).map(|($r, $l)| $e1))
            })
        } else {
            err!(Rank, concat!("dyadic ", $op))
        }
    }};
}

macro_rules! scalar_op_cycle {
    ($lanes:expr, $long:expr, $short:expr, $l:ident, $r:ident, $e:block) => {{
        let long = $long;
        let short = $short;
        let period = short.len();

        if period >= $lanes {
            for block in long.chunks_exact_mut(period) {
                for (l, $r) in block.iter_mut().zip(short) {
                    let $l = &*l;
                    *l = $e;
                }
            }
        } else {
            let buf: [_; 2 * $lanes] = std::array::from_fn(|i| short[i % period]);
            let step = $lanes % period;
            let mut off = 0;
            let mut values = long.chunks_exact_mut($lanes);
            for ls in &mut values {
                let rs = &buf[off..off + $lanes];
                for i in 0..$lanes {
                    let $l = &ls[i];
                    let $r = &rs[i];
                    ls[i] = $e;
                }
                off += step;
                if off >= period {
                    off -= period;
                }
            }
            for (l, $r) in values.into_remainder().iter_mut().zip(&buf[off..]) {
                let $l = &*l;
                *l = $e;
            }
        }
    }};
}

pub(crate) use scalar_map;
pub(crate) use scalar_op;
pub(crate) use scalar_op_cycle;

macro_rules! treat_as {
    ($tag:expr, $v:pat = $body:expr, $rest:expr) => {
        match $tag {
            b'I' => {
                let $v: Rc<[i64]> = $body;
                $rest
            }
            b'F' => {
                let $v: Rc<[OrderedFloat<f64>]> = $body;
                $rest
            }
            b'C' => {
                let $v: Rc<[u8]> = $body;
                $rest
            }
            b'B' => {
                let $v: Rc<[bool]> = $body;
                $rest
            }
            b'X' => {
                let $v: Rc<[Boxed]> = $body;
                $rest
            }
            _ => unreachable!(),
        }
    };

    ($tag:ident, $v:ident: Array = $body:expr, $rest:expr) => {
        match $tag {
            b'I' => {
                let $v: Array<i64> = $body;
                $rest
            }
            b'F' => {
                let $v: Array<OrderedFloat<f64>> = $body;
                $rest
            }
            b'C' => {
                let $v: Array<u8> = $body;
                $rest
            }
            b'B' => {
                let $v: Array<bool> = $body;
                $rest
            }
            b'X' => {
                let $v: Array<Boxed> = $body;
                $rest
            }
            _ => unreachable!(),
        }
    };
}

pub(crate) use treat_as;

// NOTE: Expects `r.len() > 1`
pub(crate) fn pad_rank<T>(
    (v, vr): (&[T], &[usize]), r: &[usize],
) -> Status<(Vec<T>, SmallVec<[usize; INLINE_SIZE]>)>
where
    T: Scalar,
{
    crate::check!(!vr.is_empty(), "Empty list passed");
    crate::check!(vr.len() <= r.len(), "Padding too small");

    if vr == r {
        return Ok((v.to_vec(), SmallVec::from_slice(vr)));
    }

    let dims = r.len();
    let mut rank = SmallVec::from_slice(r);
    rank[dims - 1] = *vr.get(dims - 1).unwrap_or(&1);

    let offs: SmallVec<[_; INLINE_SIZE]> = std::iter::once((1, 1))
        .chain((1..dims).scan((1, 1), |(old, new), i| {
            *old *= vr.get(i - 1).unwrap_or(&1);
            *new *= rank[i - 1];
            Some((*old, *new))
        }))
        .collect();

    let nlen = rank.iter().product();
    let mut b = vec![T::get_fill()?; nlen];
    for i in 0..v.len() {
        let mut j = 0;
        for k in 0..dims {
            let (off, noff) = offs[k];
            j += i / off % vr.get(k).unwrap_or(&1) * noff;
        }
        b[j] = v[i];
    }

    Ok((b, rank))
}

#[repr(C)]
pub(crate) struct EcoView<T: Scalar> {
    pub(crate) ptr: *mut T,
    pub(crate) i: usize,
}

// Previously was using `EcoVec`, but with the new way lists are handled, it is better to directly
// use an `Rc`'s allocation. Not much changes were required
pub(crate) fn build_rc<T: Scalar>(
    capacity: usize, f: impl FnOnce(&mut EcoView<T>) -> Status,
) -> Status<std::rc::Rc<[T]>> {
    let mut eco = std::rc::Rc::new_uninit_slice(capacity);
    let mutate = std::rc::Rc::get_mut(&mut eco).unwrap();
    let ptr = mutate.as_mut_ptr().cast();
    let mut view = EcoView { ptr, i: 0 };
    f(&mut view)?;
    if view.i != capacity {
        std::hint::cold_path();
        crate::err!(Internal, "[crate::utils::symbols::build_rc] interpreter bug.")
    } else {
        Ok(unsafe { eco.assume_init() })
    }
}

impl<T: Scalar> EcoView<T> {
    #[inline(always)]
    pub(crate) fn extend(&mut self, t: &[T]) {
        unsafe {
            std::ptr::copy_nonoverlapping(t.as_ptr(), self.ptr.add(self.i), t.len());
        }
        self.i += t.len();
    }

    #[inline(always)]
    pub(crate) fn extend_iter<U>(&mut self, t: U)
    where
        U: IntoIterator<Item = T>,
    {
        for item in t.into_iter() {
            self.push(item);
        }
    }

    #[inline(always)]
    pub(crate) fn push(&mut self, t: T) {
        unsafe {
            self.ptr.add(self.i).write(t);
            self.i += 1;
        }
    }
}
