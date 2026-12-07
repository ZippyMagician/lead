use std::borrow::Borrow;
use std::fmt::{self, Debug, Display};
use std::rc::Rc;

use crate::builtins::symbols::Symbol;
use crate::parse::Node;
use crate::scope::Scope;
use crate::types::Type;
use crate::types::list::List;
use crate::utils::Arena;
use crate::utils::error::Status;
use crate::utils::function::*;

#[derive(Clone, Copy, Debug)]
pub enum MonadImpl {
    Applied(fn(List, &Opts) -> Status<List>),
    AppliedGeneral(fn(Type, &Opts) -> Status<Type>),
    General(fn(Type, &Opts) -> Status<Type>),
    Nil(fn(List, &Opts) -> Status<List>),
}

#[derive(Clone, Copy, Debug)]
pub enum DyadImpl {
    Applied(fn(List, List, &Opts) -> Status<List>),
    AppliedGeneral(fn(Type, Type, &Opts) -> Status<Type>),
    General(fn(Type, Type, &Opts) -> Status<Type>),
    Nil(fn(List, List, &Opts) -> Status<List>),
}

#[derive(Clone, Copy, Debug)]
pub struct Def {
    pub m: (MonadImpl, u8),
    pub d: (DyadImpl, [u8; 2]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    pub s: Symbol,
    pub rm: u8,
    pub rd: [u8; 2],
}

impl Builtin {
    #[inline]
    pub fn new(s: Symbol) -> Self {
        let d = s.def();
        Self { s, rm: d.m.1, rd: d.d.1 }
    }

    #[inline]
    pub fn with_rm(mut self, rm: u8) -> Self {
        self.rm = rm;
        self
    }

    #[inline]
    pub fn with_rd(mut self, rd: [u8; 2]) -> Self {
        self.rd = rd;
        self
    }

    #[inline]
    pub fn with_r(mut self, rm: u8, rd: [u8; 2]) -> Self {
        self.rm = rm;
        self.rd = rd;
        self
    }

    #[inline]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        let (v, _) = &self.s.def().m;
        apply_m(v, Function::build_opts(self.rm, self.rd, ar, s), a)
    }

    #[inline]
    pub fn dyadic_call(&self, ar: &Arena, s: &Scope, a: Type, b: Type) -> Status<Type> {
        let (v, _) = &self.s.def().d;
        apply_d(v, Function::build_opts(self.rm, self.rd, ar, s), a, b)
    }
}

#[derive(Clone)]
pub struct Derived {
    pub f: Rc<dyn Fn(Type, Option<Type>, &Opts) -> Status<Type>>,
    pub rm: u8,
    pub rd: [u8; 2],
}

#[derive(Clone)]
pub struct Generic {
    pub f: Rc<dyn Fn(List, Option<List>, &Opts) -> Status<List>>,
    pub rm: u8,
    pub rd: [u8; 2],
}

#[derive(Clone)]
pub struct Callable {
    pub f: Rc<Vec<crate::parse::Node<'static>>>,
    pub rm: u8,
    pub rd: [u8; 2],
    pub s: Scope,
}

impl Derived {
    #[inline]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        let o = Function::build_opts(self.rm, self.rd, ar, s);
        (self.f)(a, None, &o)
    }

    #[inline]
    pub fn dyadic_call(&self, ar: &Arena, s: &Scope, a: Type, b: Type) -> Status<Type> {
        let o = Function::build_opts(self.rm, self.rd, ar, s);
        (self.f)(a, Some(b), &o)
    }
}

impl Generic {
    #[inline]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        let o = Function::build_opts(self.rm, self.rd, ar, s);
        apply_loosem(o.a, a.to_list()?, o.rm, |x| (self.f)(x, None, &o)).map(Type::from)
    }

    #[inline]
    pub fn dyadic_call(&self, ar: &Arena, s: &Scope, a: Type, b: Type) -> Status<Type> {
        let o = Function::build_opts(self.rm, self.rd, ar, s);
        apply_loosed(o.a, a.to_list()?, b.to_list()?, o.rd, |x, y| (self.f)(x, Some(y), &o))
            .map(Type::from)
    }
}

