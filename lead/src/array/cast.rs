use std::rc::Rc;

use crate::types::list::{Array, List, Scalars};
use crate::types::scalar::{self, Boxed, Scalar};
use crate::utils::Arena;
use crate::utils::error::{Status, err};
use crate::utils::symbols::for_0;

use ordered_float::OrderedFloat;

pub trait Castable {
    fn cast_i64(self) -> Status<Array<i64>>;
    fn cast_f64(self) -> Status<Array<OrderedFloat<f64>>>;
    fn cast_bool(self) -> Status<Array<bool>>;
    fn cast_char(self) -> Status<Array<u8>>;
}

impl<T: Scalar> Array<T>
where
    Array<T>: Castable,
{
    // SAFETY: Caller must ensure tag and type match
    pub unsafe fn to_cast_const<U: Scalar, const TAG: u8>(self) -> Status<Array<U>> {
        match TAG {
            b'I' if const { T::TYPE == b'I' } => unsafe { Ok(self.treat_as()) },
            b'I' => unsafe { Ok(self.cast_i64()?.treat_as()) },
            b'F' if const { T::TYPE == b'F' } => unsafe { Ok(self.treat_as()) },
            b'F' => unsafe { Ok(self.cast_f64()?.treat_as()) },
            b'C' if const { T::TYPE == b'C' } => unsafe { Ok(self.treat_as()) },
            b'C' => unsafe { Ok(self.cast_char()?.treat_as()) },
            b'B' if const { T::TYPE == b'B' } => unsafe { Ok(self.treat_as()) },
            b'B' => unsafe { Ok(self.cast_bool()?.treat_as()) },
            b'X' => err!(Box),
            _ => unsafe { std::hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn to_cast(self, tag: u8) -> Status<List> {
        let res = match tag {
            b'I' => match self {
                _ if T::TYPE == tag => T::wrap(self),
                _ => List::Integers(self.cast_i64()?),
            },
            b'F' => match self {
                _ if T::TYPE == tag => T::wrap(self),
                _ => List::Doubles(self.cast_f64()?),
            },
            b'C' => match self {
                _ if T::TYPE == tag => T::wrap(self),
                _ => List::String(self.cast_char()?),
            },
            b'B' => match self {
                _ if T::TYPE == tag => T::wrap(self),
                _ => List::Booleans(self.cast_bool()?),
            },
            _ => {
                std::hint::cold_path();
                return err!(Box);
            }
        };
        Ok(res)
    }

    #[inline(always)]
    pub unsafe fn treat_as<U: Scalar>(self) -> Array<U> {
        unsafe { std::mem::transmute(self) }
    }

    #[inline(always)]
    pub unsafe fn treat_as_ref<U: Scalar>(&self) -> &Array<U> {
        unsafe { std::mem::transmute(self) }
    }

    #[inline]
    pub fn box_elems(self, arena: &Arena) -> Status<Array<Boxed>> {
        match T::TYPE {
            #[cfg(target_pointer_width = "64")]
            b'I' => unsafe {
                let mut a: Array<Boxed> = std::mem::transmute(self);
                for_0!(a; [v] = scalar::boxed(arena, Array::scalar(std::mem::transmute::<_, i64>(*v)))?);
                Ok(a)
            },
            #[cfg(target_pointer_width = "64")]
            b'F' => unsafe {
                let mut a: Array<Boxed> = std::mem::transmute(self);
                for_0!(a; [v] = scalar::boxed(arena, Array::scalar(std::mem::transmute::<_, OrderedFloat<f64>>(*v)))?);
                Ok(a)
            },
            b'X' => Ok(unsafe { std::mem::transmute(self) }),
            _ => unsafe {
                Array::try_alloc_iter(
                    self.rank(),
                    self.list().iter().map(|n| scalar::boxed(arena, Array::scalar(*n))),
                )
            },
        }
    }
}

impl Castable for Array<i64> {
    #[inline(always)]
    fn cast_i64(self) -> Status<Self> {
        Ok(self)
    }

    #[inline]
    fn cast_f64(mut self) -> Status<Array<OrderedFloat<f64>>> {
        if Rc::get_mut(&mut self.dt.v).is_none() {
            let rc: Rc<[OrderedFloat<f64>]> =
                self.list().iter().map(|n| n.to_float().unwrap()).collect();
            Ok(Array::new(rc, self.ds, self.rk))
        } else {
            let vals = Rc::get_mut(&mut self.dt.v).unwrap();
            // SAFETY: trust me bro
            // i64 and f64 are the same size, so we do some transmutation fuckery to perform the
            // casting in place
            unsafe {
                let floats: &mut [OrderedFloat<f64>] = std::mem::transmute(vals);
                for i in 0..floats.len() {
                    floats[i] = std::mem::transmute::<OrderedFloat<f64>, i64>(floats[i])
                        .to_float()
                        .unwrap();
                }
                Ok(Array::new(
                    std::mem::transmute::<_, Rc<[OrderedFloat<f64>]>>(self.dt.v),
                    self.ds,
                    self.rk,
                ))
            }
        }
    }

    #[inline]
    fn cast_bool(self) -> Status<Array<bool>> {
        let rc: Rc<[bool]> = self.list().iter().map(|n| n.to_bool().unwrap()).collect();
        Ok(Array::new(rc, self.ds, self.rk))
    }

    #[inline]
    fn cast_char(self) -> Status<Array<u8>> {
        let rc: Rc<[u8]> = self.list().iter().map(|n| n.to_char()).collect::<Status<_>>()?;
        Ok(Array::new(rc, self.ds, self.rk))
    }
}

impl Castable for Array<OrderedFloat<f64>> {
    #[inline(always)]
    fn cast_f64(self) -> Status<Self> {
        Ok(self)
    }

    #[inline]
    fn cast_i64(mut self) -> Status<Array<i64>> {
        if Rc::get_mut(&mut self.dt.v).is_none() {
            let rc: Rc<[i64]> = self.list().iter().map(|n| n.to_num()).collect::<Status<_>>()?;
            Ok(Array::new(rc, self.ds, self.rk))
        } else {
            let vals = Rc::get_mut(&mut self.dt.v).unwrap();
            // SAFETY: see above
            unsafe {
                let nums: &mut [i64] = std::mem::transmute(vals);
                for i in 0..nums.len() {
                    nums[i] = std::mem::transmute::<i64, OrderedFloat<f64>>(nums[i]).to_num()?;
                }
                Ok(Array::new(std::mem::transmute::<_, Rc<[i64]>>(self.dt.v), self.ds, self.rk))
            }
        }
    }

    #[inline]
    fn cast_bool(self) -> Status<Array<bool>> {
        let rc: Rc<[bool]> = self.list().iter().map(|n| n.to_bool().unwrap()).collect();
        Ok(Array::new(rc, self.ds, self.rk))
    }

    #[inline]
    fn cast_char(self) -> Status<Array<u8>> {
        let rc: Rc<[u8]> = self.list().iter().map(|n| n.to_char()).collect::<Status<_>>()?;
        Ok(Array::new(rc, self.ds, self.rk))
    }
}

impl Castable for Array<bool> {
    #[inline(always)]
    fn cast_bool(self) -> Status<Self> {
        Ok(self)
    }

    #[inline]
    fn cast_i64(self) -> Status<Array<i64>> {
        let rc: Rc<[i64]> = self.list().iter().map(|n| n.to_num().unwrap()).collect();
        Ok(Array::new(rc, self.ds, self.rk))
    }

    #[inline]
    fn cast_f64(self) -> Status<Array<OrderedFloat<f64>>> {
        let rc: Rc<[OrderedFloat<f64>]> =
            self.list().iter().map(|n| n.to_float().unwrap()).collect();
        Ok(Array::new(rc, self.ds, self.rk))
    }

    #[inline]
    fn cast_char(self) -> Status<Array<u8>> {
        Ok(Array {
            dt: unsafe { std::mem::transmute::<Scalars<bool>, Scalars<u8>>(self.dt) },
            ds: self.ds,
            rk: self.rk,
        })
    }
}

impl Castable for Array<u8> {
    #[inline(always)]
    fn cast_char(self) -> Status<Self> {
        Ok(self)
    }

    #[inline]
    fn cast_i64(self) -> Status<Array<i64>> {
        let rc: Rc<[i64]> = self.list().iter().map(|n| n.to_num().unwrap()).collect();
        Ok(Array::new(rc, self.ds, self.rk))
    }

    #[inline]
    fn cast_f64(self) -> Status<Array<OrderedFloat<f64>>> {
        let rc: Rc<[OrderedFloat<f64>]> =
            self.list().iter().map(|n| n.to_float().unwrap()).collect();
        Ok(Array::new(rc, self.ds, self.rk))
    }

    #[inline]
    #[allow(unnecessary_transmutes)]
    fn cast_bool(mut self) -> Status<Array<bool>> {
        if Rc::get_mut(&mut self.dt.v).is_none() {
            let rc: Rc<[bool]> = self.list().iter().map(|n| n.to_bool().unwrap()).collect();
            Ok(Array::new(rc, self.ds, self.rk))
        } else {
            let vals = Rc::get_mut(&mut self.dt.v).unwrap();
            // SAFETY: see above
            unsafe {
                let nums: &mut [bool] = std::mem::transmute(vals);
                for i in 0..nums.len() {
                    nums[i] = std::mem::transmute::<bool, u8>(nums[i]).to_bool().unwrap();
                }
                Ok(Array::new(std::mem::transmute::<_, Rc<[bool]>>(self.dt.v), self.ds, self.rk))
            }
        }
    }
}

impl Castable for Array<Boxed> {
    #[inline(always)]
    fn cast_i64(self) -> Status<Array<i64>> {
        err!(Box)
    }

    #[inline(always)]
    fn cast_f64(self) -> Status<Array<OrderedFloat<f64>>> {
        err!(Box)
    }

    #[inline(always)]
    fn cast_bool(self) -> Status<Array<bool>> {
        err!(Box)
    }

    #[inline(always)]
    fn cast_char(self) -> Status<Array<u8>> {
        err!(Box)
    }
}
