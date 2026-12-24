pub mod list;
pub mod map;
pub mod scalar;

use std::fmt::{self, Display};
use std::hint;

use crate::function::Function;
use crate::utils::error::{Status, err};

use list::{Array, List};
use map::Map;
use scalar::Scalar;

#[derive(Clone, Debug, Default)]
#[repr(C, u8)]
pub enum Type {
    // Technically not guaranteed, but `Option<Type>` will often optimize away the size increase.
    // Technically it doesn't *need* to start at `1`, but I do it anyways.
    Function(Function) = 1,
    List(List) = 2,
    Map(Map) = 3,
    // Specifically for dead boxed values cleaned up by the `heap::Heap`, this should never be seen
    // elsewhere in the code. I've used `::std::hint::unreachable_unchecked` to avoid losing
    // performance.
    #[default]
    Empty = 4,
}

impl Type {
    #[inline]
    pub fn is_instant(&self) -> bool {
        !self.is_function()
    }

    #[inline]
    pub fn is_function(&self) -> bool {
        matches!(self, Self::Function(_))
    }

    #[inline]
    pub fn is_list(&self) -> bool {
        matches!(self, Self::List(_))
    }

    #[inline]
    pub fn is_map(&self) -> bool {
        matches!(self, Self::Map(_))
    }

    #[inline]
    pub fn is_scalar(&self) -> bool {
        self.is_list() && unsafe { self.as_list_unchecked() }.is_scalar()
    }

    #[inline]
    pub fn to_function(self) -> Status<Function> {
        match self {
            Self::Function(f) => Ok(f),
            l if !l.is_empty() => {
                hint::cold_path();
                Ok(Function::scalar(l))
            }
            _ => {
                hint::cold_path();
                err!(Value, "Coercing empty list into function")
            }
        }
    }

    #[inline]
    pub unsafe fn to_function_unchecked(self) -> Function {
        match self {
            Self::Function(f) => f,
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn as_function(&self) -> Status<&Function> {
        match self {
            Self::Function(f) => Ok(f),
            _ => err!(Value, "Not a function."),
        }
    }

    #[inline]
    pub unsafe fn as_function_unchecked(&self) -> &Function {
        match &self {
            Self::Function(f) => f,
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn to_list(self) -> Status<List> {
        match self {
            Self::List(l) => Ok(l),
            _ => err!(Value, "Cannot treat as list"),
        }
    }

    #[inline]
    pub fn as_list(&self) -> Status<&List> {
        match self {
            Self::List(l) => Ok(l),
            _ => err!(Value, "Cannot treat as list"),
        }
    }

    #[inline]
    pub fn to_map(self) -> Status<Map> {
        match self {
            Self::Map(m) => Ok(m),
            _ => err!(Value, "Cannot treat as map"),
        }
    }

    #[inline]
    pub fn as_map(&self) -> Status<&Map> {
        match &self {
            Self::Map(m) => Ok(m),
            _ => err!(Value, "Cannot treat as map"),
        }
    }

    #[inline]
    pub unsafe fn as_map_unchecked(&self) -> &Map {
        match &self {
            Self::Map(m) => m,
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn as_map_mut(&mut self) -> Status<&mut Map> {
        match self {
            Self::Map(m) => Ok(m),
            _ => {
                hint::cold_path();
                err!(Value, "Cannot treat as map.")
            }
        }
    }

    #[inline]
    pub unsafe fn to_list_unchecked(self) -> List {
        match self {
            Self::List(l) => l,
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub unsafe fn as_list_unchecked(&self) -> &List {
        match self {
            Self::List(l) => l,
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub unsafe fn to_map_unchecked(self) -> Map {
        match self {
            Self::Map(m) => m,
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        match &self {
            Self::Function(_) => true,
            Self::List(l) => l.is_empty(),
            Self::Map(m) => m.is_empty(),
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }

    #[inline]
    pub fn is_empty_strict(&self) -> bool {
        match &self {
            Self::List(l) => l.is_empty(),
            _ => false,
        }
    }
}

impl<T: Scalar> From<T> for Type {
    fn from(s: T) -> Self {
        Self::List(Array::scalar(s))
    }
}

impl From<List> for Type {
    fn from(l: List) -> Self {
        Self::List(l)
    }
}

impl From<Map> for Type {
    fn from(m: Map) -> Self {
        Self::Map(m)
    }
}

impl From<Function> for Type {
    fn from(f: Function) -> Self {
        Self::Function(f)
    }
}

impl PartialOrd for Type {
    #[inline]
    fn partial_cmp(&self, o: &Type) -> Option<std::cmp::Ordering> {
        Some(self.cmp(&o))
    }
}

impl PartialEq for Type {
    #[inline]
    fn eq(&self, o: &Type) -> bool {
        match (&self, &o) {
            (Self::List(l), Self::List(r)) => l == r,
            (Self::Map(l), Self::Map(r)) => l == r,
            _ => false,
        }
    }
}

use std::cmp::Ordering;
impl Ord for Type {
    #[inline]
    fn cmp(&self, o: &Type) -> Ordering {
        if self.is_function() && !o.is_function() {
            hint::cold_path();
            Ordering::Less
        } else if !self.is_function() && o.is_function() {
            hint::cold_path();
            Ordering::Greater
        } else if self.is_function() {
            hint::cold_path();
            Ordering::Equal
        } else {
            match (&self, &o) {
                (Self::List(l), Self::List(r)) => l.cmp(r),
                (Self::List(_), Self::Map(_)) => Ordering::Greater,
                (Self::Map(l), Self::Map(r)) => l.cmp(r),
                _ => Ordering::Less,
            }
        }
    }
}

impl Eq for Type {}

impl Display for Type {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self {
            Self::Function(fc) => fc.fmt(f),
            Self::List(v) => v.fmt(f),
            Self::Map(m) => m.fmt(f),
            _ => unsafe { hint::unreachable_unchecked() },
        }
    }
}

#[test]
fn types_sizes() {
    println!("size_of<Map>  = {}", std::mem::size_of::<Map>());
    println!("size_of<Type> = {}", std::mem::size_of::<Type>());
}