impl Callable {
    #[inline]
    pub fn monadic_call(self: &Rc<Self>, ar: &Arena, _: &Scope, a: Type) -> Status<Type> {
        let sc = self.s.clone();
        let mut s = sc.borrow_mut();
        // See comment below
        let mut new = std::collections::HashMap::new();
        new = s.swap_inner(new);
        s.set_function("v", Function::Callable(self.clone()));
        let mut e = crate::exec::Exec::new_imm(ar.clone(), self.s.clone());
        if a.is_list() && (self.rm as usize) < unsafe { a.as_list_unchecked().dims() } {
            drop(s);
            let Type::List(a) = a else { unreachable!() };
            let res = apply_loosem(ar, a, self.rm, move |y| {
                let mut s = sc.borrow_mut();
                s.set_instant("y", y);
                drop(s);
                e.exec(
                    <Rc<Vec<Node<'static>>> as Borrow<Vec<Node<'static>>>>::borrow(&self.f).clone(),
                )?;

                let mut s = self.s.borrow_mut();
                _ = s.swap_inner(std::collections::HashMap::new());
                s.set_function("v", Function::Callable(self.clone())); // need to reset `v`
                e.right.take().unwrap_or(List::empty().into()).to_list()
            });
            _ = self.s.borrow_mut().swap_inner(new);
            res.map(Type::from)
        } else {
            s.set("y", a);
            drop(s);
            e.exec(
                <Rc<Vec<Node<'static>>> as Borrow<Vec<Node<'static>>>>::borrow(&self.f).clone(),
            )?;
            // Each call of a block uses the same parent/child relationships, but shouldn't share scopes
            // between calls. Each call has a "fresh" scope
            _ = self.s.borrow_mut().swap_inner(new);
            Ok(e.right.unwrap_or(List::empty().into()))
        }
    }

    #[inline]
    pub fn dyadic_call(self: &Rc<Self>, ar: &Arena, _: &Scope, a: Type, b: Type) -> Status<Type> {
        let sc = self.s.clone();
        let mut s = sc.borrow_mut();
        // See comment below
        let mut new = std::collections::HashMap::new();
        new = s.swap_inner(new);
        s.set_function("v", Function::Callable(self.clone()));
        let mut e = crate::exec::Exec::new_imm(ar.clone(), self.s.clone());
        if a.is_list()
            && b.is_list()
            && ((self.rd[0] as usize) < unsafe { a.as_list_unchecked().dims() }
                || (self.rd[1] as usize) < unsafe { b.as_list_unchecked().dims() })
        {
            drop(s);
            let (Type::List(a), Type::List(b)) = (a, b) else { unreachable!() };
            let res = apply_loosed(ar, a, b, self.rd, move |x, y| {
                let mut s = sc.borrow_mut();
                s.set_instant("x", x);
                s.set_instant("y", y);
                drop(s);
                e.exec(
                    <Rc<Vec<Node<'static>>> as Borrow<Vec<Node<'static>>>>::borrow(&self.f).clone(),
                )?;

                let mut s = self.s.borrow_mut();
                _ = s.swap_inner(std::collections::HashMap::new());
                s.set_function("v", Function::Callable(self.clone())); // need to reset `v`
                e.right.take().unwrap_or(List::empty().into()).to_list()
            });
            _ = self.s.borrow_mut().swap_inner(new);
            res.map(Type::from)
        } else {
            s.set("x", a);
            s.set("y", b);
            drop(s);
            e.exec(
                <Rc<Vec<Node<'static>>> as Borrow<Vec<Node<'static>>>>::borrow(&self.f).clone(),
            )?;
            // Each call of a block uses the same parent/child relationships, but shouldn't share scopes
            // between calls. Each call has a "fresh" scope
            _ = self.s.borrow_mut().swap_inner(new);
            Ok(e.right.unwrap_or(List::empty().into()))
        }
    }
}

#[derive(Clone)]
pub enum Function {
    Builtin(Builtin),
    Derived(Rc<Derived>),
    Generic(Rc<Generic>),
    Callable(Rc<Callable>),
}

#[inline(always)]
fn apply_m(f: &MonadImpl, o: Opts, a: Type) -> Status<Type> {
    match f {
        MonadImpl::Applied(f) => f(a.to_list()?, &o).map(Type::from),
        MonadImpl::AppliedGeneral(f) => f(a, &o),
        MonadImpl::General(f) if !a.is_list() => f(a, &o),
        MonadImpl::General(f) => {
            apply_loosem(o.a, a.to_list()?, o.rm, |x| f(Type::from(x), &o)?.to_list())
                .map(Type::from)
        }
        MonadImpl::Nil(f) => apply_loosem(o.a, a.to_list()?, o.rm, |x| f(x, &o)).map(Type::from),
    }
}

