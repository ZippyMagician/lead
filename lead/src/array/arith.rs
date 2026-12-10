use std::ops::*;

use crate::types::list::Array;
use crate::utils::error::err;
use crate::utils::symbols::*;

use num_traits::ops::wrapping;
use num_traits::{One, Zero};
use ordered_float::{Float, OrderedFloat};

macro_rules! create_op_typed {
    ($orig:ident, $t1:ty, $t2:ty, $t3:ty, $name:ident, $name2:ident, $mac:ident, |$a:ident, $b:ident| $body:block) => {
        #[inline(never)]
        pub fn $name($a: $t1, $b: $t2) -> $t3 {
            if $a.len() >= $b.len() {
                if $a.len() % $b.len() != 0 {
                    std::hint::cold_path();
                    return err!(
                        Rank,
                        concat!("for arithmetic operation: '", stringify!($orig), "'")
                    );
                }
                let rank = $a.rank();
                $mac!($b, |it| unsafe {
                    Array::try_alloc_iter(
                        rank,
                        $a.list().iter().zip(it.cycle()).map(|(&$a, $b)| $body).take($a.len()),
                    )
                    .map(List::from)
                })
            } else {
                if $b.len() % $a.len() != 0 {
                    std::hint::cold_path();
                    return err!(
                        Rank,
                        concat!("for arithmetic operation: '", stringify!($orig), "'")
                    );
                }
                let rank = $b.rank();
                $mac!($b, |it| unsafe {
                    Array::try_alloc_iter(
                        rank,
                        it.zip($a.list().iter().cycle()).map(|($b, &$a)| $body).take($b.len()),
                    )
                    .map(List::from)
                })
            }
        }

        // swapped
        #[inline(never)]
        pub fn $name2($b: $t1, $a: $t2) -> $t3 {
            if $a.len() >= $b.len() {
                if $a.len() % $b.len() != 0 {
                    std::hint::cold_path();
                    return err!(
                        Rank,
                        concat!("for arithmetic operation: '", stringify!($orig), "'")
                    );
                }
                let rank = $a.rank();
                $mac!($a, |it| unsafe {
                    Array::try_alloc_iter(
                        rank,
                        it.zip($b.list().iter().cycle()).map(|($a, &$b)| $body).take($a.len()),
                    )
                    .map(List::from)
                })
            } else {
                if $b.len() % $a.len() != 0 {
                    std::hint::cold_path();
                    return err!(
                        Rank,
                        concat!("for arithmetic operation: '", stringify!($orig), "'")
                    );
                }
                let rank = $b.rank();
                $mac!($a, |it| unsafe {
                    Array::try_alloc_iter(
                        rank,
                        $b.list().iter().zip(it.cycle()).map(|(&$b, $a)| $body).take($b.len()),
                    )
                    .map(List::from)
                })
            }
        }
    };
}

macro_rules! maybe_expand {
    ($orig:ident, true, |$a:ident, $b:ident| $alli:expr, $allf:expr, $opi:expr, $opf:expr, $opc:expr) => {
        #[inline]
        pub fn int_op($a: i64, $b: i64) -> Status<i64> {
            $opi
        }

        #[inline]
        pub fn float_op($a: OrderedFloat<f64>, $b: OrderedFloat<f64>) -> Status<OrderedFloat<f64>> {
            $opf
        }

        #[inline]
        pub fn char_op($a: u8, $b: u8) -> Status<u8> {
            $opc
        }

        #[inline(never)]
        fn typed_op_char($a: Array<u8>, $b: Array<u8>) -> Status<Array<u8>> {
            if $a.len() > $b.len() {
                if $a.len() % $b.len() != 0 {
                    std::hint::cold_path();
                    return err!(
                        Rank,
                        concat!("for arithmetic operation: '", stringify!($orig), "'")
                    );
                }

                unsafe {
                    Array::try_alloc_iter(
                        $a.rank(),
                        $a.list().iter().zip($b.list().iter().cycle()).map(|(&$a, &$b)| $opc),
                    )
                }
            } else if $a.len() == $b.len() {
                let rank = if $a.dims() >= $b.dims() { $a.rank() } else { $b.rank() };
                unsafe {
                    Array::try_alloc_iter(
                        rank,
                        $a.list().iter().zip($b.list().iter().cycle()).map(|(&$a, &$b)| $opc),
                    )
                }
            } else {
                if $b.len() % $a.len() != 0 {
                    std::hint::cold_path();
                    return err!(
                        Rank,
                        concat!("for arithmetic operation: '", stringify!($orig), "'")
                    );
                }

                unsafe {
                    Array::try_alloc_iter(
                        $b.rank(),
                        $b.list().iter().zip($a.list().iter().cycle()).map(|(&$b, &$a)| $opc),
                    )
                }
            }
        }

        #[inline]
        pub fn typed_op<const A: u8, const B: u8>($a: List, $b: List) -> Status<List> {
            match (A, B) {
                (b'I', b'I') => {
                    let mut $a = unsafe { $a.arrayi_unchecked() };
                    let mut $b = unsafe { $b.arrayi_unchecked() };
                    $alli
                }
                (b'F', b'F') => {
                    let mut $a = unsafe { $a.arrayf_unchecked() };
                    let mut $b = unsafe { $b.arrayf_unchecked() };
                    $allf
                }
                (b'C', b'C') => {
                    let $a = unsafe { $a.arrayc_unchecked() };
                    let $b = unsafe { $b.arrayc_unchecked() };
                    typed_op_char($a, $b).map(List::String)
                }
                _ => unreachable!(),
            }
        }
    };

    ($orig:ident, false, |$a:ident, $b:ident| $alli:expr, $allf:expr, $opi:expr, $opf:expr, $opc:expr) => {};
}

