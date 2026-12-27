pub mod internal;

use std::alloc::{Layout, alloc};
use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::ManuallyDrop;

use crate::function::Function;
use crate::types::Type as LeadType;
use crate::types::list::{Array, List};
use crate::types::map::Map;
use crate::types::scalar::{self, Boxed, Scalar};
use crate::utils::Arena;
use crate::utils::error::{Status, err};
use crate::utils::list::with_list;

use libffi::middle::*;
use ordered_float::OrderedFloat;
use smallvec::SmallVec;

#[allow(non_camel_case_types)]
#[allow(dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum ExternTypes {
    C_INT8,
    C_INT16,
    C_INT32,
    C_INT64,
    C_UINT8,
    C_UINT16,
    C_UINT32,
    C_UINT64,
    C_FLOAT,
    C_DOUBLE,
    C_BOOL,
    C_CHAR,
    C_STR,
    C_VOID,
}

// TODO: Rest
pub(crate) enum OwnedArg {
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    F32(f32),
    F64(f64),
    Bool(bool),
    Char(u8),
    #[allow(dead_code)]
    Str(CString, *const u8),
    Void,
}

#[link(name = "c")]
unsafe extern "C" {
    pub(crate) unsafe fn malloc(size: usize) -> *mut std::ffi::c_void;
    pub(crate) unsafe fn free(ptr: *mut std::ffi::c_void);
}

macro_rules! scalar_as {
    ($name:ident, $method:ident, $out:ty) => {
        fn $name(l: &List) -> Status<$out> {
            match l {
                List::Integers(a) => a.as_scalar()?.$method(),
                List::Doubles(a) => a.as_scalar()?.$method(),
                List::Booleans(a) => a.as_scalar()?.$method(),
                List::String(a) => a.as_scalar()?.$method(),
                List::Boxes(_) => err!(Box),
            }
        }
    };
}
scalar_as!(as_i64, to_num, i64);
scalar_as!(as_f64, to_float, OrderedFloat<f64>);
scalar_as!(as_bool, to_bool, bool);
scalar_as!(as_char, to_char, u8);

#[allow(unused_macros)]
macro_rules! get_scalar {
    ($t:ty, $v:expr) => {{ $t::try_from($v).map_err(|_| Error::Value) }};
}

impl ExternTypes {
    #[inline]
    pub(crate) fn get_type(&self) -> Type {
        use ExternTypes::*;
        match self {
            C_INT8 => Type::i8(),
            C_INT16 => Type::i16(),
            C_INT32 => Type::i32(),
            C_INT64 => Type::i64(),
            C_UINT8 => Type::u8(),
            C_UINT16 => Type::u16(),
            C_UINT32 => Type::u32(),
            C_UINT64 => Type::u64(),
            C_FLOAT => Type::f32(),
            C_DOUBLE => Type::f64(),
            C_BOOL => Type::u8(),
            C_CHAR => Type::i8(),
            C_STR => Type::pointer(),
            C_VOID => Type::void(),
        }
    }

    #[inline]
    pub(crate) fn get_size(&self) -> usize {
        use ExternTypes::*;
        match self {
            C_INT8 => 1,
            C_INT16 => 2,
            C_INT32 => 4,
            C_INT64 => 8,
            C_UINT8 => 1,
            C_UINT16 => 2,
            C_UINT32 => 4,
            C_UINT64 => 8,
            C_FLOAT => 4,
            C_DOUBLE => 8,
            C_BOOL => 1,
            C_CHAR => 1,
            C_STR => std::mem::size_of::<*const c_void>(),
            C_VOID => 0,
        }
    }

    // Based on uiua's implementation
    #[inline]
    fn from_string(a: &Array<u8>) -> Status<ExternTypes> {
        let s = str::from_utf8(a.list())?;
        let input = s.trim();

        if let Some(ptr) = input.strip_suffix('*') {
            if ptr == "char" {
                return Ok(Self::C_STR);
            }

            return err!(Internal, "TODO: Support pointers");
        }

        let (sign, input) = match input.strip_prefix("unsigned").or_else(|| input.strip_prefix("u"))
        {
            Some(scalar) => (false, scalar),
            None => (true, input),
        };

        if let Some(ty) = match input {
            "void" => Some(Self::C_VOID),
            "char" => Some(Self::C_CHAR),
            "bool" => Some(Self::C_BOOL),
            "short" | "int16_t" => Some(if sign { Self::C_INT16 } else { Self::C_UINT16 }),
            "int" | "int32_t" => Some(if sign { Self::C_INT32 } else { Self::C_UINT32 }),
            "long" | "int64_t" => Some(if sign { Self::C_INT64 } else { Self::C_UINT64 }),
            "float" => Some(Self::C_FLOAT),
            "double" => Some(Self::C_DOUBLE),
            _ => None,
        } {
            return Ok(ty);
        }

        err!(Syntax, format!("Unrecognized FFI type {s:?}"))
    }

