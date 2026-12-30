use std::fmt::{self, Debug, Display};
use std::rc::Rc;

use crate::builtins::symbols::Symbol;
use crate::internals::FTable;
use crate::scope::{Guard, Scope};
use crate::types::Type;
use crate::types::list::List;
use crate::utils::Arena;
use crate::utils::error::Status;
use crate::utils::function::*;

pub trait FunctionDef {
    /// Get definition of builtin
    fn def(self) -> &'static Def;
    /// Get name of builtin
    fn get_name(&self) -> &'static [u8];
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C, u8)]
pub enum WrappedDef {
    /// Symbol definition
    Symbol(Symbol),
    /// Interpreter provided definition (internal)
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

impl WrappedDef {
    // FIXME: See `builtins::Symbol`
    #[inline(always)]
    pub fn is_foldable(&self) -> bool {
        match self {
            Self::Symbol(s) => s.is_foldable(),
            Self::Interpreter(s) => matches!(s.get_name(), b"[]import"),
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
    /// Monadic symbol
    pub m: (MonadImpl, u8),
    /// Dyadic symbol
    pub d: (DyadImpl, [u8; 2]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Rank {
    /// Monadic rank
    pub m: u8,
    /// Dyadic rank
    pub d: [u8; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Builtin {
    /// Rank
    pub r: Rank,
    /// Definition, either `Symbol` or `Internal`
    pub s: WrappedDef,
}

impl Builtin {
    #[inline]
    pub fn new<T: Into<WrappedDef> + FunctionDef + Copy>(s: T) -> Self {
        let d = s.def();
        Self { s: s.into(), r: Rank { m: d.m.1, d: d.d.1 } }
    }

    #[inline]
    pub fn set_rank(&mut self, rank: Rank) {
        self.r = rank;
    }

    #[inline(always)]
    pub fn monadic_call(&self, ar: &Arena, s: &Scope, a: Type) -> Status<Type> {
        let (v, r) = &self.s.def().m;
        let o = Function::build_opts(self.r.m, self.r.d, ar, s, &[]);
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
        let o = Function::build_opts(self.r.m, self.r.d, ar, s, &[]);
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
    /// Rank
    pub r: Rank,
    /// Wrapped? (i.e., rank handled)
    pub w: bool,
    /// Captures
    pub c: Rc<[Type]>,
    /// Function pointer
    pub f: Rc<dyn Fn(Type, Option<Type>, &Opts) -> Status<Type>>,
}

#[derive(Clone)]
#[repr(C)]
pub struct Operands {
    /// Left operand
    pub l: Type,
    /// Optional right operand
    pub r: Option<Type>,
}

#[derive(Clone)]
#[repr(C)]
pub struct Callable {
    /// Rank
    pub r: Rank,
    /// Block's nodes
    pub f: Rc<[crate::parse::Node<'static>]>,
    /// Reference to the block's initial scope
    pub s: Scope,
    /// Arity (takes operands)
    pub a: u8,
    /// Optional operands
    pub o: Option<Operands>,
}

impl Derived {
    #[inline(never)]
    pub fn monadic_callr(&self, ar: &Arena, s: &Scope, r: Rank, a: Type) -> Status<Type> {
        match self.w {
            false => {
                let o = Function::build_opts(r.m, r.d, ar, s, &self.c);
                (self.f)(a, None, &o)
            }
            true if r.m == self.r.m => {
                let o = Function::build_opts(self.r.m, self.r.d, ar, s, &self.c);
                (self.f)(a, None, &o)
            }
            true => self.wrapped_monadic_call(ar, s, r, a),
        }
    }

    #[inline(never)]
    pub fn wrapped_monadic_call(&self, ar: &Arena, s: &Scope, r: Rank, a: Type) -> Status<Type> {
        let o = Function::build_opts(r.m, r.d, ar, s, &self.c);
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
                let o = Function::build_opts(r.m, r.d, ar, s, &self.c);
                (self.f)(a, Some(b), &o)
            }
            true if r.d == self.r.d => {
                let o = Function::build_opts(self.r.m, self.r.d, ar, s, &self.c);
                (self.f)(a, Some(b), &o)
            }
            true => self.wrapped_dyadic_call(ar, s, r, a, b),
        }
    }

    #[inline(never)]
    pub fn wrapped_dyadic_call(
        &self, ar: &Arena, s: &Scope, r: Rank, a: Type, b: Type,
    ) -> Status<Type> {
        let o = Function::build_opts(r.m, r.d, ar, s, &self.c);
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
    #[inline]
    pub fn bind(self: &Rc<Self>, l: Type, r: Option<Type>) -> Function {
        let rk = self.r;
        Function::Callable(Rc::new(Self { o: Some(Operands { l, r }), ..(**self).clone() }), rk)
    }

    #[inline]
    pub fn pass_scope(self: &Rc<Self>, s: Scope) -> Self {
        Callable { s, ..(**self).clone() }
    }

    // FIXME: Kinda hacky. If you return a boxed function that references the internal scope,
    // this won't work. If you return a derived function that stores an internal block, this
    // won't work. i.e., return a train that *includes* a block that *includes* reference to
    // outer scope. This is pretty niche, but it would be expected to work.
    fn pass_scope_loop(res: &mut Type, guard: &mut Guard, scope: Option<&Scope>) {
        match res {
            Type::Function(Function::Callable(c, _)) => {
                std::hint::cold_path();
                *c = Rc::new(
                    c.pass_scope(scope.cloned().unwrap_or_else(|| guard.copy_from_inner())),
                );
            }
            #[allow(unused_assignments)]
            Type::Map(map) => {
                std::hint::cold_path();
                let mut guarded = None;
                let scope = if let Some(s) = scope {
                    s
                } else {
                    guarded = Some(guard.copy_from_inner());
                    guarded.as_ref().unwrap()
                };
                for (_, value) in &mut map.internal {
                    Self::pass_scope_loop(value, guard, Some(scope));
                }
            }
            _ => {}
        }
    }

    #[inline(never)]
    pub fn monadic_callr(self: &Rc<Self>, ar: &Arena, _: &Scope, r: Rank, a: Type) -> Status<Type> {
        let mut guard = Guard::open(&self.s);
        // See comment below
        let mut e = crate::exec::Exec::new_imm(ar.clone(), self.s.clone());
        e.pass_reference(self.clone(), r);
        let mut res = if a.is_list() && (r.m as usize) < unsafe { a.as_list_unchecked().dims() } {
            let Type::List(a) = a else { unreachable!() };
            Type::from(apply_loosem(ar, a, r.m, |y| {
                guard.reset();
                self.s.borrow_mut().set_instant_static("y", y);

                e.exec_block(&self.f)?;
                e.right.take().unwrap_or_else(|| List::empty().into()).to_list()
            })?)
        } else {
            self.s.borrow_mut().set_static("y", a);
            e.exec_block(&self.f)?;
            e.right.unwrap_or_else(|| List::empty().into())
        };

        Self::pass_scope_loop(&mut res, &mut guard, None);
        Ok(res)
    }

    #[inline(never)]
    pub fn dyadic_callr(
        self: &Rc<Self>, ar: &Arena, _: &Scope, r: Rank, a: Type, b: Type,
    ) -> Status<Type> {
        let mut guard = Guard::open(&self.s);
        let mut e = crate::exec::Exec::new_imm(ar.clone(), self.s.clone());
        e.pass_reference(self.clone(), r);
        let mut res = if a.is_list()
            && b.is_list()
            && ((r.d[0] as usize) < unsafe { a.as_list_unchecked().dims() }
                || (r.d[1] as usize) < unsafe { b.as_list_unchecked().dims() })
        {
            let (Type::List(a), Type::List(b)) = (a, b) else { unreachable!() };
            Type::from(apply_loosed(ar, a, b, r.d, |x, y| {
                guard.reset();
                let mut s = self.s.borrow_mut();
                s.set_instant_static("x", x);
                s.set_instant_static("y", y);
                drop(s);

                e.exec_block(&self.f)?;
                e.right.take().unwrap_or_else(|| List::empty().into()).to_list()
            })?)
        } else {
            let mut s = self.s.borrow_mut();
            s.set_static("x", a);
            s.set_static("y", b);
            drop(s);

            e.exec_block(&self.f)?;
            e.right.unwrap_or_else(|| List::empty().into())
        };

        Self::pass_scope_loop(&mut res, &mut guard, None);
        Ok(res)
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
                c: Rc::new([l]),
                f: Rc::new(|_, _, o| unsafe { Ok(o.c.get_unchecked(0).clone()) }),
                w: true,
                r: Rank { m: 99, d: [99, 99] },
            }),
            Rank { m: 99, d: [99, 99] },
        )
    }

    #[inline]
    pub fn op_arity(&self) -> Option<u8> {
        match self {
            Self::Callable(c, _) if c.a > 0 => Some(c.a),
            _ => None,
        }
    }

    #[inline]
    fn build_opts<'a>(rm: u8, rd: [u8; 2], a: &'a Arena, s: &'a Scope, c: &'a [Type]) -> Opts<'a> {
        Opts { rm, rd, a, s, c }
    }

    #[inline]
    pub fn symbol(&self) -> Option<Symbol> {
        match self {
            Self::Builtin(Builtin { s: WrappedDef::Symbol(s), .. }) => Some(*s),
            _ => None,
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
    pub c: &'a [Type],
}

#[macro_export]
macro_rules! function {
    ($f:expr) => {
        $crate::function!(@op; uses = [], $f)
    };

    (uses = [$($t:expr),*], $f:expr) => {
        $crate::function!(@op; uses = [$($t),*], $f)
    };

    (@ft; $f:expr) => {
        $crate::function::Function::Builtin($crate::function::Builtin::new($f))
    };

    // DEPRECATED
    (@op; uses = [$($t:expr),*], $f:expr) => {
        $crate::function::Function::Derived(::std::rc::Rc::new($crate::function::Derived {
            c: ::std::rc::Rc::new([$($t),*]),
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
            c: ::std::rc::Rc::new([]),
            f: ::std::rc::Rc::new($f),
            w: false,
            r: $crate::function::Rank { m: $rm, d: $rd },
        }), $crate::function::Rank { m: $rm, d: $rd })
    }};

    (uses = [$($t:expr),*], $rm:expr, $rd:expr, $f:expr) => {{
        $crate::function::Function::Derived(::std::rc::Rc::new($crate::function::Derived {
            c: ::std::rc::Rc::new([$($t),*]),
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