macro_rules! create_op_generic {
    ($name:ident, |$a:ident, $b:ident| $alli:expr, $allf:expr, $opi:expr, $opf:expr, $opc:expr, $cond:ident) => {
        pub(crate) mod $name {
            #![allow(unused_imports)]
            #![allow(dead_code)]
            #![allow(unused_mut)]
            use List::{Booleans as B, Boxes as X, Doubles as F, Integers as I, String as C};
            use ordered_float::{Float, OrderedFloat};
            use std::ops::*;
            use $crate::array::arith::*;
            use $crate::array::cast::Castable;
            use $crate::types::list::{Array, List};
            use $crate::types::scalar::Scalar;
            use $crate::utils::error::{Status, err};
            use $crate::utils::list::*;
            type Fl = OrderedFloat<f64>;

            create_op_typed!(
                $name,
                Array<Fl>,
                List,
                Status<List>,
                float_op_partial,
                float_op_partial_swap,
                iter_floats,
                |$a, $b| { $opf }
            );
            create_op_typed!(
                $name,
                Array<u8>,
                List,
                Status<List>,
                char_op_partial,
                char_op_partial_swap,
                iter_ints,
                |$a, $b| { $opc }
            );

            maybe_expand!($name, $cond, |$a, $b| $alli, $allf, $opi, $opf, $opc);

            #[inline]
            pub fn generic_op($a: List, $b: List) -> Status<List> {
                if $a.is_empty() {
                    std::hint::cold_path();
                    return Ok($b);
                } else if $b.is_empty() {
                    std::hint::cold_path();
                    return Ok($a);
                }

                match ($a, $b) {
                    (X(_), _) | (_, X(_)) => {
                        std::hint::cold_path();
                        err!(Box)
                    }
                    (I(mut $a), I(mut $b)) => $alli,
                    (F(mut $a), F(mut $b)) => $allf,
                    (F($a), $b) => float_op_partial($a, $b),
                    ($a, F($b)) => float_op_partial_swap($b, $a),
                    (C($a), $b) => char_op_partial($a, $b),
                    ($a, C($b)) => char_op_partial_swap($b, $a),
                    ($a, $b) => {
                        let count = usize::max($a.len(), $b.len());
                        let rank = if $a.len() > $b.len() { $a.rank() } else { $b.rank() };
                        iter_ints!($a, |$a| iter_ints!($b, |$b| unsafe {
                            Array::try_alloc_iter_untrusted(
                                rank,
                                $a.cycle().zip($b.cycle()).map(|($a, $b)| $opi).take(count),
                            )
                            .map(List::from)
                        }))
                    }
                }
            }
        }
    };
}

create_op_generic!(
    add,
    |a, b| a.add(b).map(I),
    a.add(b).map(F),
    Ok(a + b),
    Ok(a + b),
    {
        let hi = a as i64 + b as i64;
        if hi < 0 || hi > 255 {
            std::hint::cold_path();
            return err!(NaN, "[`C] '+' overflow.");
        }
        Ok(hi as u8)
    },
    true
);