    #[inline]
    pub(crate) fn from_strings(a: Vec<Boxed>) -> Status<Vec<ExternTypes>> {
        a.iter()
            .map(|x| {
                if x.0.is_null() {
                    return err!(MemoryFault, "Null box ptr");
                }

                ExternTypes::from_string(x.unbox().as_list()?.as_arrayc()?)
            })
            .collect()
    }

    #[inline]
    fn parse_type(&self, t: &LeadType) -> Status<OwnedArg> {
        use ExternTypes::*;
        let l = t.as_list()?;
        match self {
            C_INT8 => Ok(OwnedArg::I8(as_i64(l)?.try_into()?)),
            C_INT16 => Ok(OwnedArg::I16(as_i64(l)?.try_into()?)),
            C_INT32 => Ok(OwnedArg::I32(as_i64(l)?.try_into()?)),
            C_INT64 => as_i64(l).map(OwnedArg::I64),
            C_UINT8 => Ok(OwnedArg::U8(as_i64(l)?.try_into()?)),
            C_UINT16 => Ok(OwnedArg::U16(as_i64(l)?.try_into()?)),
            C_UINT32 => Ok(OwnedArg::U32(as_i64(l)?.try_into()?)),
            C_UINT64 => Ok(OwnedArg::U64(as_i64(l)?.try_into()?)),
            C_FLOAT => Ok(OwnedArg::F32(as_f64(l)?.into_inner() as f32)),
            C_DOUBLE => as_f64(l).map(|f| OwnedArg::F64(f.into_inner())),
            C_BOOL => as_bool(l).map(OwnedArg::Bool),
            C_CHAR => as_char(l).map(OwnedArg::Char),
            C_STR => {
                let string = CString::new(l.listc()?).unwrap();
                let ptr = string.as_ptr();
                Ok(OwnedArg::Str(string, ptr as *const u8))
            }
            _ => err!(Internal, "TODO: Other FFI types"),
        }
    }

    #[inline]
    /// Takes Boxed list
    pub(crate) fn parse_types(types: &[ExternTypes], boxes: &[Boxed]) -> Status<Vec<OwnedArg>> {
        if boxes.len() != types.len() {
            std::hint::cold_path();
            let fmt = format!("expected external types ({types:?}) do not match arguments: {boxes:?}.");
            return err!(Domain, fmt);
        }

        types
            .iter()
            .zip(boxes)
            .map(|(ty, x)| {
                if x.0.is_null() {
                    return err!(MemoryFault, "Null box ptr");
                }

                ty.parse_type(x.unbox())
            })
            .collect()
    }
}

impl OwnedArg {
    #[inline]
    pub(crate) fn as_arg(&self) -> Arg<'_> {
        use OwnedArg::*;
        #[allow(unreachable_patterns)]
        match self {
            I8(i) => arg(i),
            I16(i) => arg(i),
            I32(i) => arg(i),
            I64(i) => arg(i),
            U8(u) => arg(u),
            U16(u) => arg(u),
            U32(u) => arg(u),
            U64(u) => arg(u),
            F32(f) => arg(f),
            F64(f) => arg(f),
            Bool(b) => arg(b),
            Char(c) => arg(c),
            Str(_, p) => arg(p),
            Void => panic!("Unexpected void."),
            _ => todo!(),
        }
    }

    // unraw already deals with most of these
    #[inline]
    pub(crate) fn into_inner(self) -> LeadType {
        use OwnedArg::*;
        #[allow(unreachable_patterns)]
        match self {
            /*I8(i) => Array::scalar(i as i64),
            I16(i) => Array::scalar(i as i64),
            I32(i) => Array::scalar(i as i64),*/
            I64(i) => LeadType::List(Array::scalar(i)),
            /*U8(u) => Array::scalar(u as i64),
            U16(u) => Array::scalar(u as i64),
            U32(u) => Array::scalar(u as i64),
            U64(u) => Array::scalar(u as i64),
            F32(f) => Array::scalar(OrderedFloat(f as f64)),*/
            F64(f) => LeadType::List(Array::scalar(OrderedFloat(f))),
            Bool(b) => LeadType::List(Array::scalar(b)),
            Char(c) => LeadType::List(Array::scalar(c)),
            Str(_, p) => LeadType::List(List::string(unsafe {
                str::from_utf8_unchecked(CStr::from_ptr(p as *const c_char).to_bytes())
            })),
            Void => LeadType::List(List::empty()),
            _ => todo!(),
        }
    }
}