#[inline(always)]
fn apply_d(flag: &DyadImpl, o: Opts, a: Type, b: Type) -> Status<Type> {
    match flag {
        DyadImpl::Applied(f) => f(a.to_list()?, b.to_list()?, &o).map(Type::from),
        DyadImpl::AppliedGeneral(f) => f(a, b, &o),
        DyadImpl::General(f) if !a.is_list() || !b.is_list() => f(a, b, &o),
        DyadImpl::General(f) => apply_loosed(o.a, a.to_list()?, b.to_list()?, o.rd, |x, y| {
            f(Type::from(x), Type::from(y), &o)?.to_list()
        })
        .map(Type::from),
        DyadImpl::Nil(f) => {
            apply_loosed(o.a, a.to_list()?, b.to_list()?, o.rd, |x, y| f(x, y, &o)).map(Type::from)
        }
    }
}

impl Function {
    #[inline]
    pub fn scalar(l: Type) -> Self {
        Self::Derived(Rc::new(Derived {
            f: Rc::new(move |_, _, _| Ok(l.clone())),
            rm: 99,
            rd: [99, 99],
        }))
    }

    #[inline]
    pub fn build_opts<'a>(rm: u8, rd: [u8; 2], a: &'a Arena, s: &'a Scope) -> Opts<'a> {
        Opts { rm, rd, a, s }
    }

    #[inline]
    pub fn symbol(&self) -> Option<Symbol> {
        match self {
            Self::Builtin(Builtin { s, .. }) => Some(*s),
            _ => None,
        }
    }
}

impl Function {
    #[inline(always)]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        match self {
            Self::Builtin(b) => b.monadic_call(ar, s, a),
            Self::Derived(d) => d.monadic_call(ar, s, a),
            Self::Generic(g) => g.monadic_call(ar, s, a),
            Self::Callable(c) => c.monadic_call(ar, s, a),
        }
    }

    #[inline(always)]
    pub fn dyadic_call(&self, ar: &Arena, s: &Scope, a: Type, b: Type) -> Status<Type> {
        match self {
            Self::Builtin(bl) => bl.dyadic_call(ar, s, a, b),
            Self::Derived(d) => d.dyadic_call(ar, s, a, b),
            Self::Generic(g) => g.dyadic_call(ar, s, a, b),
            Self::Callable(c) => c.dyadic_call(ar, s, a, b),
        }
    }

    #[inline(always)]
    pub fn call_fn(&self, ar: &Arena, s: &Scope, a: Type, b: Option<Type>) -> Status<Type> {
        match b {
            Some(b) => self.dyadic_call(ar, s, a, b),
            None => self.monadic_call(ar, s, a),
        }
    }

    // Applies new rank to monadic function
    #[inline]
    pub fn apply_rm(&self, rm: u8) -> Self {
        match self {
            Self::Builtin(b) => Self::Builtin(b.with_rm(rm)),
            Self::Derived(d) => {
                let mut n = (**d).clone();
                n.rm = rm;
                Self::Derived(Rc::new(n))
            }
            Self::Generic(g) => {
                let mut n = (**g).clone();
                n.rm = rm;
                Self::Generic(Rc::new(n))
            }
            Self::Callable(c) => {
                let mut n = (**c).clone();
                n.rm = rm;
                Self::Callable(Rc::new(n))
            }
        }
    }

    // Applies new rank to dyadic function
    #[inline]
    pub fn apply_rd(&self, rd: [u8; 2]) -> Self {
        match self {
            Self::Builtin(b) => Self::Builtin(b.with_rd(rd)),
            Self::Derived(d) => {
                let mut n = (**d).clone();
                n.rd = rd;
                Self::Derived(Rc::new(n))
            }
            Self::Generic(g) => {
                let mut n = (**g).clone();
                n.rd = rd;
                Self::Generic(Rc::new(n))
            }
            Self::Callable(c) => {
                let mut n = (**c).clone();
                n.rd = rd;
                Self::Callable(Rc::new(n))
            }
        }
    }

    #[inline]
    pub fn apply_r(&self, rm: u8, rd: [u8; 2]) -> Self {
        match self {
            Self::Builtin(b) => Self::Builtin(b.with_r(rm, rd)),
            Self::Derived(d) => {
                let mut n = (**d).clone();
                (n.rm, n.rd) = (rm, rd);
                Self::Derived(Rc::new(n))
            }
            Self::Generic(d) => {
                let mut n = (**d).clone();
                (n.rm, n.rd) = (rm, rd);
                Self::Generic(Rc::new(n))
            }
            Self::Callable(d) => {
                let mut n = (**d).clone();
                (n.rm, n.rd) = (rm, rd);
                Self::Callable(Rc::new(n))
            }
        }
    }
}

