use std::borrow::Cow;
use std::boxed::Box;
use std::cmp::PartialEq;
use std::fmt::{self, Debug, Display};
use std::hash::Hash;
use std::ops::*;

use super::Type;
use super::list::{Array, List};

use crate::utils::{self, Arena, display_boxed, fmt_float, fmt_num};
use utils::error::{Status, err};
use utils::number::ZERO;

use ordered_float::{FloatCore, OrderedFloat};
use typed_arena;

// NOTE: Drop Arena/Copy bound, change `Boxed` type to wrap `Rc`, maybe? Or roll a custom
// reference counter like `ecow::EcoVec` does
pub trait Scalar:
    Display + PartialEq + PartialOrd + Eq + Ord + Clone + Copy + Hash + Default
{
    const TYPE: u8;

    fn size(&self) -> usize;
    fn get_type() -> u8;
    fn wrap(s: Array<Self>) -> List;

    fn fmt_lead(&self) -> Cow<'static, str>;

    fn to_num(&self) -> Status<i64>;
    fn to_float(&self) -> Status<OrderedFloat<f64>>;
    fn to_bool(&self) -> Status<bool>;
    fn to_char(&self) -> Status<u8>;
    fn unbox(&self) -> &Type;

    fn get_fill() -> Status<Self>;
}

impl Scalar for i64 {
    const TYPE: u8 = b'I';

    #[inline(always)]
    fn size(&self) -> usize {
        std::mem::size_of::<i64>()
    }

    #[inline(always)]
    fn get_type() -> u8 {
        Self::TYPE
    }

    #[inline(always)]
    fn wrap(s: Array<i64>) -> List {
        List::Integers(s)
    }

    #[inline(always)]
    fn fmt_lead(&self) -> Cow<'static, str> {
        fmt_num(*self).into()
    }

    #[inline(always)]
    fn to_num(&self) -> Status<i64> {
        Ok(*self)
    }

    #[inline(always)]
    fn to_float(&self) -> Status<OrderedFloat<f64>> {
        (self.unsigned_abs() <= 1 << 53).then(|| Ok(OrderedFloat(*self as f64))).unwrap_or_else(
            || {
                Ok(if self.signum() == 1 {
                    OrderedFloat::infinity()
                } else {
                    OrderedFloat::neg_infinity()
                })
            },
        )
        // .unwrap_or_else(|| err!(Value, format!("'{self}' is not valid as [`F].")))
    }

    #[inline(always)]
    fn to_bool(&self) -> Status<bool> {
        Ok(*self != 0)
    }

    #[inline(always)]
    fn to_char(&self) -> Status<u8> {
        if *self >= 0 && *self < 256 { Ok(*self as u8) } else { err!(Value, "Invalid character.") }
    }

    #[inline(always)]
    fn get_fill() -> Status<i64> {
        Ok(0)
    }

    #[inline(always)]
    fn unbox(&self) -> &Type {
        unreachable!()
    }
}

impl Scalar for OrderedFloat<f64> {
    const TYPE: u8 = b'F';

    #[inline(always)]
    fn size(&self) -> usize {
        std::mem::size_of::<f64>()
    }

    #[inline(always)]
    fn get_type() -> u8 {
        Self::TYPE
    }

    #[inline(always)]
    fn wrap(s: Array<OrderedFloat<f64>>) -> List {
        List::Doubles(s)
    }

    #[inline(always)]
    fn fmt_lead(&self) -> Cow<'static, str> {
        fmt_float(*self)
    }

    #[inline(always)]
    fn to_num(&self) -> Status<i64> {
        if self.0 >= -9223372036854775808.0 && self.0 < 9223372036854775808.0 {
            Ok(self.0 as i64)
        } else if self.signum() > ZERO {
            Ok(i64::MAX)
        } else {
            Ok(i64::MIN)
        }
        // err!(NaN, format!("'{self}' is not valid as [`I]."))
    }

    #[inline(always)]
    fn to_float(&self) -> Status<OrderedFloat<f64>> {
        Ok(*self)
    }

    #[inline(always)]
    fn to_bool(&self) -> Status<bool> {
        Ok(*self != 0.)
    }

    #[inline(always)]
    fn to_char(&self) -> Status<u8> {
        if self.fract() == 0. {
            let u: i32 = self.0.floor() as i128 as i32;
            if u >= 0 && u < 256 { Ok(u as u8) } else { err!(Value, "Invalid [`C].") }
        } else {
            err!(Value, "[`F] is not a whole number, cannot convert to [`C].")
        }
    }

    #[inline(always)]
    fn get_fill() -> Status<OrderedFloat<f64>> {
        Ok(OrderedFloat(0.))
    }

    #[inline(always)]
    fn unbox(&self) -> &Type {
        unreachable!()
    }
}

impl Scalar for bool {
    const TYPE: u8 = b'B';

    #[inline(always)]
    fn size(&self) -> usize {
        std::mem::size_of::<bool>()
    }

    #[inline(always)]
    fn get_type() -> u8 {
        Self::TYPE
    }

    #[inline(always)]
    fn wrap(s: Array<bool>) -> List {
        List::Booleans(s)
    }

