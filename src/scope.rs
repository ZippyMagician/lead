use std::cell::{Cell, RefCell};
use std::fmt::{self, Debug};
use std::rc::Rc;

use crate::function::Function;
use crate::internals::Internals;
use crate::types::Type;
use crate::types::list::List;
use crate::utils;

use utils::error::{Status, err};

use rustc_hash::{FxHashMap, FxHashSet};

pub type Scope = Rc<RefCell<ScopeInternal>>;

pub fn new_scope() -> Scope {
    let internals = Rc::new(RefCell::new(Internals::new()));
    Rc::new(RefCell::new(ScopeInternal::new(internals)))
}

thread_local! {
    /// For leaking to static strs :-). Could just fully leak it, but this is to ensure there aren't
    /// duplicate `str` slices being leaked.
    // NOTE: Cannot be `const` until <https://github.com/rust-lang/rust/issues/118304>
    // is stabilized. That is, `#[derive_const(Default)]`
    static NAMES: RefCell<FxHashSet<&'static str>> = RefCell::new(FxHashSet::default());
    /// For `Guard`, used by `Callable`... ran into some annoying bugs with values being lost
    static MAPS: RefCell<Vec<FxHashMap<&'static str, Type>>> = const { RefCell::new(Vec::new()) };
    /// Short circuit for performance
    pub(crate) static OPS_DEFINED: Cell<bool> = const { Cell::new(false) };
}

pub fn mstat(s: &str) -> &'static str {
    NAMES.with(|n| {
        let mut n = n.borrow_mut();
        if let Some(s) = n.get(s) {
            return *s;
        }
        let s: &'static str = Box::leak(s.to_owned().into_boxed_str());
        n.insert(s);
        s
    })
}

#[derive(Clone, Default)]
pub struct ScopeInternal {
    parent: Option<Scope>,
    pub(crate) mutate_parent: bool,
    env: FxHashMap<&'static str, Type>,
    pub(crate) internals: Rc<RefCell<Internals>>,
}

impl ScopeInternal {
    #[inline]
    fn new(internals: Rc<RefCell<Internals>>) -> Self {
        Self { parent: None, mutate_parent: false, env: FxHashMap::default(), internals }
    }

    pub fn child(parent: Rc<RefCell<Self>>) -> Rc<RefCell<Self>> {
        let internals = parent.borrow().internals.clone();
        Rc::new(RefCell::new(Self {
            parent: Some(parent),
            mutate_parent: false,
            env: FxHashMap::default(),
            internals,
        }))
    }

    pub fn has(&self, name: &str) -> bool {
        self.env.contains_key(name) || self.parent.as_ref().is_some_and(|s| s.borrow().has(name))
    }

    // NOTE: Clones, since it can search the parent, behind an `Rc`
    pub fn get(&self, name: &str) -> Status<Type> {
        match (self.env.get(name), self.parent.as_ref()) {
            (Some(t), _) => Ok(t.clone()),
            (None, Some(p)) => p.borrow().get(name),
            _ => {
                std::hint::cold_path();
                err!(Scope, format!("Could not find {name:?} in scope."))
            }
        }
    }

    #[inline]
    pub fn with<R>(&self, name: &str, f: impl FnOnce(&Type) -> R) -> Option<R> {
        match self.env.get(name) {
            Some(t) => Some(f(t)),
            None => self.parent.as_ref()?.borrow().with(name, f),
        }
    }

    pub fn with_mut<R>(&mut self, name: &str, f: impl FnOnce(&mut Type) -> R) -> Option<R> {
        match self.parent.as_ref() {
            Some(p) => p.borrow_mut().with_mut(name, f),
            None => self.env.get_mut(name).map(|p| f(p)),
        }
    }

    pub fn op_arity(&self, name: &str) -> Option<u8> {
        match self.env.get(name) {
            Some(Type::Function(f)) => f.op_arity(),
            Some(_) => None,
            None => self.parent.as_ref()?.borrow().op_arity(name),
        }
    }

    #[inline]
    pub fn get_mut(&mut self, name: &str) -> Status<&mut Type> {
        self.env
            .get_mut(name)
            .ok_or_else(|| err!(Scope, format!("Could not find {name:?} in scope."); ?))
    }