impl Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Function")
    }
}

impl Display for Function {
    #[cfg(feature = "fmt-functions")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Builtin(b) => {
                write!(f, "{}", unsafe { str::from_utf8_unchecked(b.s.get_name()) })
            }
            Self::Derived(_) | Self::Generic(_) => write!(f, "{{{{ ... }}}}"),
            Self::Callable(c) => {
                write!(f, "{{{{ ")?;
                for n in c.f.iter() {
                    write!(f, "{n}")?;
                }
                write!(f, " }}}}")
            }
        }
    }

    #[cfg(not(feature = "fmt-functions"))]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{{ ... }}}}")
    }
}

// Options for functions, e.g. rank override when applicable
#[derive(Clone)]
#[repr(C)]
pub struct Opts<'a> {
    pub rm: u8,
    pub rd: [u8; 2],
    pub a: &'a Arena,
    pub s: &'a Scope,
}

#[macro_export]
macro_rules! function {
    // DEPRECATED
    ($f:expr) => {
        $crate::function!(@op; $f)
    };

    (@op; $f:expr) => {
        $crate::function::Function::Derived(::std::rc::Rc::new($crate::function::Derived {
            f: ::std::rc::Rc::new($f),
            rm: 99,
            rd: [99, 99],
        }))
    };

    ($rm:literal, $rd:expr, $am:ident, $ad:ident, $f:expr) => {{
        /*macro_rules! _if {
            ([m] true) => {|a, o| $f(a.to_list()?, None, o).map(Type::from)};
            ([m] false) => {|a, o| $crate::utils::function::apply_loosem(o.a, a.to_list()?, o.rm, |x| $f(x, None, o)).map(Type::from)};
            ([d] true) => {|a, b, o| $f(a.to_list()?, Some(b.to_list()?), o).map(Type::from)};
            ([d] false) => {|a, b, o| $crate::utils::function::apply_loosed(o.a, a.to_list()?, b.to_list()?, o.rd, |x, y| $f(x, Some(y), o)).map(Type::from)};
        }

        // NOTE: Fix these
        $crate::function::Function::Derived(::std::rc::Rc::new($crate::function::Derived {
            f: ::std::rc::Rc::new(|a, b, o| match b {
                Some(b) => _if!([d] $ad),
                None => _if!([m] $am),
            }),
            rm: $rm,
            rd: $rd,
        }))*/
        $crate::function::Function::Derived(::std::rc::Rc::new($crate::function::Derived {
            f: ::std::rc::Rc::new($f),
            rm: $rm,
            rd: $rd,
        }))
    }};

    (@emit dyad false; $dyad:expr, $a:ident, $b:ident, $o:ident) => {{
        $dyad($a.to_list()?, $b.to_list()?, $o).map($crate::types::Type::from)
    }};

    (@emit dyad true; $dyad:expr, $a:ident, $b:ident, $o:ident) => {{
        $dyad($a, $b, $o)
    }};

    (@emit monad false; $monad:expr, $a:ident, $o:ident) => {{
        $monad($a.to_list()?, $o).map($crate::types::Type::from)
    }};

    (@emit monad true; $monad:expr, $a:ident, $o:ident) => {{
        $monad($a, $o)
    }};

    ($rm:literal, $am:ident, $vm:ident, $monad:expr; $rd:expr, $ad:ident, $vd:ident, $dyad:expr; $a:ident, $s:ident, $sym:expr) => {{
        crate::function::Function::new_applied(
            ::std::rc::Rc::new(|a, b, o| {
                if let Some(b) = b {
                    function!(@emit dyad $vd; $dyad, a, b, o)
                } else {
                    function!(@emit monad $vm; $monad, a, o)
                }
            }), $rm, $rd, $am, $ad, $vm, $vd, $a, $s, $sym,
        )
    }};
}

pub(crate) use function;
