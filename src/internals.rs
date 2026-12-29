#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(feature = "file")]
pub mod fs;
pub mod util;

use std::io::{self, Write};

use crate::function::{Def, Function, FunctionDef, WrappedDef, function};
use crate::scope::mstat;
use crate::types::Type;
use crate::types::list::{List, lstr};
#[allow(unused_imports)]
use crate::types::map::map;
use crate::utils;

use utils::error::{Status, err};

use rustc_hash::FxHashMap;

#[derive(Clone, Debug, Default)]
#[repr(transparent)]
pub(crate) struct Internals {
    map: FxHashMap<&'static str, Type>,
}

#[allow(dead_code)]
impl Internals {
    #[inline]
    pub(crate) fn new() -> Self {
        let mut map = FxHashMap::default();
        // Instants
        #[cfg(not(feature = "wasm"))]
        {
            map.insert("I", lstr!("")); // TODO: Initialize I
        }
        let x: String = unsafe { crate::utils::BOXES }.iter().collect();
        let boxes = List::string(&x);
        map.insert("BOXC", boxes.into());
        map.insert("RANGEI", true.into());
        map.insert("IO", 0i64.into());

        // Maps
        #[cfg(feature = "file")]
        {
            map.insert(
                "Fs",
                Type::Map(map! {
                    // read/write default, opens descriptor / handle
                    "open" => function!(@ft; FTable::FsOpen).into();
                    // for closing descriptor / handle
                    "close" => function!(@ft; FTable::FsClose).into();
                    // seeks cursor position
                    "seek" => function!(@ft; FTable::FsSeek).into();
                    // optional byte count, can take direct file path
                    "read" => function!(@ft; FTable::FsRead).into();
                    // read lines
                    "lines" => function!(@ft; FTable::FsLines).into();
                    // can take direct file path
                    "write" => function!(@ft; FTable::FsWrite).into();
                }),
            );
        }
        map.insert(
            "Proc",
            Type::Map(map! {
                // program architecture
                "ARCH" => lstr!(std::env::consts::ARCH);
                // operating system
                "OS" => lstr!(std::env::consts::OS);
                // lead-core version
                "VERSION" => lstr!(crate::build::GIT_HASH.unwrap_or(crate::build::VERSION));
                // current process name
                "NAME" => lstr!("cli");
                // exec command
                #[cfg(not(target_arch = "wasm32"))]
                "exec" => function!(@ft; FTable::ProcExec).into();
            }),
        );

        // Functions
        #[cfg(feature = "ffi")]
        {
            // NOTE: This one has some code in `exec.rs` to drop the empty list it returns
            map.insert("extern", function!(@ft; FTable::FfiExtern).into());
            map.insert("link", function!(@ft; FTable::FfiLink).into());
            map.insert("foreign", function!(@ft; FTable::FfiForeign).into());
        }
        map.insert("time", function!(@ft; FTable::Time).into());
        map.insert("import", function!(@ft; FTable::Import).into());
        Self { map }
    }