create_op_generic!(
    wrapping_add,
    |a, b| a.wrapping_add(b).map(I),
    a.wrapping_add(b).map(F),
    Ok(a.wrapping_add(b)),
    Ok(a.wrapping_add(b)),
    {
        let a = (a & 255) as u8;
        let b = (b & 255) as u8;
        Ok(a.wrapping_add(b))
    },
    true
);

create_op_generic!(
    sub,
    |a, b| a.sub(b).map(I),
    a.sub(b).map(F),
    Ok(a - b),
    Ok(a - b),
    {
        let hi = a as i64 - b as i64;
        if hi < 0 || hi > 255 {
            std::hint::cold_path();
            return err!(NaN, "[`C] '-' overflow.");
        }
        Ok(hi as u8)
    },
    true
);

create_op_generic!(
    mul,
    |a, b| a.mul(b).map(I),
    a.mul(b).map(F),
    Ok(a * b),
    Ok(a * b),
    {
        let hi = a as i64 * b as i64;
        if hi < 0 || hi > 255 {
            std::hint::cold_path();
            return err!(NaN, "[`C] '*' overflow.");
        }
        Ok(hi as u8)
    },
    true
);

create_op_generic!(
    max,
    |a, b| {
        crate::utils::symbols::scalar_op!("[`I] '>.'", a, b,
            [l, r] = { std::cmp::max(*l, *r) }; { std::cmp::max(l, *r) }; { std::cmp::max(*l, r) };
        )
        .map(List::Integers)
    },
    {
        let mut a = a;
        let mut b = b;
        crate::utils::symbols::scalar_op!("[`F] '>.'", a, b,
            [l, r] = { std::cmp::max(*l, *r) }; { std::cmp::max(l, *r) }; { std::cmp::max(*l, r) };
        )
        .map(List::Doubles)
    },
    Ok(a.max(b)),
    Ok(Ord::max(a, b)),
    {
        let hi = (a as i64).max(b as i64);
        Ok(hi as u8)
    },
    true
);

create_op_generic!(
    min,
    |a, b| {
        crate::utils::symbols::scalar_op!("[`I] '<.'", a, b,
            [l, r] = { std::cmp::min(*l, *r) }; { std::cmp::min(l, *r) }; { std::cmp::min(*l, r) };
        )
        .map(List::Integers)
    },
    {
        let mut a = a;
        let mut b = b;
        crate::utils::symbols::scalar_op!("[`F] '<.'", a, b,
            [l, r] = { std::cmp::min(*l, *r) }; { std::cmp::min(l, *r) }; { std::cmp::min(*l, r) };
        )
        .map(List::Doubles)
    },
    Ok(a.min(b)),
    Ok(Ord::min(a, b)),
    {
        let hi = (a as i64).min(b as i64);
        Ok(hi as u8)
    },
    true
);

create_op_generic!(
    pow,
    |a, b| {
        let mut a = a.cast_f64().unwrap();
        let mut b = b.cast_f64().unwrap();
        crate::utils::symbols::scalar_op!("[`I] '^'", a, b,
            [l, r] = { l.powf(*r) }; { l.powf(*r) }; { l.powf(r) };
        )
        .map(List::Doubles)
    },
    {
        let mut a = a;
        let mut b = b;
        crate::utils::symbols::scalar_op!("[`F] '^'", a, b,
            [l, r] = { l.powf(*r) }; { l.powf(*r) }; { l.powf(r) };
        )
        .map(List::Doubles)
    },
    Ok(a.to_float()?.powf(b.to_float()?)),
    Ok(a.powf(b)),
    {
        let hi = (a as i64).pow(b as u32);
        if hi < 0 || hi > 255 {
            std::hint::cold_path();
            return err!(NaN, "[`C] '^' overflow.");
        }
        Ok(hi as u8)
    },
    false
);

create_op_generic!(
    div,
    |a, b| a.div(b).map(I),
    a.div(b).map(F),
    {
        if b == 0 {
            std::hint::cold_path();
            return err!(NaN, "divide by zero.");
        }
        Ok(a / b)
    },
    {
        if b == 0. {
            std::hint::cold_path();
            return err!(NaN, "divide by zero.");
        }
        Ok(a / b)
    },
    {
        if b == 0 {
            std::hint::cold_path();
            return err!(NaN, "divide by zero.");
        }

        let hi = a as i64 / b as i64;
        if hi < 0 || hi > 255 {
            std::hint::cold_path();
            return err!(NaN, "[`C] '%' overflow.");
        }
        Ok(hi as u8)
    },
    true
);

