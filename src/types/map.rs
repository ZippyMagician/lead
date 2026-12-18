use std::fmt::{self, Display};

use super::Type;
use super::list::{Array, List};
use super::scalar::{self, Boxed};
use crate::function::Function;
use crate::scope::{Scope, mstat};
use crate::utils::{
    self,
    error::{Status, err},
};

use rustc_hash::FxHashMap;
use typed_arena::Arena;

#[macro_export]
macro_rules! map {
    ($($key:expr => $value:expr);* $(;)?) => {{
        let mut map = $crate::types::map::Map::new();
        map.internal.reserve($crate::utils::_len!($($value),*));
        $(
            map.insert_static($key, $value);
        )*
        map
    }};
}

pub use map;

#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Map {
    pub internal: FxHashMap<&'static str, Type>,
}

impl Map {
    #[inline]
    pub fn from_scope(s: Scope) -> Status<Self> {
        let internal = s.borrow().get_inner().clone();
        Ok(Self { internal })
    }

    #[inline]
    pub fn new() -> Self {
        Self { internal: FxHashMap::default() }
    }

    #[inline]
    pub fn into_inner(self) -> FxHashMap<&'static str, Type> {
        self.internal
    }

    #[inline]
    pub fn insert(&mut self, key: &str, value: Type) {
        self.internal.insert(mstat(key), value);
    }

    #[inline]
    pub fn insert_static(&mut self, key: &'static str, value: Type) {
        self.internal.insert(key, value);
    }

    #[inline]
    pub fn insert_function(&mut self, key: &str, value: Function) -> Status {
        self.internal.insert(mstat(key), Type::Function(value));
        Ok(())
    }

    #[inline]
    pub fn has(&self, key: &str) -> bool {
        self.internal.contains_key(key)
    }

    #[inline]
    pub fn get(&self, key: &str) -> Status<&Type> {
        self.internal
            .get(key)
            .ok_or_else(|| err!(Scope, format!("Key {key:?} not present in map."); ?))
    }

    #[inline]
    pub fn get_mut(&mut self, key: &str) -> Status<&mut Type> {
        self.internal
            .get_mut(key)
            .ok_or_else(|| err!(Scope, format!("Key {key:?} not present in map."); ?))
    }

    #[inline]
    pub fn get_into(&self, key: &str, rest: &[&str]) -> Status<&Type> {
        if rest.is_empty() {
            self.get(key)
        } else {
            self.get(key).map(|m| m.as_map()?.get_into(&rest[0], &rest[1..]))?
        }
    }

    #[inline]
    pub fn get_into_mut(&mut self, key: &str, rest: &[&str]) -> Status<&mut Type> {
        if rest.is_empty() {
            self.get_mut(key)
        } else {
            self.get_mut(key).map(|m| m.as_map_mut()?.get_into_mut(&rest[0], &rest[1..]))?
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.internal.is_empty()
    }

    #[inline]
    fn as_repr(&self) -> (Option<Arena<Type>>, List) {
        if self.is_empty() {
            return (None, List::empty());
        }

        let mut arena = Arena::new();
        let boxes = unsafe {
            Array::<Boxed>::try_alloc_iter(
                &[2, self.internal.len()],
                self.internal.iter().flat_map(|(k, v)| {
                    [
                        scalar::boxed_custom(&mut arena, List::string(k).into()),
                        Ok(Boxed(v as *const Type as _)),
                    ]
                }),
            )
            .unwrap()
        };
        (Some(arena), List::Boxes(boxes))
    }

    #[inline]
    pub(crate) fn keys(&self, a: &utils::Arena) -> Status<List> {
        if self.is_empty() {
            return Ok(List::empty());
        }

        unsafe {
            Array::<Boxed>::try_alloc_iter(
                &[self.internal.len()],
                self.internal.keys().map(|v| scalar::boxed(a, List::string(v))),
            )
            .map(List::Boxes)
        }
    }

    #[inline]
    pub(crate) fn values(&self) -> Status<List> {
        if self.is_empty() {
            return Ok(List::empty());
        }

        unsafe {
            Array::<Boxed>::alloc_iter(
                &[self.internal.len()],
                self.internal.values().map(|v| Boxed(v as *const Type as _)),
            )
        }
    }

    #[inline]
    pub(crate) fn key_values(&self, a: &utils::Arena) -> Status<List> {
        if self.is_empty() {
            return Ok(List::empty());
        }

        unsafe {
            Array::<Boxed>::try_alloc_iter(
                &[2, self.internal.len()],
                self.internal.iter().flat_map(|(k, v)| {
                    [scalar::boxed(a, List::string(k)), Ok(Boxed(v as *const Type as _))]
                }),
            )
            .map(List::Boxes)
        }
    }
}

impl PartialOrd for Map {
    #[inline]
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(&o))
    }
}

impl Ord for Map {
    #[inline]
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        let (_a, r) = self.as_repr();
        let (_a, r2) = o.as_repr();
        r.cmp(&r2)
    }
}

impl Display for Map {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut arena = Arena::new();
        if self.internal.is_empty() {
            let mut formatted =
                format!("{}", scalar::boxed_custom(&mut arena, Default::default()).unwrap());
            let Some(first) = formatted.chars().next() else {
                unsafe { std::hint::unreachable_unchecked() }
            };
            formatted.replace_range(..first.len_utf8(), ":");
            return write!(f, "{formatted}");
        }
        let (a, list) = self.as_repr();
        let mut formatted = format!("{list}");
        drop(a);
        let Some(first) = formatted.chars().next() else {
            unsafe { std::hint::unreachable_unchecked() }
        };
        formatted.replace_range(..first.len_utf8(), ":");
        write!(f, "{formatted}")
    }
}