#[repr(C)]
pub struct Window {
    // tag
    pub t: u8,
    // list
    pub i: *mut u8,
    // count
    pub c: usize,
    // dimensions
    pub d: usize,
    // rank
    pub r: *mut usize,
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum ScalarType {
    Number = b'I',
    Float = b'F',
    Boolean = b'B',
    Char = b'C',
    Box = b'X',
}

#[repr(C)]
union TypeInner {
    f: ManuallyDrop<Function>,
    l: ManuallyDrop<List>,
    m: ManuallyDrop<Map>,
}

#[repr(C)]
struct ReprType {
    tag: u8,
    t: TypeInner,
}

impl Window {
    #[inline]
    pub fn create(a: &List) -> Status<Window> {
        let ptr: *mut u8;
        with_list!(a, |a| unsafe {
            if a.get_type() != b'X' {
                let size = std::mem::size_of_val(&a.list()[0]);
                let dst = malloc(a.len() * size) as *mut u8;
                std::ptr::copy_nonoverlapping(a.list().as_ptr() as *const u8, dst, a.len() * size);
                ptr = dst;
            } else {
                const SIZE: usize = std::mem::size_of::<Boxed>();
                let dst = malloc(SIZE * a.len()) as *mut u8;
                for (i, b) in a.list().iter().enumerate() {
                    // unwrap boxed value
                    let t: &LeadType = b.unbox();
                    let r: &ReprType = std::mem::transmute(t);
                    if r.tag != 2 {
                        return err!(Domain, "'[]link' function can only be passed lists.");
                    }
                    let l = &r.t.l;

                    let bx = alloc(Layout::new::<Window>());
                    *(bx as *mut Window) = Window::create(l)?;
                    std::ptr::copy_nonoverlapping(bx as *const u8, dst.add(i * SIZE), SIZE);
                }

                ptr = dst;
            }
        });

        Ok(Window {
            t: unsafe { std::mem::transmute(a.get_type()) },
            i: ptr,
            c: a.len(),
            d: a.dims(),
            r: a.rank().as_ptr() as *mut usize,
        })
    }

    #[inline]
    pub fn list(&self, a: &Arena) -> Status<List> {
        let t = unsafe { std::mem::transmute(self.t) };
        match t {
            ScalarType::Number => unsafe {
                let ptr = self.i as *mut i64;
                let rank =
                    (0..self.d).map(|i| self.r.add(i).read()).collect::<SmallVec<[usize; 2]>>();
                Array::alloc_iter(&rank, (0..self.c).map(|i| ptr.add(i).read()))
            },
            ScalarType::Float => unsafe {
                let ptr = self.i as *mut OrderedFloat<f64>;
                let rank =
                    (0..self.d).map(|i| self.r.add(i).read()).collect::<SmallVec<[usize; 2]>>();
                Array::alloc_iter(&rank, (0..self.c).map(|i| ptr.add(i).read()))
            },
            ScalarType::Boolean => unsafe {
                let ptr = self.i as *mut bool;
                let rank =
                    (0..self.d).map(|i| self.r.add(i).read()).collect::<SmallVec<[usize; 2]>>();
                Array::alloc_iter(&rank, (0..self.c).map(|i| ptr.add(i).read()))
            },
            ScalarType::Char => unsafe {
                let ptr = self.i as *mut u8;
                let rank =
                    (0..self.d).map(|i| self.r.add(i).read()).collect::<SmallVec<[usize; 2]>>();
                Array::alloc_iter(&rank, (0..self.c).map(|i| ptr.add(i).read()))
            },
            ScalarType::Box => unsafe {
                let ptr = self.i as *mut *mut Window;
                let rank =
                    (0..self.d).map(|i| self.r.add(i).read()).collect::<SmallVec<[usize; 2]>>();
                Array::try_alloc_iter(
                    &rank,
                    (0..self.c).map(|i| {
                        let window = ptr.add(i).read().read();
                        scalar::boxed(a, window.list(a)?)
                    }),
                )
                .map(List::Boxes)
            },
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            free(self.i as *mut _);
        }
    }
}
