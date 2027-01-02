// NOTE: Arrays should reject incompatible concatenations/contents
// i.e., all internal scalars should be the same matching types.
// That is, numeric / character / boxed
// Maybe booleans as well?

use std::borrow::Cow;
use std::fmt::{self, Display};
use std::hash::Hash;
use std::hint;
use std::rc::Rc;

use super::scalar::{self, Boxed, Scalar};
use crate::check;
use crate::utils::Arena;
use crate::utils::display_boxed_lines;
use crate::utils::error::{Status, err};
use crate::utils::list::with_list;
use crate::utils::symbols::{build_rc, scalar_op_cycle};

use ordered_float::OrderedFloat;
use smallvec::{SmallVec, smallvec};

pub(crate) const INLINE_SIZE: usize = 2;

#[derive(Clone, Debug, Hash)]
#[repr(u8, C)]
pub enum List {
    Integers(Array<i64>) = b'I',
    Doubles(Array<OrderedFloat<f64>>) = b'F',
    Booleans(Array<bool>) = b'B',
    String(Array<u8>) = b'C',
    Boxes(Array<Boxed>) = b'X',
}

#[repr(C)]
struct Repr {
    pub tag: u8,
    pub ds: usize,
    pub rk: SmallVec<[usize; INLINE_SIZE]>,
    pub s: usize,
    pub e: usize,
}

impl List {
    #[inline(always)]
    pub fn empty() -> Self {
        Self::Integers(Array::empty())
    }

    #[inline]
    pub fn string<T: AsRef<str>>(data: T) -> Self {
        let data = data.as_ref();
        let size = data.len();
        unsafe { Array::<u8>::alloc_iter(&[size], data.bytes()).unwrap() }
    }

    // `std::mem::transmute::<_, &Repr>(self).tag`
    #[inline(always)]
    pub fn get_type(&self) -> u8 {
        match &self {
            Self::Integers(_) => b'I',
            Self::Doubles(_) => b'F',
            Self::Booleans(_) => b'B',
            Self::String(_) => b'C',
            Self::Boxes(_) => b'X',
        }
    }

    // SAFETY: See `array::cast`.
    #[inline(never)]
    pub(crate) unsafe fn to_cast_const<U: Scalar>(self) -> Status<Array<U>> {
        with_list!(self, |l| unsafe { l.to_cast_const() })
    }

    pub fn to_cast(self, t: u8) -> Status<Self> {
        with_list!(self, |l| l.to_cast(t))
    }

