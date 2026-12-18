use std::cell::RefCell;
use std::fmt::{self, Debug, Display};
use std::rc::Rc;

use crate::builtins::symbols::Symbol;
use crate::internals::FTable;
use crate::parse::Node;
use crate::scope::{Guard, Scope};
use crate::types::Type;
use crate::types::list::List;
use crate::utils::Arena;
use crate::utils::error::Status;
use crate::utils::function::*;

thread_local! {
    /// Used by `Callable`
    static BUFFER: RefCell<Vec<Vec<Node<'static>>>> = RefCell::new(Vec::new());
}

pub trait FunctionDef {
    fn def(self) -> &'static Def;
    fn get_name(&self) -> &'static [u8];
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C, u8)]
pub enum WrappedDef {
    Symbol(Symbol),
    Interpreter(FTable),
}

impl FunctionDef for WrappedDef {
    #[inline(always)]
    fn def(self) -> &'static Def {
        match self {
            Self::Symbol(s) => s.def(),
            Self::Interpreter(s) => s.def(),
        }
    }

    #[inline(always)]
    fn get_name(&self) -> &'static [u8] {
        match self {
            Self::Symbol(s) => s.get_name(),
            Self::Interpreter(s) => s.get_name(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[repr(C, u8)]
pub enum MonadImpl {
    Applied(fn(List, &Opts) -> Status<List>),
    AppliedGeneral(fn(Type, &Opts) -> Status<Type>),
    General(fn(Type, &Opts) -> Status<Type>),
    Nil(fn(List, &Opts) -> Status<List>),
}

#[derive(Clone, Copy, Debug)]
#[repr(C, u8)]
pub enum DyadImpl {
    Applied(fn(List, List, &Opts) -> Status<List>),
    AppliedGeneral(fn(Type, Type, &Opts) -> Status<Type>),
    General(fn(Type, Type, &Opts) -> Status<Type>),
    Nil(fn(List, List, &Opts) -> Status<List>),
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Def {
    pub m: (MonadImpl, u8),
    pub d: (DyadImpl, [u8; 2]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Rank {
    pub m: u8,
    pub d: [u8; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Builtin {
    pub r: Rank,
    pub s: WrappedDef,
}

impl Builtin {
    #[inline]
    pub fn new<T: Into<WrappedDef> + FunctionDef + Copy>(s: T) -> Self {
        let d = s.def();
        Self { s: s.into(), r: Rank { m: d.m.1, d: d.d.1 } }
    }

    #[inline]
    pub fn with_rm(mut self, rm: u8) -> Self {
        self.r.m = rm;
        self
    }

    #[inline]
    pub fn with_rd(mut self, rd: [u8; 2]) -> Self {
        self.r.d = rd;
        self
    }

    #[inline]
    pub fn with_r(mut self, rm: u8, rd: [u8; 2]) -> Self {
        self.r.m = rm;
        self.r.d = rd;
        self
    }

    #[inline]
    pub fn set_rank(&mut self, rank: Rank) {
        self.r = rank;
    }

    #[inline(always)]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        let (v, r) = &self.s.def().m;
        let o = Function::build_opts(self.r.m, self.r.d, ar, s);
        match v {
            MonadImpl::Applied(f) => f(a.to_list()?, &o).map(Type::List),
            MonadImpl::AppliedGeneral(f) => f(a, &o),
            MonadImpl::General(f) if *r == self.r.m || !a.is_list() => f(a, &o),
            v @ MonadImpl::General(_) => unsafe { Self::apply_m(v, o, a) },
            MonadImpl::Nil(f) if *r == self.r.m => f(a.to_list()?, &o).map(Type::List),
            v @ MonadImpl::Nil(_) => unsafe { Self::apply_m(v, o, a) },
        }
    }

    #[inline(always)]
    pub fn dyadic_call(&self, ar: &Arena, s: &Scope, a: Type, b: Type) -> Status<Type> {
        let (v, r) = &self.s.def().d;
        let o = Function::build_opts(self.r.m, self.r.d, ar, s);
        match v {
            DyadImpl::Applied(f) => f(a.to_list()?, b.to_list()?, &o).map(Type::List),
            DyadImpl::AppliedGeneral(f) => f(a, b, &o),
            DyadImpl::General(f) if *r == self.r.d || !a.is_list() || !b.is_list() => f(a, b, &o),
            v @ DyadImpl::General(_) => unsafe { Self::apply_d(v, o, a, b) },
            DyadImpl::Nil(f) if *r == self.r.d => f(a.to_list()?, b.to_list()?, &o).map(Type::List),
            v @ DyadImpl::Nil(_) => unsafe { Self::apply_d(v, o, a, b) },
        }
    }

    // SAFETY: Can only be called from `Self::monadic_call` when required pre-conditions are met.
    #[inline(never)]
    unsafe fn apply_m(f: &MonadImpl, o: Opts, a: Type) -> Status<Type> {
        match f {
            MonadImpl::General(f) => unsafe {
                let a = a.to_list_unchecked();
                if a.dims() > o.rm as usize {
                    apply_loosem(o.a, a, o.rm, |x| f(Type::List(x), &o)?.to_list()).map(Type::List)
                } else {
                    f(Type::List(a), &o)
                }
            },
            MonadImpl::Nil(f) => unsafe {
                let a = a.to_list_unchecked();
                if a.dims() > o.rm as usize {
                    apply_loosem(o.a, a, o.rm, |x| f(x, &o)).map(Type::List)
                } else {
                    f(a, &o).map(Type::List)
                }
            },
            _ => unsafe { std::hint::unreachable_unchecked() },
        }
    }

    // SAFETY: Can only be called from `Self::dyadic_call` when required pre-conditions are met.
    #[inline(always)]
    unsafe fn apply_d(flag: &DyadImpl, o: Opts, a: Type, b: Type) -> Status<Type> {
        match flag {
            DyadImpl::General(f) => unsafe {
                let a = a.to_list_unchecked();
                let b = b.to_list_unchecked();
                if a.dims() > o.rd[0] as usize || b.dims() > o.rd[1] as usize {
                    apply_loosed(o.a, a, b, o.rd, |x, y| {
                        f(Type::from(x), Type::from(y), &o)?.to_list()
                    })
                    .map(Type::from)
                } else {
                    f(Type::List(a), Type::List(b), &o)
                }
            },
            DyadImpl::Nil(f) => unsafe {
                let a = a.to_list_unchecked();
                let b = b.to_list_unchecked();
                if a.dims() > o.rd[0] as usize || b.dims() > o.rd[1] as usize {
                    apply_loosed(o.a, a, b, o.rd, |x, y| f(x, y, &o)).map(Type::from)
                } else {
                    f(a, b, &o).map(Type::List)
                }
            },
            _ => unsafe { std::hint::unreachable_unchecked() },
        }
    }
}

#[derive(Clone)]
#[repr(C)]
pub struct Derived {
    pub r: Rank,
    pub w: bool,
    pub f: Rc<dyn Fn(Type, Option<Type>, &Opts) -> Status<Type>>,
}

#[derive(Clone)]
#[repr(C)]
pub struct Operands {
    pub l: Type,         // left
    pub r: Option<Type>, // right
}

#[derive(Clone)]
#[repr(C)]
pub struct Callable {
    pub r: Rank,
    pub f: Rc<[crate::parse::Node<'static>]>,
    pub s: Scope,
    pub a: u8,
    pub o: Option<Operands>,
}

impl Derived {
    #[inline(never)]
    pub fn monadic_callr(&self, ar: &Arena, s: &Scope, r: Rank, a: Type) -> Status<Type> {
        match self.w {
            false => {
                let o = Function::build_opts(r.m, r.d, ar, s);
                (self.f)(a, None, &o)
            }
            true if r.m == self.r.m => {
                let o = Function::build_opts(self.r.m, self.r.d, ar, s);
                (self.f)(a, None, &o)
            }
            true => self.wrapped_monadic_call(ar, s, r, a),
        }
    }

    #[inline(never)]
    pub fn wrapped_monadic_call(&self, ar: &Arena, s: &Scope, r: Rank, a: Type) -> Status<Type> {
        let o = Function::build_opts(r.m, r.d, ar, s);
        if !a.is_list() {
            (self.f)(a, None, &o)
        } else {
            Ok(apply_loosem(ar, unsafe { a.to_list_unchecked() }, r.m, |x| {
                (self.f)(Type::from(x), None, &o)?.to_list()
            })?
            .into())
        }
    }

    #[inline(never)]
    pub fn dyadic_callr(&self, ar: &Arena, s: &Scope, r: Rank, a: Type, b: Type) -> Status<Type> {
        match self.w {
            false => {
                let o = Function::build_opts(r.m, r.d, ar, s);
                (self.f)(a, Some(b), &o)
            }
            true if r.d == self.r.d => {
                let o = Function::build_opts(self.r.m, self.r.d, ar, s);
                (self.f)(a, Some(b), &o)
            }
            true => self.wrapped_dyadic_call(ar, s, r, a, b),
        }
    }

    #[inline(never)]
    pub fn wrapped_dyadic_call(
        &self, ar: &Arena, s: &Scope, r: Rank, a: Type, b: Type,
    ) -> Status<Type> {
        let o = Function::build_opts(r.m, r.d, ar, s);
        if !a.is_list() || !b.is_list() {
            (self.f)(a, Some(b), &o)
        } else {
            Ok(apply_loosed(
                ar,
                unsafe { a.to_list_unchecked() },
                unsafe { b.to_list_unchecked() },
                r.d,
                |x, y| (self.f)(Type::from(x), Some(Type::from(y)), &o)?.to_list(),
            )?
            .into())
        }
    }
}

impl Callable {
    pub fn bind(self: &Rc<Self>, l: Type, r: Option<Type>) -> Function {
        let rk = self.r;
        Function::Callable(Rc::new(Self { o: Some(Operands { l, r }), ..(**self).clone() }), rk)
    }

    #[inline(never)]
    pub fn monadic_callr(self: &Rc<Self>, ar: &Arena, _: &Scope, r: Rank, a: Type) -> Status<Type> {
        let guard = Guard::open(&self.s);
        // See comment below
        let mut e = crate::exec::Exec::new_imm(ar.clone(), self.s.clone());
        e.pass_reference(self.clone(), r);
        if a.is_list() && (r.m as usize) < unsafe { a.as_list_unchecked().dims() } {
            let Type::List(a) = a else { unreachable!() };
            let res = apply_loosem(ar, a, r.m, |y| {
                guard.reset();
                self.s.borrow_mut().set_instant_static("y", y);

                let mut buf = BUFFER.with(|p| p.borrow_mut().pop()).unwrap_or_default();
                let res = e.exec_block(&self.f, &mut buf);
                buf.clear();
                BUFFER.with(|p| p.borrow_mut().push(buf));

                _ = res?;
                e.right.take().unwrap_or_else(|| List::empty().into()).to_list()
            });
            res.map(Type::from)
        } else {
            self.s.borrow_mut().set_static("y", a);

            let mut buf = BUFFER.with(|p| p.borrow_mut().pop()).unwrap_or_default();
            let res = e.exec_block(&self.f, &mut buf);
            buf.clear();
            BUFFER.with(|p| p.borrow_mut().push(buf));

            _ = res?;
            Ok(e.right.unwrap_or_else(|| List::empty().into()))
        }
    }

    #[inline(never)]
    pub fn dyadic_callr(
        self: &Rc<Self>, ar: &Arena, _: &Scope, r: Rank, a: Type, b: Type,
    ) -> Status<Type> {
        let guard = Guard::open(&self.s);
        let mut e = crate::exec::Exec::new_imm(ar.clone(), self.s.clone());
        e.pass_reference(self.clone(), r);
        if a.is_list()
            && b.is_list()
            && ((r.d[0] as usize) < unsafe { a.as_list_unchecked().dims() }
                || (r.d[1] as usize) < unsafe { b.as_list_unchecked().dims() })
        {
            let (Type::List(a), Type::List(b)) = (a, b) else { unreachable!() };
            let res = apply_loosed(ar, a, b, r.d, |x, y| {
                guard.reset();
                let mut s = self.s.borrow_mut();
                s.set_instant_static("x", x);
                s.set_instant_static("y", y);
                drop(s);

                let mut buf = BUFFER.with(|p| p.borrow_mut().pop()).unwrap_or_default();
                let res = e.exec_block(&self.f, &mut buf);
                buf.clear();
                BUFFER.with(|p| p.borrow_mut().push(buf));

                _ = res?;
                e.right.take().unwrap_or_else(|| List::empty().into()).to_list()
            });
            res.map(Type::from)
        } else {
            let mut s = self.s.borrow_mut();
            s.set_static("x", a);
            s.set_static("y", b);
            drop(s);

            let mut buf = BUFFER.with(|p| p.borrow_mut().pop()).unwrap_or_default();
            let res = e.exec_block(&self.f, &mut buf);
            buf.clear();
            BUFFER.with(|p| p.borrow_mut().push(buf));

            _ = res?;
            Ok(e.right.unwrap_or_else(|| List::empty().into()))
        }
    }
}

#[derive(Clone)]
pub enum Function {
    Builtin(Builtin),
    Derived(Rc<Derived>, Rank),
    Callable(Rc<Callable>, Rank),
}

impl Function {
    #[inline]
    pub fn scalar(l: Type) -> Self {
        Self::Derived(
            Rc::new(Derived {
                f: Rc::new(move |_, _, _| Ok(l.clone())),
                w: true,
                r: Rank { m: 99, d: [99, 99] },
            }),
            Rank { m: 99, d: [99, 99] },
        )
    }

    #[inline]
    pub fn build_opts<'a>(rm: u8, rd: [u8; 2], a: &'a Arena, s: &'a Scope) -> Opts<'a> {
        Opts { rm, rd, a, s }
    }

    #[inline]
    pub fn symbol(&self) -> Option<Symbol> {
        match self {
            Self::Builtin(Builtin { s: WrappedDef::Symbol(s), .. }) => Some(*s),
            _ => None,
        }
    }

    #[inline]
    pub fn rm(&self) -> u8 {
        match self {
            Self::Builtin(b) => b.r.m,
            Self::Derived(_, r) => r.m,
            Self::Callable(_, r) => r.m,
        }
    }

    #[inline]
    pub fn rd(&self) -> [u8; 2] {
        match self {
            Self::Builtin(b) => b.r.d,
            Self::Derived(_, r) => r.d,
            Self::Callable(_, r) => r.d,
        }
    }

    #[inline]
    pub fn rank(&self) -> Rank {
        match self {
            Self::Builtin(b) => b.r,
            Self::Derived(_, r) | Self::Callable(_, r) => *r,
        }
    }
}

impl Function {
    #[inline(never)]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        match self {
            Self::Builtin(b) => b.monadic_call(ar, s, a),
            Self::Derived(d, r) => d.monadic_callr(ar, s, *r, a),
            Self::Callable(c, r) => c.monadic_callr(ar, s, *r, a),
        }
    }

    #[inline(never)]
    pub fn dyadic_call(&self, ar: &Arena, s: &Scope, a: Type, b: Type) -> Status<Type> {
        match self {
            Self::Builtin(bl) => bl.dyadic_call(ar, s, a, b),
            Self::Derived(d, r) => d.dyadic_callr(ar, s, *r, a, b),
            Self::Callable(c, r) => c.dyadic_callr(ar, s, *r, a, b),
        }
    }

    #[inline(always)]
    pub fn call_fn(&self, ar: &Arena, s: &Scope, a: Type, b: Option<Type>) -> Status<Type> {
        match b {
            Some(b) => self.dyadic_call(ar, s, a, b),
            None => self.monadic_call(ar, s, a),
        }
    }

    #[inline]
    pub fn with_rank(&self, r: Rank) -> Self {
        let mut n = self.clone();
        match &mut n {
            Self::Builtin(b) => b.set_rank(r),
            Self::Derived(_, x) | Self::Callable(_, x) => *x = r,
        }
        n
    }

    // Applies new rank to monadic function
    #[inline]
    pub fn apply_rm(&self, rm: u8) -> Self {
        self.with_rank(Rank { m: rm, ..self.rank() })
    }

    // Applies new rank to dyadic function
    #[inline]
    pub fn apply_rd(&self, rd: [u8; 2]) -> Self {
        self.with_rank(Rank { d: rd, ..self.rank() })
    }

    #[inline]
    pub fn apply_r(&self, rm: u8, rd: [u8; 2]) -> Self {
        self.with_rank(Rank { m: rm, d: rd })
    }
}

impl Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Function")
    }
}

impl Display for Callable {
    #[cfg(feature = "fmt-functions")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{{ ")?;
        for n in self.f.iter() {
            write!(f, "{n}")?;
        }
        write!(f, " }}}}")
    }

    #[cfg(not(feature = "fmt-functions"))]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{{ ... }}}}")
    }
}

impl Display for Function {
    #[cfg(feature = "fmt-functions")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Builtin(b) => {
                write!(f, "{}", unsafe { str::from_utf8_unchecked(b.s.get_name()) })
            }
            Self::Derived(_, _) => write!(f, "{{{{ ... }}}}"),
            Self::Callable(c, _) => write!(f, "{c}"),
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
    ($f:expr) => {
        $crate::function!(@op; $f)
    };

    (@ft; $f:expr) => {
        $crate::function::Function::Builtin($crate::function::Builtin::new($f))
    };

    // DEPRECATED
    (@op; $f:expr) => {
        $crate::function::Function::Derived(::std::rc::Rc::new($crate::function::Derived {
            f: ::std::rc::Rc::new($f),
            w: true,
            r: Default::default(),
        }), Default::default())
    };

    ($rm:expr, $rd:expr, $f:expr) => {{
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
            w: false,
            r: $crate::function::Rank { m: $rm, d: $rd },
        }), $crate::function::Rank { m: $rm, d: $rd })
    }};
}

pub(crate) use function;

impl Default for Rank {
    #[inline]
    fn default() -> Rank {
        Rank { m: 99, d: [99, 99] }
    }
}

#[test]
fn function_rs_sizes() {
    println!("std::mem::size_of::<Function> == {}", std::mem::size_of::<Function>());
    println!("std::mem::size_of::<Builtin>  == {}", std::mem::size_of::<Builtin>());
    println!("std::mem::size_of::<Derived>  == {}", std::mem::size_of::<Derived>());
    println!("std::mem::size_of::<Callable> == {}", std::mem::size_of::<Callable>());
    println!("std::mem::size_of::<Rank>     == {}", std::mem::size_of::<Rank>());
}