    #[inline]
    pub(crate) fn has(&self, name: &str) -> bool {
        self.map.contains_key(name) || matches!(name, "STDOUT")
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

    #[inline]
    pub(crate) fn op_arity(&self, name: &str) -> Option<u8> {
        match self.map.get(name) {
            Some(Type::Function(f)) => f.op_arity(),
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn write_proc_name(&mut self, name: &str) {
        match self.map.get_mut("Proc") {
            Some(Type::Map(m)) => m.insert_static("NAME", lstr!(name)),
            _ => unreachable!("Interpreter bug @ lead_core::internals"),
        }
    }

    // SAFETY: Assumes called checks ahead of time if it is instant
    #[inline]
    pub(crate) unsafe fn get_function(&self, name: &str) -> &Function {
        unsafe { self.map.get(name).unwrap().as_function_unchecked() }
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
            let mut stdout = io::stdout();
            write!(stdout, "{v}")?;
            let _ = stdout.flush();
            return Ok(());
        } else if name.as_bytes() == b"RANGEI" {
            let v = v.as_list()?.is_truthy();
            self.map.insert("RANGEI", v.into());
            return Ok(());
        } else if name.as_bytes() == b"IO" {
            if !v.is_scalar() {
                return err!(Domain, "'[]IO' must be a scalar.");
            }
            let v = unsafe { v.to_list()?.to_cast_const::<i64>()? };
            if unsafe { *v.list().get_unchecked(0) } < 0 {
                return err!(NaN, "'[]IO' must be a positive int.");
            }
            self.map.insert("IO", Type::List(List::Integers(v)));
            return Ok(());
        }

        if !self.map.contains_key(name) {
            std::hint::cold_path();
            return err!(Scope, format!("Internal '[]{name}' not found."));
        }

        self.map.insert(mstat(name), v);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FTable {
    Time = 0,
    Import,
    
    #[cfg(not(target_arch = "wasm32"))]
    ProcExec,

    #[cfg(feature = "file")]
    FsOpen,
    #[cfg(feature = "file")]
    FsClose,
    #[cfg(feature = "file")]
    FsRead,
    #[cfg(feature = "file")]
    FsWrite,
    #[cfg(feature = "file")]
    FsSeek,
    #[cfg(feature = "file")]
    FsLines,

    #[cfg(feature = "ffi")]
    FfiExtern,
    #[cfg(feature = "ffi")]
    FfiLink,
    #[cfg(feature = "ffi")]
    FfiForeign,
}

impl Into<WrappedDef> for FTable {
    #[inline(always)]
    fn into(self) -> WrappedDef {
        WrappedDef::Interpreter(self)
    }
}

macro_rules! impl_ftable {
    ($($(#[$($t:tt)*])? $key:ident => ($name:expr, $monad:expr, $dyad:expr, $tag:ident));* $(;)?) => {
        impl FunctionDef for FTable {
            #[inline(always)]
            fn def(self) -> &'static Def {
                use $crate::function::*;
                const N: usize = const {
                    let mut s = 0;
                    $($(#[$($t)*])? { s += 1; })*
                    s
                };
                static DEFS: [$crate::function::Def; N] = const {
                    use std::mem::MaybeUninit;
                    let mut slots: [MaybeUninit<Def>; N] = [const { MaybeUninit::uninit() }; N];
                    $($(#[$($t)*])? {
                        let i = FTable::$key as usize;
                        slots[i] = const {
                            MaybeUninit::new(Def {
                                m: (MonadImpl::$tag($monad), 99),
                                d: (DyadImpl::$tag($dyad), [99, 99]),
                            })
                        };
                    })*
                    unsafe { std::mem::transmute(slots) }
                };
                unsafe { DEFS.get_unchecked(self as usize) }
            }

            #[inline]
            fn get_name(&self) -> &'static [u8] {
                match self {
                    $($(#[$($t)*])? Self::$key => $name),*,
                }
            }
        }
    };
}

impl_ftable! {
    Time => (b"[]time", util::time_monad, util::time_dyad, Nil);
    Import => (b"[]import", util::import_monad, util::import_dyad, General);

    #[cfg(not(target_arch = "wasm32"))]
    ProcExec => (b"[]Proc.exec", util::proc_exec, util::proc_exec_dyad, General);

    #[cfg(feature = "file")]
    FsOpen => (b"[]Fs.open", fs::open_monad, fs::open_dyad, Nil);
    #[cfg(feature = "file")]
    FsClose => (b"[]Fs.close", fs::close_monad, fs::close_dyad, Nil);
    #[cfg(feature = "file")]
    FsRead => (b"[]Fs.read", fs::read_monad, fs::read_dyad, Nil);
    #[cfg(feature = "file")]
    FsSeek => (b"[]Fs.seek", fs::seek_monad, fs::seek_dyad, Nil);
    #[cfg(feature = "file")]
    FsLines => (b"[]Fs.lines", fs::lines_monad, fs::lines_dyad, Nil);
    #[cfg(feature = "file")]
    FsWrite => (b"[]Fs.write", fs::write_monad, fs::write_dyad, General);

    #[cfg(feature = "ffi")]
    FfiExtern => (b"[]extern", ffi::extern_monad, ffi::extern_dyad, Nil);
    #[cfg(feature = "ffi")]
    FfiLink => (b"[]link", ffi::link_monad, ffi::link_dyad, General);
    #[cfg(feature = "ffi")]
    FfiForeign => (b"[]foreign", ffi::foreign_monad, ffi::foreign_dyad, General);
}