create_op_generic!(
    rem,
    |a, b| a.rem(b).map(I),
    a.rem(b).map(F),
    {
        if b == 0 {
            std::hint::cold_path();
            return err!(NaN, "divide by zero.");
        }
        Ok(a.rem_euclid(b))
    },
    {
        if b == 0. {
            std::hint::cold_path();
            return err!(NaN, "divide by zero.");
        }
        Ok(OrderedFloat(a.into_inner().rem_euclid(b.into_inner())))
    },
    {
        if b == 0 {
            std::hint::cold_path();
            return err!(NaN, "divide by zero.");
        }

        let hi = (a as i64).rem_euclid(b as i64);
        if hi < 0 || hi > 255 {
            std::hint::cold_path();
            return err!(NaN, "[`C] '|' overflow.");
        }
        Ok(hi as u8)
    },
    true
);

// TODO: Fix partial ops so it can be `true`
create_op_generic!(
    binom,
    |a, b| {
        crate::utils::symbols::scalar_op!("[`I] '!'", a, b,
            [l, r] = { binom_i64(*l, *r) }; { binom_i64(l, *r) }; { binom_i64(*l, r) };
        )
        .map(List::Integers)
    },
    {
        crate::utils::symbols::scalar_op!("[`F] '!'", a, b,
            [l, r] = { binom_f64(*l, *r) }; { binom_f64(l, *r) }; { binom_f64(*l, r) };
        )
        .map(List::Doubles)
    },
    Ok(binom_i64(a, b)),
    Ok(binom_f64(a, b)),
    {
        let hi = binom_i64(a as i64, b as i64);
        Ok(hi)
    },
    false
);

#[inline]
pub(crate) fn binom_i64(mut n: i64, k: i64) -> i64 {
    let mut r: i64 = 1;
    if k > n {
        return 0;
    }
    for d in 1..=k {
        r *= n;
        n -= 1;
        r /= d;
    }
    r
}

type Fl = OrderedFloat<f64>;
#[inline]
pub(crate) fn binom_f64(mut n: Fl, k: Fl) -> Fl {
    let mut r = OrderedFloat(1f64);
    if k > n {
        return Fl::zero();
    }
    let mut d = Fl::one();
    loop {
        if d > k {
            break;
        }
        r *= n;
        r /= d;
        n -= Fl::one();
        d += Fl::one();
    }
    r
}

trait WrappingAdd {
    type Output;
    fn wrapping_add(self, rhs: Self) -> Self::Output;
}

trait RemEuclid {
    type Output;
    fn rem_euclid(self, rhs: Self) -> Self::Output;
}

impl WrappingAdd for OrderedFloat<f64> {
    type Output = Self;
    #[inline]
    fn wrapping_add(self, rhs: Self) -> Self {
        let sum = self + rhs;
        if sum.is_infinite() && self.is_finite() && rhs.is_finite() {
            if sum > OrderedFloat::zero() {
                (self - f64::MAX) + (rhs - f64::MAX)
            } else {
                (self + f64::MAX) + (rhs + f64::MAX)
            }
        } else {
            sum
        }
    }
}

impl RemEuclid for OrderedFloat<f64> {
    type Output = Self;
    #[inline]
    fn rem_euclid(self, rhs: Self) -> Self {
        Self(self.0.rem_euclid(rhs.0))
    }
}

macro_rules! impl_numeric_traits {
    ($($t:ty),*) => {$(
        impl WrappingAdd for $t {
            type Output = Self;
            #[inline(always)]
            fn wrapping_add(self, rhs: Self) -> Self {
                wrapping::WrappingAdd::wrapping_add(&self, &rhs)
            }
        }
    )*};
}

impl_numeric_traits![i64, u8];

macro_rules! impl_self_ops {
    ($($t:ty)|*) => {$(
        impl_self_ops! {
            $t, Add, add, add, "'+'";
            $t, WrappingAdd, wrapping_add, wrapping_add, "'+:'";
            $t, Sub, sub, sub, "'-'";
            $t, Mul, mul, mul, "'*'";
            $t, Div, div, div, "'%'";
            $t, Rem, rem, rem_euclid, "'|'";
        }
    )*};

    ($($t:ty, $tr:ty, $name:ident, $fn:ident, $tag:expr);*;) => {$(
        impl $tr for Array<$t> {
            type Output = $crate::utils::error::Status<Array<$t>>;
            fn $name(mut self, mut rhs: Self) -> Self::Output {
                scalar_op!($tag, self, rhs, $fn)
            }
        }
    )*};
}

impl_self_ops![i64 | OrderedFloat<f64> | u8];