    #[inline(always)]
    fn fmt_lead(&self) -> Cow<'static, str> {
        if *self { Cow::Borrowed("1") } else { Cow::Borrowed("0") }
    }

    #[inline(always)]
    fn to_num(&self) -> Status<i64> {
        Ok(*self as u8 as i64)
    }

    #[inline(always)]
    fn to_float(&self) -> Status<OrderedFloat<f64>> {
        Ok(OrderedFloat(*self as u8 as f64))
    }

    #[inline(always)]
    fn to_bool(&self) -> Status<bool> {
        Ok(*self)
    }

    #[inline(always)]
    fn to_char(&self) -> Status<u8> {
        Ok(*self as u8)
    }

    #[inline(always)]
    fn get_fill() -> Status<bool> {
        Ok(false)
    }

    #[inline(always)]
    fn unbox(&self) -> &Type {
        unreachable!()
    }
}

// Strings
impl Scalar for u8 {
    const TYPE: u8 = b'C';

    #[inline(always)]
    fn size(&self) -> usize {
        std::mem::size_of::<u8>()
    }

    #[inline(always)]
    fn get_type() -> u8 {
        Self::TYPE
    }

    #[inline(always)]
    fn wrap(s: Array<u8>) -> List {
        List::String(s)
    }

    // Should be handled separately
    #[inline(always)]
    fn fmt_lead(&self) -> Cow<'static, str> {
        unreachable!()
    }

    #[inline(always)]
    fn to_num(&self) -> Status<i64> {
        Ok(*self as i64)
    }

    #[inline(always)]
    fn to_float(&self) -> Status<OrderedFloat<f64>> {
        Ok(OrderedFloat(*self as f64))
    }

    #[inline(always)]
    fn to_bool(&self) -> Status<bool> {
        Ok(*self != 0)
    }

    #[inline(always)]
    fn to_char(&self) -> Status<u8> {
        Ok(*self)
    }

    #[inline(always)]
    fn get_fill() -> Status<u8> {
        Ok(b' ')
    }

    #[inline(always)]
    fn unbox(&self) -> &Type {
        unreachable!()
    }
}

impl Scalar for Boxed {
    const TYPE: u8 = b'X';

    #[inline(always)]
    fn size(&self) -> usize {
        std::mem::size_of::<*const Type>()
    }

    #[inline(always)]
    fn get_type() -> u8 {
        Self::TYPE
    }

    #[inline(always)]
    fn wrap(s: Array<Boxed>) -> List {
        List::Boxes(s)
    }

    #[inline(always)]
    fn fmt_lead(&self) -> Cow<'static, str> {
        format!("{}", *self).into()
    }

    #[inline(always)]
    fn to_num(&self) -> Status<i64> {
        err!(Value, "cast [`X] to [`X]")
    }

    #[inline(always)]
    fn to_float(&self) -> Status<OrderedFloat<f64>> {
        err!(Value, "cast [`X] to [`F]")
    }

    #[inline(always)]
    fn to_bool(&self) -> Status<bool> {
        err!(Value, "cast [`X] to [`B].")
    }

    #[inline(always)]
    fn to_char(&self) -> Status<u8> {
        err!(Value, "cast [`X] to [`C]")
    }

    #[inline(always)]
    fn get_fill() -> Status<Boxed> {
        std::hint::cold_path();
        err!(Value, "No valid fill type for [`X].")
    }

    #[inline(always)]
    fn unbox(&self) -> &Type {
        unsafe { &***self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Eq, Ord, Hash, Default)]
#[repr(transparent)]
pub struct Boxed(pub(crate) *mut Type);

impl Boxed {
    #[inline]
    pub(crate) unsafe fn steal_box(&self) -> Type {
        std::mem::take(unsafe { &mut **&self.0 })
    }

    #[inline]
    pub(crate) unsafe fn get(&self) -> Type {
        self.unbox().clone()
    }
}

impl Deref for Boxed {
    type Target = *mut Type;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Display for Boxed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_null() {
            err!(MemoryFault, "Lost Box"; !);
        }
        // SAFETY: Pointer checked. Taking reference, so other pointers are still valid
        let list: &Type = unsafe { &*self.0 };
        write!(f, "{}", display_boxed(format!("{list}"), None, None)?)
    }
}

#[inline]
pub fn boxed(a: &Arena, l: List) -> Status<Boxed> {
    let arena = a.borrow_mut();
    let l = l.into();
    let r = arena.alloc(l);
    Ok(Boxed(r))
}

#[inline]
pub fn boxed_t(a: &Arena, l: Type) -> Status<Boxed> {
    let arena = a.borrow_mut();
    let r = arena.alloc(l);
    Ok(Boxed(r))
}

#[inline]
pub fn boxed_custom(a: &mut typed_arena::Arena<Type>, l: Type) -> Status<Boxed> {
    let r = a.alloc(l);
    Ok(Boxed(r))
}

#[inline]
pub fn boxed_leak(l: List) -> Status<Boxed> {
    let l = l.into();
    Ok(Boxed(Box::into_raw(Box::new(l))))
}
