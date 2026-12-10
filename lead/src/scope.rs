use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt::{self, Debug};
use std::rc::Rc;

use crate::function::Function;
use crate::types::Type;
use crate::types::list::List;
use crate::utils::Arena;
use crate::utils::error::{Status, err};

use rustc_hash::{FxHashMap, FxHashSet};

pub type Scope = Rc<RefCell<ScopeInternal>>;

pub fn new_scope() -> Scope {
    let internals = Rc::new(RefCell::new(Internals::new()));
    Rc::new(RefCell::new(ScopeInternal::new(internals)))
}

thread_local! {
    /// For leaking to static strs :-)
    static NAMES: RefCell<FxHashSet<&'static str>> = RefCell::new(FxHashSet::default());
    /// For `Guard`, used by `Callable`... ran into some annoying bugs with values being lost
    static MAPS: RefCell<Vec<FxHashMap<&'static str, Type>>> = const { RefCell::new(Vec::new()) };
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

    pub fn get_mut(&mut self, name: &str) -> Status<&mut Type> {
        self.env
            .get_mut(name)
            .ok_or_else(|| err!(Scope, format!("Could not find {name:?} in scope."); ?))
    }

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
        self.write_internal("I", Type::List(List::string(val))).unwrap();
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

#[derive(Clone, Debug, Default)]
pub(crate) struct Internals {
    map: FxHashMap<&'static str, Type>,
    uniq: FxHashSet<&'static str>,
}

#[allow(dead_code)]
impl Internals {
    #[inline]
    pub(crate) fn new() -> Self {
        let mut uniq = FxHashSet::default();
        let mut map = FxHashMap::default();
        // Instants
        #[cfg(not(feature = "wasm"))]
        {
            map.insert("I", List::empty().into()); // TODO: Initialize I
            uniq.insert("STDOUT");
        }
        let x: String = unsafe { crate::utils::BOXES }.iter().collect();
        let boxes = List::string(&x);
        map.insert("BOXC", boxes.into());
        map.insert("RANGEI", true.into());
        map.insert("IO", 0i64.into());

        // Functions
        #[cfg(feature = "ffi")]
        {
            uniq.insert("extern");
            uniq.insert("link");
            uniq.insert("foreign");
        }
        uniq.insert("time");
        uniq.insert("import");
        Self { map, uniq }
    }

    #[inline(always)]
    pub(crate) fn preprocess(&self, name: &str) -> bool {
        match name.as_bytes() {
            #[cfg(feature = "ffi")]
            b"extern" => true,
            #[cfg(feature = "ffi")]
            b"link" => true,
            #[cfg(feature = "ffi")]
            b"foreign" => true,
            _ => false,
        }
    }

    #[inline]
    pub(crate) fn has(&self, name: &str) -> bool {
        self.map.contains_key(name) || self.uniq.contains(name)
    }

    #[inline]
    pub(crate) fn is_instant(&self, name: &str) -> bool {
        self.map.get(name).is_some_and(|v| v.is_instant())
    }

    #[inline]
    pub(crate) fn get(&self, name: &str) -> Status<&Type> {
        self.map
            .get(name)
            .ok_or_else(|| err!(Scope, format!("Could not find {name:?} in scope."); ?))
    }

    // SAFETY: Assumes called checks ahead of time if it is instant
    #[inline]
    unsafe fn get_function(&self, name: &str) -> &Function {
        unsafe { self.map.get(name).unwrap().as_function_unchecked() }
    }

    #[inline]
    pub(crate) fn exec_internal(
        &self, name: &str, a: Type, b: Option<Type>, scope: &Scope, arena: &Arena,
    ) -> Status<Option<Type>> {
        match name.as_bytes() {
            // Import file from within lead's path
            b"import" => {
                let name = format!("{}", a.to_list()?);
                let contents = 'c: {
                    for (file, contents) in crate::IMPORTS {
                        if file == name {
                            break 'c Cow::Borrowed(contents);
                        }
                    }
                    Cow::Owned(std::fs::read_to_string(&name).map_err(
                        |_| err!(Scope, format!("File {name:?} not found to import."); ?),
                    )?)
                };
                let scope = new_scope();
                let mut l = crate::lex::Lexer::new(&contents);
                l.tokenize()?;
                let mut p = crate::parse::Parser::new(arena.clone(), scope.clone(), l.tokens());
                p.parse()?;
                let mut executor = crate::exec::Exec::new(arena.clone(), scope.clone());
                executor.silent = true;
                executor.exec(p.nodes())?;
                crate::types::map::Map::from_scope(scope).map(Type::Map).map(Some)
            }
            // Timing function, evaluates string input. Optional left arg is iterations
            b"time" => {
                use std::time::Instant;
                let iterations = b
                    .map(|n| -> Status<i64> {
                        Ok(n.as_list()?.listi()?.get(0).copied().unwrap_or(1))
                    })
                    .unwrap_or(Ok(1))? as usize;

                let line = format!("{a}");
                let mut times = Vec::with_capacity(iterations);
                let mut exec = crate::exec::Exec::new(arena.clone(), scope.clone());
                exec.silent = true;
                let mut l = crate::lex::Lexer::new(&line);
                l.tokenize()?;

                for _ in 0..iterations {
                    let t0 = Instant::now();
                    let mut p = crate::parse::Parser::new(arena.clone(), scope.clone(), l.tokens());
                    p.parse()?;
                    exec.exec(p.nodes())?;
                    let t1 = Instant::now();
                    times.push(t1 - t0);
                }

                let mut acc = times[0];
                for i in 1..iterations {
                    acc += times[i];
                }
                acc /= iterations as u32;
                Ok(Some(List::string(&format!("{acc:?}")).into()))
            }
            // Extern declaration of shared object library
            #[cfg(feature = "ffi")]
            b"extern" => {
                use std::path::{Path, absolute};
                if b.is_some() {
                    return crate::err!(Domain, "'[]extern' supports only 1 arg.");
                }
                let name = format!("{a}");
                let path = absolute(Path::new(&name)).unwrap();
                crate::ffi::internal::load_library(&path)?;
                Ok(None)
            }
            // Yields a function pointer to the specified external function symbol. Searches
            // through all currently declared shared object libraries. Expects specific
            // signature to be valid.
            #[cfg(feature = "ffi")]
            b"link" => {
                use crate::ffi::*;
                if b.is_some() {
                    return crate::err!(Domain, "'[]link' supports only 1 arg.");
                }
                let name = format!("{a}");
                let sym = internal::link_symbol(&name)?;
                let ar = arena.clone();
                Ok(Some(
                    crate::function!(move |a, b, _| {
                        internal::call_symbol(
                            sym.clone(),
                            None,
                            &ar,
                            a.to_list()?,
                            b.map(|n| n.to_list()).transpose()?,
                        )
                        .map(Type::from)
                    })
                    .into(),
                ))
            }
            #[cfg(feature = "ffi")]
            b"foreign" => {
                use crate::ffi::*;
                let Some(b) = b else {
                    return crate::err!(Domain, "'[]foreign' requires 2 args.");
                };

                let name = format!("{a}");
                let args = match b.to_list()? {
                    s @ List::String(_) => vec![crate::types::scalar::boxed(arena, s)?],
                    List::Boxes(b) => b.list().to_vec(),
                    _ => return err!(Domain, "'[]foreign' left arg. must be [`C] or [`X]."),
                };

                let args = ExternTypes::from_strings(args)?;
                let sym = internal::link_symbol(&name)?;
                let ar = arena.clone();
                Ok(Some(
                    crate::function!(move |a, b, _| {
                        if b.is_some() {
                            std::hint::cold_path();
                            return err!(Argument, "Foreign functions only take 1 arg.");
                        }
                        internal::call_symbol(sym.clone(), Some(&args), &ar, a.to_list()?, None)
                            .map(Type::from)
                    })
                    .into(),
                ))
            }
            #[cfg(not(feature = "wasm"))]
            b"STDOUT" => err!(Domain, format!("Cannot treat {name:?} as executable.")),
            b"RANGEI" | b"IO" => err!(Domain, format!("Cannot treat {name:?} as executable.")),
            _ => self
                .map
                .get(name)
                .unwrap()
                .clone()
                .to_function()?
                .call_fn(arena, scope, a, b)
                .map(Some),
        }
    }

    #[inline]
    pub(crate) fn get_internal_rangei(&self) -> bool {
        unsafe { self.map.get("RANGEI").unwrap().as_list_unchecked().listb_unchecked()[0] }
    }

    #[inline]
    pub(crate) fn get_internal_io(&self) -> i64 {
        unsafe {
            let n = self.map.get("IO").unwrap().as_list_unchecked().listi_unchecked()[0];
            std::hint::assert_unchecked(n >= 0);
            n
        }
    }

    #[inline]
    pub(crate) fn write_internal(&mut self, name: &str, v: Type) -> Status {
        if name.as_bytes() == b"BOXC" {
            let v = v.to_list()?;
            if v.len() != 11 && v.len() != 1 {
                return err!(Domain, "Invalid length for '[]BOXC', must be 1 or 11.");
            } else if v.get_type() != b'C' {
                return err!(Domain, "Invalid type assigned to '[]BOXC', must be [`C].");
            }
            use crate::utils::{BOXES, BOXES_BL, BOXES_BR, BOXES_TL, BOXES_TR};
            let s = str::from_utf8(unsafe { v.listc_unchecked() })?.chars();
            for (i, c) in (0..11).zip(s) {
                unsafe {
                    BOXES[i] = c;
                }
            }
            // Big box of nonsense
            unsafe {
                BOXES_TL = [
                    BOXES[0], BOXES[3], BOXES[0], BOXES[3], BOXES[0], BOXES[3], BOXES[0], BOXES[3],
                    BOXES[1], BOXES[4], BOXES[1], BOXES[4], BOXES[1], BOXES[4], BOXES[1], BOXES[4],
                ];
                BOXES_TR = [
                    BOXES[2], BOXES[5], BOXES[1], BOXES[4], BOXES[2], BOXES[5], BOXES[1], BOXES[4],
                    BOXES[2], BOXES[5], BOXES[1], BOXES[4], BOXES[2], BOXES[5], BOXES[1], BOXES[4],
                ];
                BOXES_BR = [
                    BOXES[8], BOXES[8], BOXES[7], BOXES[7], BOXES[5], BOXES[5], BOXES[4], BOXES[4],
                    BOXES[8], BOXES[8], BOXES[7], BOXES[7], BOXES[5], BOXES[5], BOXES[4], BOXES[4],
                ];
                BOXES_BL = [
                    BOXES[6], BOXES[6], BOXES[6], BOXES[6], BOXES[3], BOXES[3], BOXES[3], BOXES[3],
                    BOXES[7], BOXES[7], BOXES[7], BOXES[7], BOXES[4], BOXES[4], BOXES[4], BOXES[4],
                ];
            }
            self.map.insert("BOXC", v.into());

            return Ok(());
        } else if name.as_bytes() == b"STDOUT" {
            use std::io::Write;
            let mut stdout = std::io::stdout();
            write!(stdout, "{v}")?;
            return Ok(());
        } else if name.as_bytes() == b"RANGEI" {
            let v = v.as_list()?.is_truthy();
            self.map.insert("RANGEI", v.into());
            return Ok(());
        } else if name.as_bytes() == b"IO" {
            if !v.is_scalar() {
                return err!(Domain, "'[]IO' must be a scalar.");
            }
            let v = v.to_list()?.to_cast(b'I')?;
            if unsafe { v.listi_unchecked()[0] } < 0 {
                return err!(NaN, "'[]IO' must be a positive int.");
            }
            self.map.insert("IO", v.into());
            return Ok(());
        }

        if !self.map.contains_key(name) {
            return err!(Scope, format!("Internal '[]{name}' not found."));
        }

        self.map.insert(mstat(name), v);
        Ok(())
    }
}