    #[inline]
    pub fn set(&mut self, name: &str, t: Type) {
        if self.mutate_parent {
            let mut parent = self.parent.as_ref().unwrap().borrow_mut();
            if parent.has(name) {
                parent.set(name, t);
                return;
            }
        }

        self.env.insert(mstat(name), t);
    }

    pub fn set_g(&mut self, name: &str, t: Type, global: bool) {
        if global || self.mutate_parent {
            match self.parent.as_ref() {
                Some(p) => {
                    p.borrow_mut().set_g(name, t, global);
                    return;
                }
                _ => {}
            }
        }

        self.env.insert(mstat(name), t);
    }

    #[inline]
    pub fn write_proc_name(&self, name: &str) {
        self.internals.borrow_mut().write_proc_name(name);
    }

    /// Used by `Callable::*_callr`
    #[inline]
    pub fn set_static(&mut self, name: &'static str, t: Type) {
        self.env.insert(name, t);
    }

    pub fn set_instant(&mut self, name: &str, l: List) {
        if self.mutate_parent {
            let mut parent = self.parent.as_ref().unwrap().borrow_mut();
            if parent.has(name) {
                parent.set_instant(name, l);
                return;
            }
        }

        self.env.insert(mstat(name), Type::List(l));
    }

    /// Used by `Callable::*_callr`
    #[inline]
    pub fn set_instant_static(&mut self, name: &'static str, l: List) {
        self.env.insert(name, Type::List(l));
    }

    pub fn set_function(&mut self, name: &str, f: Function) {
        if self.mutate_parent {
            let mut parent = self.parent.as_ref().unwrap().borrow_mut();
            if parent.has(name) {
                parent.set_function(name, f);
                return;
            }
        }

        self.env.insert(mstat(name), Type::Function(f));
    }

    #[inline]
    pub fn get_inner(&self) -> &FxHashMap<&'static str, Type> {
        &self.env
    }

    #[inline]
    pub fn swap_inner(
        &mut self, mut h: FxHashMap<&'static str, Type>,
    ) -> FxHashMap<&'static str, Type> {
        std::mem::swap(&mut self.env, &mut h);
        h
    }

    #[inline]
    pub fn clear_inner(&mut self) {
        self.env.clear();
    }

    #[inline]
    pub fn write_internal(&self, name: &str, v: Type) -> Status {
        self.internals.borrow_mut().write_internal(name, v)
    }

    #[inline]
    #[cfg(not(feature = "wasm"))]
    pub fn pass_stdin(&self, val: &str) {
        use crate::types::list::lstr;
        self.write_internal("I", lstr!(val)).unwrap();
    }
}

impl Debug for ScopeInternal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(s) = &self.parent {
            s.fmt(f)?;
        } else {
            write!(f, "{{}}")?;
        }

        write!(f, " -> {:?}", self.env)
    }
}

const MAX_SIZE: usize = 64;
const MAX_CAP: usize = 64;

/// Guards scope, swaps back on `Drop`
pub struct Guard<'a> {
    scope: &'a Scope,
    // Option so I can take when dropping
    save: Option<FxHashMap<&'static str, Type>>,
}

impl<'a> Guard<'a> {
    #[inline]
    pub fn open(scope: &'a Scope) -> Self {
        let new = MAPS.with(|p| p.borrow_mut().pop()).unwrap_or_default();
        let save = scope.borrow_mut().swap_inner(new);
        Guard { scope, save: Some(save) }
    }

    #[inline]
    pub fn reset(&self) {
        self.scope.borrow_mut().clear_inner();
    }

    pub fn copy_from_inner(&mut self) -> Scope {
        let new = MAPS.with(|p| p.borrow_mut().pop()).unwrap_or_default();
        let save = self.scope.borrow_mut().swap_inner(new);
        let mut parent = ScopeInternal::new(self.scope.borrow().internals.clone());
        parent.parent = self.scope.borrow().parent.clone();
        let _ = parent.swap_inner(save);
        ScopeInternal::child(Rc::new(RefCell::new(parent)))
    }
}

impl Drop for Guard<'_> {
    #[inline]
    fn drop(&mut self) {
        let mut used = self.scope.borrow_mut().swap_inner(self.save.take().unwrap());
        used.clear();
        if used.capacity() <= MAX_CAP {
            MAPS.with(|p| {
                let mut p = p.borrow_mut();
                if p.len() < MAX_SIZE {
                    p.push(used);
                }
            });
        }
    }
}