    #[inline(always)]
    pub unsafe fn treat_as<U: Scalar>(self) -> Array<U> {
        match U::get_type() {
            b'I' => unsafe { self.arrayi_unchecked().treat_as() },
            b'F' => unsafe { self.arrayf_unchecked().treat_as() },
            b'B' => unsafe { self.arrayb_unchecked().treat_as() },
            b'C' => unsafe { self.arrayc_unchecked().treat_as() },
            b'X' => unsafe { self.arrayx_unchecked().treat_as() },
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline(always)]
    pub unsafe fn treat_as_ref<U: Scalar>(&self) -> &Array<U> {
        match U::get_type() {
            b'I' => unsafe { self.as_arrayi_unchecked().treat_as_ref() },
            b'F' => unsafe { self.as_arrayf_unchecked().treat_as_ref() },
            b'B' => unsafe { self.as_arrayb_unchecked().treat_as_ref() },
            b'C' => unsafe { self.as_arrayc_unchecked().treat_as_ref() },
            b'X' => unsafe { self.as_arrayx_unchecked().treat_as_ref() },
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn is_truthy(&self) -> bool {
        if self.is_empty() {
            return true;
        }

        match &self {
            Self::Integers(l) => unsafe { l.list().get_unchecked(0).to_bool().unwrap_unchecked() },
            Self::Doubles(l) => unsafe { l.list().get_unchecked(0).to_bool().unwrap_unchecked() },
            Self::Booleans(l) => unsafe { *l.list().get_unchecked(0) },
            Self::String(l) => unsafe { l.list().get_unchecked(0).to_bool().unwrap_unchecked() },
            Self::Boxes(_) => false,
        }
    }

    // TODO: Add on to these as I need them
    #[inline]
    pub unsafe fn arrayi_unchecked(self) -> Array<i64> {
        match self {
            Self::Integers(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn as_arrayi_unchecked(&self) -> &Array<i64> {
        match self {
            Self::Integers(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn arrayf_unchecked(self) -> Array<OrderedFloat<f64>> {
        match self {
            Self::Doubles(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn as_arrayf_unchecked(&self) -> &Array<OrderedFloat<f64>> {
        match self {
            Self::Doubles(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub fn as_arrayc(&self) -> Status<&Array<u8>> {
        match self {
            Self::String(a) => Ok(a),
            _ => err!(Value, "Expected string."),
        }
    }

    #[inline]
    pub unsafe fn arrayc_unchecked(self) -> Array<u8> {
        match self {
            Self::String(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn as_arrayc_unchecked(&self) -> &Array<u8> {
        match self {
            Self::String(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn arrayb_unchecked(self) -> Array<bool> {
        match self {
            Self::Booleans(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn as_arrayb_unchecked(&self) -> &Array<bool> {
        match self {
            Self::Booleans(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub fn arrayx(self) -> Status<Array<Boxed>> {
        match self {
            Self::Boxes(a) => Ok(a),
            _ => err!(Value, "Expected array of boxes."),
        }
    }

    #[inline]
    pub unsafe fn arrayx_unchecked(self) -> Array<Boxed> {
        match self {
            Self::Boxes(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub unsafe fn as_arrayx_unchecked(&self) -> &Array<Boxed> {
        match self {
            Self::Boxes(a) => a,
            _ => unsafe {
                hint::unreachable_unchecked();
            },
        }
    }

    #[inline]
    pub fn as_str<'a>(&'a self) -> Status<Cow<'a, str>> {
        match &self {
            Self::String(c) => c.as_str(),
            Self::Integers(i) => i.as_str(),
            _ => err!(Value, "List not a valid string."),
        }
    }

    #[inline]
    pub fn listi(&self) -> Status<&[i64]> {
        if let Self::Integers(l) = &self { Ok(l.list()) } else { err!(Value, "List not [`I].") }
    }

    #[inline]
    pub fn listi_mut(&mut self) -> Status<&mut [i64]> {
        if let Self::Integers(l) = self { Ok(l.list_mut()) } else { err!(Value, "List not [`I].") }
    }

    #[inline]
    pub fn listf(&self) -> Status<&[OrderedFloat<f64>]> {
        if let Self::Doubles(l) = &self { Ok(l.list()) } else { err!(Value, "List not [`F].") }
    }

    #[inline]
    pub fn listf_mut(&mut self) -> Status<&mut [OrderedFloat<f64>]> {
        if let Self::Doubles(l) = self { Ok(l.list_mut()) } else { err!(Value, "List not [`F].") }
    }

    #[inline]
    pub fn listb(&self) -> Status<&[bool]> {
        if let Self::Booleans(l) = &self { Ok(l.list()) } else { err!(Value, "List not [`B].") }
    }

    #[inline]
    pub fn listc(&self) -> Status<&[u8]> {
        if let Self::String(l) = &self { Ok(l.list()) } else { err!(Value, "List not [`C].") }
    }

    #[inline]
    pub fn listx(&self) -> Status<&[Boxed]> {
        if let Self::Boxes(l) = &self { Ok(l.list()) } else { err!(Value, "List not [`X].") }
    }

    #[inline(always)]
    pub unsafe fn listi_unchecked(&self) -> &[i64] {
        let Self::Integers(l) = &self else { unsafe { hint::unreachable_unchecked() } };
        l.list()
    }

    #[inline(always)]
    pub unsafe fn listf_unchecked(&self) -> &[OrderedFloat<f64>] {
        let Self::Doubles(l) = &self else { unsafe { hint::unreachable_unchecked() } };
        l.list()
    }

    #[inline(always)]
    pub unsafe fn listb_unchecked(&self) -> &[bool] {
        let Self::Booleans(l) = &self else { unsafe { hint::unreachable_unchecked() } };
        l.list()
    }

    #[inline(always)]
    pub unsafe fn listc_unchecked(&self) -> &[u8] {
        let Self::String(l) = &self else { unsafe { hint::unreachable_unchecked() } };
        l.list()
    }

    #[inline(always)]
    pub unsafe fn listx_unchecked(&self) -> &[Boxed] {
        let Self::Boxes(l) = &self else { unsafe { hint::unreachable_unchecked() } };
        l.list()
    }

    #[inline(always)]
    pub fn rank(&self) -> &[usize] {
        let hdr: &Repr = unsafe { std::mem::transmute(self) };
        &hdr.rk
    }

    pub fn dims(&self) -> usize {
        let hdr: &Repr = unsafe { std::mem::transmute(self) };
        hdr.ds
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        let hdr: &Repr = unsafe { std::mem::transmute(self) };
        hdr.e - hdr.s
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline(always)]
    pub fn is_scalar(&self) -> bool {
        self.len() == 1
    }

    // Swaps out rank. It is in place if possible
    // Generic version of `Array::<T>::with_rank`
    #[inline]
    pub fn with_rank(mut self, r: &[usize]) -> Status<List> {
        let count: usize = r.iter().product();
        if count == self.len() {
            let hdr: &mut Repr = unsafe { std::mem::transmute(&mut self) };
            if INLINE_SIZE >= hdr.ds || INLINE_SIZE < r.len() {
                hdr.rk = SmallVec::from_slice(r);
            } else {
                hdr.rk.clear();
                hdr.rk.extend_from_slice(r);
            }
            hdr.ds = hdr.rk.len();
            Ok(self)
        } else if self.is_empty() {
            Ok(self)
        } else {
            with_list!(self, |s| {
                let bucket = s.list().into_iter().copied().cycle();
                unsafe { Array::alloc_iter_untrusted(r, bucket) }
            })
        }
    }

    // NOTE: This is only used once, in `>` monad.
    #[inline(always)]
    pub fn nth(&mut self, i: usize) -> List {
        self.sliced(i, i + 1, &[1])
    }

    // Unranks generic amount of Lists based on some data
    #[inline]
    pub fn unranked(
        arena: &Arena, _original: usize, trailing_rank: &[usize], mut lists: Vec<List>,
    ) -> Status<List> {
        if lists.is_empty() {
            return Ok(List::Integers(Array::empty()));
        } else if lists.len() == 1 {
            let f = lists.remove(0);
            return Ok(f);
        }

        let mut box_it = false;
        let is_empty = lists[0].is_empty();
        let rank = lists[0].rank();
        let t = lists[0].get_type();
        for list in lists.iter().skip(1) {
            if rank != list.rank() || t != list.get_type() {
                box_it = true;
                break;
            }
        }

        if box_it {
            unsafe {
                Array::<Boxed>::try_alloc_iter(
                    trailing_rank,
                    lists.into_iter().map(|n| scalar::boxed(&arena, n)),
                )
                .map(List::Boxes)
            }
        } else if is_empty {
            std::hint::cold_path();
            return Ok(List::Integers(Array::<i64>::empty()));
        } else {
            let mut rank: SmallVec<[usize; INLINE_SIZE]> =
                if eq_rank(rank, &[1]) { smallvec![] } else { rank.into() };
            rank.extend_from_slice(trailing_rank);

            let diff = lists[0].rank().iter().product::<usize>() * lists.len()
                / rank.iter().product::<usize>();
            if diff != 1 {
                rank.push(diff);
            }
            // Same type
            unsafe {
                match t {
                    b'I' => Array::<i64>::alloc_iter(
                        &rank,
                        lists.iter().flat_map(|n| n.listi_unchecked()).copied(),
                    ),
                    b'F' => Array::<OrderedFloat<f64>>::alloc_iter(
                        &rank,
                        lists.iter().flat_map(|n| n.listf_unchecked()).copied(),
                    ),
                    b'B' => Array::<bool>::alloc_iter(
                        &rank,
                        lists.iter().flat_map(|n| n.listb_unchecked()).copied(),
                    ),
                    b'C' => Array::<u8>::alloc_iter(
                        &rank,
                        lists.iter().flat_map(|n| n.listc_unchecked()).copied(),
                    ),
                    b'X' => Array::<Boxed>::alloc_iter(
                        &rank,
                        lists.iter().flat_map(|n| n.listx_unchecked()).copied(),
                    ),
                    _ => hint::unreachable_unchecked(),
                }
            }
        }
    }

    // Assumes lists have already been checked to match
    // Generic version of `Array::<T>::unranked_unchecked`
    #[inline]
    pub unsafe fn unranked_unchecked(trailing_rank: &[usize], lists: Vec<List>) -> Status<List> {
        if lists.is_empty() {
            return Ok(List::Integers(Array::empty()));
        } else if lists.len() == 1 {
            let f = lists[0].clone();
            return Ok(f);
        }

        let rank = lists[0].rank();
        let t = lists[0].get_type();
        let mut rank: SmallVec<[usize; INLINE_SIZE]> =
            if eq_rank(rank, &[1]) { smallvec![] } else { rank.into() };
        rank.extend_from_slice(trailing_rank);

        let diff = lists[0].rank().iter().product::<usize>() * lists.len()
            / rank.iter().product::<usize>();

        if diff == 0 {
            std::hint::cold_path();
            return Ok(List::Integers(Array::empty()));
        }
        if diff != 1 {
            rank.push(diff);
        }

        unsafe {
            match t {
                b'I' => Array::<i64>::alloc_iter(
                    &rank,
                    lists.iter().flat_map(|n| n.listi_unchecked()).copied(),
                ),
                b'F' => Array::<OrderedFloat<f64>>::alloc_iter(
                    &rank,
                    lists.iter().flat_map(|n| n.listf_unchecked()).copied(),
                ),
                b'B' => Array::<bool>::alloc_iter(
                    &rank,
                    lists.iter().flat_map(|n| n.listb_unchecked()).copied(),
                ),
                b'C' => Array::<u8>::alloc_iter(
                    &rank,
                    lists.iter().flat_map(|n| n.listc_unchecked()).copied(),
                ),
                b'X' => Array::<Boxed>::alloc_iter(
                    &rank,
                    lists.iter().flat_map(|n| n.listx_unchecked()).copied(),
                ),
                _ => hint::unreachable_unchecked(),
            }
        }
    }

    // Generic version of `Array::<T>::ranked`
    // SAFETY: Assumes all sizes within the struct are valid in respect to the data
    #[inline]
    #[optimize(speed)]
    pub fn ranked(&self, dims: usize) -> Status<Vec<Self>> {
        if dims == 0 {
            Ok((0..self.len()).into_iter().map(|i| self.sliced(i, i + 1, &[1])).collect())
        } else if dims >= self.dims() {
            Ok(vec![self.clone()])
        } else {
            let rank = self.rank();
            let ct: usize = rank.iter().take(dims).product();
            check!(self.len() % ct == 0);

            let size = self.len() / ct;
            Ok((0..size)
                .into_iter()
                .map(|i| self.sliced(i * ct, i * ct + ct, &rank[..dims]))
                .collect())
        }
    }

    // Generic version of `Array::<T>::sliced`
    #[inline]
    pub(crate) fn sliced(&self, start: usize, end: usize, r: &[usize]) -> Self {
        match self {
            List::Integers(i) => List::Integers(i.sliced(start, end, r)),
            List::Doubles(d) => List::Doubles(d.sliced(start, end, r)),
            List::String(c) => List::String(c.sliced(start, end, r)),
            List::Booleans(b) => List::Booleans(b.sliced(start, end, r)),
            List::Boxes(x) => List::Boxes(x.sliced(start, end, r)),
        }
    }
}

impl<T: Scalar> From<Array<T>> for List {
    #[inline(always)]
    fn from(f: Array<T>) -> Self {
        T::wrap(f)
    }
}

#[cfg(all(feature = "file", unix))]
impl From<std::os::fd::RawFd> for List {
    #[inline(always)]
    fn from(f: std::os::fd::RawFd) -> Self {
        Array::scalar(f as i64)
    }
}

#[cfg(all(feature = "file", unix))]
impl Into<Status<std::os::fd::RawFd>> for &List {
    #[inline(always)]
    fn into(self) -> Status<std::os::fd::RawFd> {
        match self.listi() {
            Ok([f]) => Ok(*f as _),
            _ => err!(Value, "Invalid file descriptor."),
        }
    }
}

#[cfg(all(feature = "file", windows))]
impl From<std::os::windows::io::RawHandle> for List {
    #[inline(always)]
    fn from(f: std::os::windows::io::RawHandle) -> Self {
        Array::scalar(f as usize as i64)
    }
}

#[cfg(all(feature = "file", windows))]
impl Into<Status<std::os::windows::io::RawHandle>> for &List {
    #[inline(always)]
    fn into(self) -> Status<std::os::windows::io::RawHandle> {
        match self.listi() {
            Ok([f]) => {
                let p = *f as usize as _;
                if p.is_null() || p as isize == -1 {
                    err!(Value, "Invalid handle value.")
                } else {
                    Ok(p)
                }
            }
            _ => err!(Value, "Invalid handle type."),
        }
    }
}

#[derive(Debug)]
#[repr(C)]
pub struct Array<T: Scalar> {
    pub(crate) ds: usize,
    pub(crate) rk: SmallVec<[usize; INLINE_SIZE]>,
    pub(crate) dt: Scalars<T>,
}

// Thanks `smallvec`, very nice.
impl<T: Scalar> Clone for Array<T> {
    #[inline]
    fn clone(&self) -> Self {
        Self { ds: self.ds, rk: SmallVec::from_slice(&self.rk), dt: self.dt.clone() }
    }
}

impl<T: Scalar> Array<T> {
    #[inline(always)]
    pub fn new(dt: impl Into<Scalars<T>>, ds: usize, rk: SmallVec<[usize; INLINE_SIZE]>) -> Self {
        Self { dt: dt.into(), ds, rk }
    }

    #[inline]
    pub fn empty() -> Self {
        Self { dt: Default::default(), ds: 0, rk: smallvec![] }
    }

    // NOTE: These probably shouldn't wrap Array<T> automatically, but oh well
    #[inline]
    pub fn new_1d(data: Rc<[T]>) -> List {
        let size = data.len();
        T::wrap(Self { dt: data.into(), ds: 1, rk: smallvec![size] })
    }

    #[inline]
    pub fn mat(data: Vec<T>, ds: usize, rk: SmallVec<[usize; INLINE_SIZE]>) -> List {
        T::wrap(Self { dt: data.into(), ds, rk })
    }

    #[inline]
    pub fn get_fill() -> Status<T> {
        T::get_fill()
    }

    #[inline]
    pub fn mat_ref(data: &[T], ds: usize, rk: &[usize]) -> List {
        T::wrap(Self { dt: data.into(), ds, rk: rk.into() })
    }

    #[inline]
    pub fn scalar(data: T) -> List {
        T::wrap(Self { dt: data.into(), ds: 1, rk: smallvec![1] })
    }

    #[inline(always)]
    pub fn get_type(&self) -> u8 {
        T::get_type()
    }

    #[inline(always)]
    pub fn list(&self) -> &[T] {
        self.dt.list()
    }

    #[inline(always)]
    pub fn take_list(self) -> Scalars<T> {
        self.dt
    }

    #[inline(always)]
    pub fn list_mut(&mut self) -> &mut [T] {
        self.dt.list_mut()
    }

    #[inline(always)]
    pub fn dims(&self) -> usize {
        check!(self.rk.len() == self.ds);
        self.ds
    }

    #[inline(always)]
    pub fn rank(&self) -> &[usize] {
        &self.rk
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.dt.len()
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline(always)]
    pub fn is_scalar(&self) -> bool {
        self.len() == 1
    }

    #[inline(always)]
    pub fn as_scalar(&self) -> Status<T> {
        match self.list() {
            [x] => Ok(*x),
            _ => err!(Value, "expected scalar"),
        }
    }

    // Swaps out rank. It is in place if possible
    #[inline]
    pub fn with_rank(mut self, r: &[usize]) -> Status<List> {
        let count: usize = r.iter().product();
        if count == self.len() {
            if INLINE_SIZE >= self.dims() || INLINE_SIZE < r.len() {
                self.rk = SmallVec::from_slice(r);
            } else {
                self.rk.clear();
                self.rk.extend_from_slice(r);
            }
            self.ds = self.rk.len();
            Ok(T::wrap(self))
        } else if self.is_empty() {
            Ok(T::wrap(self))
        } else {
            let bucket = self.list().into_iter().copied().cycle();
            unsafe { Self::alloc_iter_untrusted(r, bucket) }
        }
    }

    #[inline(always)]
    pub(crate) fn sliced(&self, start: usize, end: usize, r: &[usize]) -> Self {
        check!(start <= end);
        check!(end <= self.len());
        Self { dt: self.dt.sliced(start, end), ds: r.len(), rk: SmallVec::from_slice(r) }
    }

    #[inline(always)]
    pub(crate) unsafe fn try_alloc_iter<U>(r: &[usize], bucket: U) -> Status<Self>
    where
        U: Iterator<Item = Status<T>>,
    {
        let count: usize = r.iter().product();
        let dims = r.len();
        if dims == 0 {
            return Ok(Array::empty());
        }
        let rank = SmallVec::from_slice(r);
        Ok(unsafe { Self::new(Scalars::try_from_iter(bucket, count)?, dims, rank) })
    }

    // SAFETY: Assumes called has provided valid sizes. Assumes `Iterator` does NOT implement
    // `TrustedLen`
    #[inline(always)]
    pub(crate) unsafe fn alloc_iter_untrusted<U>(r: &[usize], bucket: U) -> Status<List>
    where
        U: Iterator<Item = T>,
    {
        let count: usize = r.iter().product();
        let dims = r.len();
        if dims == 0 {
            return Ok(T::wrap(Self::empty()));
        }
        let rank = SmallVec::from_slice(r);
        Ok(T::wrap(unsafe { Self::new(Scalars::from_iter_untrusted(bucket, count), dims, rank) }))
    }

    // SAFETY: Assumes called has provided valid sizes. Assumes `Iterator` does NOT implement
    // `TrustedLen`
    #[inline(always)]
    pub(crate) unsafe fn try_alloc_iter_untrusted<U>(r: &[usize], bucket: U) -> Status<List>
    where
        U: Iterator<Item = Status<T>>,
    {
        let count: usize = r.iter().product();
        let dims = r.len();
        if dims == 0 {
            return Ok(T::wrap(Self::empty()));
        }
        let rank = SmallVec::from_slice(r);
        Ok(T::wrap(unsafe {
            Self::new(Scalars::try_from_iter_untrusted(bucket, count)?, dims, rank)
        }))
    }

    // SAFETY: Assumes called has provided valid sizes
    #[inline(always)]
    pub(crate) unsafe fn alloc_iter<U>(r: &[usize], bucket: U) -> Status<List>
    where
        U: Iterator<Item = T>,
    {
        unsafe { Ok(T::wrap(Self::alloc_iter_inner(r, bucket))) }
    }

    // SAFETY: See above
    #[inline(always)]
    pub(crate) unsafe fn alloc_iter_inner<U>(r: &[usize], bucket: U) -> Array<T>
    where
        U: Iterator<Item = T>,
    {
        let count: usize = r.iter().product();
        let dims = r.len();
        if dims == 0 {
            return Self::empty();
        }
        let rank = SmallVec::from_slice(r);
        unsafe { Self::new(Scalars::from_iter(bucket, count), dims, rank) }
    }

    // SAFETY: Assumes all sizes within the struct are valid in respect to the data
    #[inline]
    #[optimize(speed)]
    pub fn ranked(&self, dims: usize) -> Status<Vec<Self>> {
        if dims == 0 {
            Ok((0..self.len()).into_iter().map(|i| self.sliced(i, i + 1, &[1])).collect())
        } else if dims >= self.dims() {
            Ok(vec![self.clone()])
        } else {
            let rank = self.rank();
            let ct: usize = rank.iter().take(dims).product();
            check!(self.len() % ct == 0);

            let size = self.len() / ct;
            Ok((0..size)
                .into_iter()
                .map(|i| self.sliced(i * ct, i * ct + ct, &rank[..dims]))
                .collect())
        }
    }

    // Assumes lists have already been checked to match
    #[inline]
    pub fn unranked_unchecked(trailing_rank: &[usize], lists: Vec<Array<T>>) -> Status<List> {
        if lists.is_empty() {
            return Ok(T::wrap(Array::empty()));
        } else if lists.len() == 1 {
            let f = lists[0].clone();
            return Ok(T::wrap(f));
        }

        let rank = lists[0].rank();
        let mut rank: SmallVec<[usize; INLINE_SIZE]> =
            if eq_rank(rank, &[1]) { smallvec![] } else { rank.into() };
        rank.extend_from_slice(trailing_rank);

        let diff = lists[0].rank().iter().product::<usize>() * lists.len()
            / rank.iter().product::<usize>();
        if diff == 0 {
            std::hint::cold_path();
            return Ok(T::wrap(Array::empty()));
        }
        if diff != 1 {
            rank.push(diff);
        }
        unsafe { Self::alloc_iter(&rank, lists.iter().flat_map(|n| n.list()).copied()) }
    }

    #[inline]
    #[optimize(speed)]
    pub(crate) fn zip_apply(&mut self, b: &[T], op: impl Fn(&T, &T) -> T) {
        check!(self.dt.e <= self.dt.v.len(), "Slice end out of bounds.");
        check!(self.dt.e >= self.dt.s, "Slice start greater than end.");
        match Rc::get_mut(&mut self.dt.v) {
            Some(buf) => {
                for (l, r) in (&mut buf[self.dt.s..self.dt.e]).iter_mut().zip(b) {
                    *l = op(l, r);
                }
            }
            None => {
                self.dt = Scalars {
                    v: self.list().iter().zip(b).map(|(l, r)| op(l, r)).collect(),
                    e: self.dt.e - self.dt.s,
                    s: 0,
                };
            }
        }
    }

    #[inline]
    #[optimize(speed)]
    pub(crate) fn zip_apply_scalar(&mut self, b: &T, op: impl Fn(&T, &T) -> T) {
        check!(self.dt.e <= self.dt.v.len(), "Slice end out of bounds.");
        check!(self.dt.e >= self.dt.s, "Slice start greater than end.");
        match Rc::get_mut(&mut self.dt.v) {
            Some(buf) => {
                for l in (&mut buf[self.dt.s..self.dt.e]).iter_mut() {
                    *l = op(l, b);
                }
            }
            None => {
                self.dt = Scalars {
                    v: self.list().iter().map(|l| op(l, b)).collect(),
                    e: self.dt.e - self.dt.s,
                    s: 0,
                };
            }
        }
    }
}

impl Array<u8> {
    #[inline]
    pub fn as_str<'a>(&'a self) -> Status<Cow<'a, str>> {
        if self.dims() != 1 {
            std::hint::cold_path();
            return err!(Value, "Expected 1 dimensional string.");
        }

        match str::from_utf8(self.list()) {
            Ok(ok) => Ok(Cow::Borrowed(ok)),
            _ => err!(Value, "Invalid UTF-8 string."),
        }
    }
}

impl Array<i64> {
    #[inline]
    pub fn as_str<'a>(&'a self) -> Status<Cow<'a, str>> {
        match self
            .list()
            .iter()
            .map(|&i| (0 <= i && i <= u32::MAX as i64).then(|| char::from_u32(i as u32)).flatten())
            .collect::<Option<String>>()
        {
            Some(s) => {
                if self.dims() != 1 {
                    std::hint::cold_path();
                    err!(Value, "Expected 1 dimensional string.")
                } else {
                    Ok(Cow::Owned(s))
                }
            }
            _ => err!(Value, "Invalid unicode graphemes."),
        }
    }
}

macro_rules! impl_zip_cycle {
    ($($t:ty),+) => {
        $(impl Array<$t> {
            // Assumes self is longer
            #[inline]
            #[optimize(speed)]
            pub(crate) fn zip_apply_cycle(&mut self, b: &[$t], op: impl Fn(&$t, &$t) -> $t) {
                const BYTES: usize = match <$t>::TYPE {
                    b'B' | b'C' => 1,
                    _ => 8,
                };
                const LANES: usize = const { 4 * $crate::build::SIMD_SIZE / 8 / BYTES };
                check!(self.dt.e <= self.dt.v.len(), "Slice end out of bounds.");
                check!(self.dt.e >= self.dt.s, "Slice start greater than end.");
                match Rc::get_mut(&mut self.dt.v) {
                    Some(buf) => {
                        scalar_op_cycle!(LANES, &mut buf[self.dt.s..self.dt.e], b, l, r, { op(l, r) });
                    }
                    None => {
                        let period = b.len();
                        if period >= LANES {
                            self.dt.v = build_rc(self.len(), |v| {
                                for block in self.list().chunks_exact(period) {
                                    v.extend_iter(block.iter().zip(b).map(|(l, r)| op(l, r)));
                                }
                                Ok(())
                            }).unwrap();
                        } else {
                            self.dt.v = build_rc(self.len(), |v| {
                                let buf: [_; 2 * LANES] = ::std::array::from_fn(|i| b[i % period]);
                                let step = LANES % period;
                                let mut off = 0;
                                let mut values = self.list().chunks_exact(LANES);
                                for ls in &mut values {
                                    let rs = &buf[off..off + LANES];
                                    for i in 0..LANES {
                                        v.push(op(&ls[i], &rs[i]));
                                    }
                                    off += step;
                                    if off >= period {
                                        off -= period;
                                    }
                                }
                                v.extend_iter(values.remainder().iter().zip(&buf[off..]).map(|(l, r)| op(l, r)));
                                Ok(())
                            }).unwrap();
                        }
                        self.dt.e = self.dt.e - self.dt.s;
                        self.dt.s = 0;
                    }
                }
            }
        })+
    }
}

impl_zip_cycle![i64, OrderedFloat<f64>, u8, bool];

#[inline]
fn eq_rank(a: &[usize], b: &[usize]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).all(|(l, r)| l == r)
}

// SAFETY: Determined by called
fn push_and_get<'a, T>(v: &mut Vec<T>, s: T) -> &'a str
where
    T: AsRef<str>,
{
    v.push(s);
    let r: &str = v.last().unwrap().as_ref();
    unsafe { &*(r as *const str) }
}

#[inline(always)]
fn vmask(y: usize, my: usize) -> u8 {
    (y != 0) as u8 | ((y + 1 != my) as u8) << 2
}

#[inline(always)]
fn hmask(x: usize, mx: usize) -> u8 {
    ((x + 1 != mx) as u8) << 1 | ((x != 0) as u8) << 3
}

impl Display for Array<Boxed> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_scalar() {
            write!(f, "{}", self.list()[0])?;
        } else if self.is_empty() {
            hint::cold_path();
            return Ok(());
        } else if self.dims() < 3 {
            let mut formatted = Vec::with_capacity(self.len());
            let mut strings: Vec<Vec<&str>> = Vec::with_capacity(self.len());

            let cols = self.rank()[0];
            check!(self.len() % cols == 0);
            let rows = self.len() / cols;

            let mut xs = vec![0; cols];
            for (i, b) in self.list().iter().enumerate() {
                // SAFETY: See `<Boxed as Display>::fmt`
                if b.is_null() {
                    err!(MemoryFault, "Lost Box"; !);
                }
                // SAFETY: formatted is not dropped until strings
                let fm;
                fm = push_and_get(&mut formatted, format!("{}", b.unbox()));
                // Oh rust strs, how you fuck with me
                xs[i % cols] = usize::max(
                    xs[i % cols],
                    fm.lines().map(|l| l.chars().count()).max().unwrap_or(0),
                );
                strings.push(fm.trim_end_matches('\n').lines().collect());
            }
            let mut ys = Vec::with_capacity(rows);
            for line in strings.chunks_exact(cols) {
                let mut y = 1;
                for bx in line {
                    y = usize::max(y, bx.len());
                }
                ys.push(y);
            }

            // Collect to list of words, each list of lines
            // Converto to list of constructed lines
            // Write to formatter
            let mut v = 0;
            let mut m = 0;
            let strings = (0..)
                .zip(strings.into_iter())
                .map(|(i, elements)| {
                    // i % cols == col
                    // i / cols == row
                    if i % cols == 0 {
                        v = vmask(i / cols, rows);
                    }
                    m = v | hmask(i % cols, cols);
                    Ok((
                        m,
                        display_boxed_lines(elements, Some(xs[i % cols]), Some(ys[i / cols]), m)?,
                    ))
                })
                .collect::<Result<Vec<(u8, Vec<String>)>, fmt::Error>>()?;
            let x_sum: usize = xs.iter().sum();
            for row in 0..rows {
                let mut line = String::with_capacity(((x_sum + 4) * cols + 1) * (ys[row] + 2));
                for j in usize::from(row != 0)..ys[row] + 2 {
                    for i in 0..cols {
                        let string = &strings[row * cols + i];
                        let l = &string.1[j];
                        let off = l.chars().next().unwrap().len_utf8();
                        line.push_str(&l[usize::from(i != 0) * off..]);
                    }
                    if row + 1 != rows || j != ys[row] + 1 {
                        line.push('\n');
                    }
                }
                write!(f, "{line}")?;
            }
        } else {
            let dims = self.dims();
            let ranked = self.ranked(dims - 1).expect("Couldn't disp. list");
            for i in 0..ranked.len() {
                write!(f, "{}", ranked[i])?;
                if i + 1 != ranked.len() {
                    write!(f, "{}", "\n".repeat(dims - 1))?;
                }
            }
        }

        Ok(())
    }
}

macro_rules! impl_display_inner {
    ([u8], $self:ident, $cols:ident, $formatted:ident, $x:ident, $strings:ident) => {
        for bytes in $self.list().chunks_exact($cols) {
            let fm = push_and_get(&mut $formatted, ::std::str::from_utf8(bytes).unwrap());
            $x = usize::max($x, fm.chars().count());
            $strings.push(vec![fm]);
        }
        $cols = 1;
    };

    ([$($t:tt)*], $self:ident, $cols:ident, $formatted:ident, $x:ident, $strings:ident) => {
        for num in $self.list().iter() {
            let fm = push_and_get(&mut $formatted, num.fmt_lead());
            $x = usize::max($x, fm.chars().count());
            $strings.push(vec![fm]);
        }
    };

    ([u8], $self:ident) => {
        $self.list()[0] as char
    };

    ([$($t:tt)*], $self:ident) => {
        $self.list()[0].fmt_lead()
    };
}

macro_rules! impl_display {
    ($([$($t:tt)*]),*) => {$(
        impl Display for Array<$($t)*> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                if self.is_scalar() {
                    write!(f, "{}", impl_display_inner!([$($t)*], self))?;
                } else if self.is_empty() {
                    hint::cold_path();
                    return Ok(());
                } else if self.dims() < 3 {
                    let mut formatted = Vec::with_capacity(self.len());
                    let mut strings: Vec<Vec<&str>> = Vec::with_capacity(self.len());

                    let mut x = 0;
                    let mut y = 1;
                    #[allow(unused_mut)]
                    let mut cols = self.rank()[0];
                    check!(self.len() % cols == 0);
                    let rows = self.len() / cols;

                    impl_display_inner!([$($t)*], self, cols, formatted, x, strings);

                    for ys in strings.iter() {
                        y = usize::max(y, ys.len());
                    }
                    // Currently we have a list of scalar values
                    // x and y are the max size of those scalars.
                    for row in 0..rows {
                        for col in 0..cols {
                            let word = &strings[row * cols + col];
                            check!(word.len() == 1, "Internal error in formatting");
                            let word = word[0];
                            if self.dims() == 1 {
                                write!(f, "{}", word)?;
                            } else {
                                write!(f, "{}{}", " ".repeat(x - word.chars().count()), word)?;
                            }
                            if col + 1 != cols {
                                write!(f, " ")?;
                            }
                        }
                        if row + 1 != rows {
                            write!(f, "\n")?;
                        }
                    }
                } else {
                    let dims = self.dims();
                    let ranked = self.ranked(dims - 1).expect("Couldn't disp. list");
                    for i in 0..ranked.len() {
                        write!(f, "{}", ranked[i])?;
                        if i + 1 != ranked.len() {
                            write!(f, "{}", "\n".repeat(dims - 1))?;
                        }
                    }
                }

                Ok(())
            }
        }
    )*};
}

impl_display!([i64], [OrderedFloat<f64>], [bool], [u8]);

impl Display for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        with_list!(self, |v| write!(f, "{v}"))
    }
}

#[derive(Clone, Debug, Default)]
#[repr(C)]
pub struct Scalars<T: Scalar> {
    pub(crate) s: usize,
    pub(crate) e: usize,
    pub(crate) v: Rc<[T]>,
}

impl<T: Scalar> Scalars<T> {
    #[inline(always)]
    pub(crate) fn list(&self) -> &[T] {
        // SAFETY: Creator must guarantee boundaries
        check!(self.e <= self.v.len(), "Slice end out of bounds.");
        check!(self.e >= self.s, "Slice start greater than end.");
        &self.v[self.s..self.e]
    }

    #[inline(always)]
    pub(crate) fn list_mut(&mut self) -> &mut [T] {
        check!(self.e <= self.v.len(), "Slice end out of bounds.");
        check!(self.e >= self.s, "Slice start greater than end.");
        if Rc::get_mut(&mut self.v).is_none() {
            self.v = self.v[self.s..self.e].iter().copied().collect();
            self.e -= self.s;
            self.s = 0;
        }

        let all = Rc::get_mut(&mut self.v).unwrap();
        &mut all[self.s..self.e]
    }

    #[inline(always)]
    pub(crate) fn len(&self) -> usize {
        check!(self.e >= self.s, "Slice start greater than end.");
        self.e - self.s
    }

    #[inline(always)]
    pub(crate) fn sliced(&self, start: usize, end: usize) -> Self {
        Self { v: self.v.clone(), s: self.s + start, e: self.s + end }
    }

    #[inline(always)]
    pub(crate) unsafe fn from_iter_untrusted<U>(it: U, end: usize) -> Scalars<T>
    where
        U: Iterator<Item = T>,
    {
        let mut rc = Rc::new_uninit_slice(end);

        let slots = Rc::get_mut(&mut rc).unwrap();
        for (slot, v) in slots.iter_mut().zip(it.take(end)) {
            slot.write(v);
        }
        Self { v: unsafe { rc.assume_init() }, s: 0, e: end }
    }

    #[inline(always)]
    pub(crate) unsafe fn try_from_iter_untrusted<U>(it: U, end: usize) -> Status<Scalars<T>>
    where
        U: Iterator<Item = Status<T>>,
    {
        let mut rc = Rc::new_uninit_slice(end);

        let slots = Rc::get_mut(&mut rc).unwrap();
        for (slot, v) in slots.iter_mut().zip(it.take(end)) {
            slot.write(v?);
        }
        Ok(Self { v: unsafe { rc.assume_init() }, s: 0, e: end })
    }

    #[inline(always)]
    pub(crate) unsafe fn from_iter<U>(it: U, end: usize) -> Scalars<T>
    where
        U: Iterator<Item = T>,
    {
        Self { v: it.take(end).collect(), s: 0, e: end }
    }

    #[inline(always)]
    pub(crate) unsafe fn try_from_iter<U>(it: U, end: usize) -> Status<Scalars<T>>
    where
        U: Iterator<Item = Status<T>>,
    {
        Ok(Self { v: it.take(end).collect::<Status<_>>()?, s: 0, e: end })
    }
}

impl<T: Scalar> From<Vec<T>> for Scalars<T> {
    #[inline(always)]
    fn from(e: Vec<T>) -> Self {
        let size = e.len();
        Self { v: e.into(), s: 0, e: size }
    }
}

impl<T: Scalar> From<Rc<[T]>> for Scalars<T> {
    #[inline(always)]
    fn from(e: Rc<[T]>) -> Self {
        let size = e.len();
        Self { v: e, s: 0, e: size }
    }
}

impl<T: Scalar> From<T> for Scalars<T> {
    #[inline(always)]
    fn from(s: T) -> Self {
        Self { v: Rc::new([s]), s: 0, e: 1 }
    }
}

impl<T: Scalar> From<&[T]> for Scalars<T> {
    #[inline(always)]
    fn from(s: &[T]) -> Self {
        let size = s.len();
        Self { v: s.into(), s: 0, e: size }
    }
}

macro_rules! lstr {
    ($val:expr) => {
        $crate::types::Type::List($crate::types::list::List::string($val))
    };
}

pub(crate) use lstr;

// just in case
#[test]
fn is_it_fucked() {
    use std::mem::{align_of, offset_of, size_of};
    let base = 8; // offset after tag
    assert_eq!(align_of::<Array<u8>>(), 8);
    assert_eq!(offset_of!(Repr, ds), base + offset_of!(Array<u8>, ds));
    assert_eq!(offset_of!(Repr, rk), base + offset_of!(Array<u8>, rk));
    assert_eq!(offset_of!(Repr, s), base + offset_of!(Array<u8>, dt) + offset_of!(Scalars<u8>, s));
    assert_eq!(offset_of!(Repr, e), base + offset_of!(Array<u8>, dt) + offset_of!(Scalars<u8>, e));
    assert!(size_of::<Repr>() <= size_of::<List>());
}

#[test]
fn list_rs_size() {
    use std::mem::size_of;
    println!("size_of List  == {}", size_of::<List>());
    println!("size_of Array == {}", size_of::<Array<u8>>());
}
