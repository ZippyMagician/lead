extern crate libloading;

use std::ffi::*;
use std::path::{Path, absolute};
use std::sync::RwLock;

use super::*;
use crate::types::Type as LeadType;
use crate::types::list::List;
use crate::utils::Arena;
use crate::utils::error::{Error, Status, err};

use libffi::low::CodePtr;
use libffi::middle::*;
use libloading::Library;

pub(crate) static CTX_LIBS: RwLock<Vec<Library>> = const { RwLock::new(Vec::new()) };

pub(crate) fn load_library(lib: &str) -> Status {
    let mut lock = CTX_LIBS
        .write()
        .ok()
        .ok_or_else(|| err!(Internal, "Failed to acquire shared libraries"; ?))?;
    unsafe {
        match Library::new(lib) {
            Ok(lib) => lock.push(lib),
            Err(_) => {
                let path = Path::new(lib);
                // dlopen follows symlinks already, so no need to `Path::canonicalize`. Anyways,
                // apparently the windows version has issues with some programs.
                lock.push(Library::new(absolute(path)?)?);
            }
        }
    }
    drop(lock);
    Ok(())
}

pub(crate) fn link_symbol(name: &str) -> Status<CodePtr> {
    let lock = CTX_LIBS
        .read()
        .ok()
        .ok_or_else(|| err!(Internal, "Failed to acquire shared libraries"; ?))?;
    let mut res = None;
    'inner: for lib in lock.iter() {
        unsafe {
            if let Ok(sym) = lib.get::<unsafe extern "C" fn()>(name.as_bytes()) {
                res = Some(CodePtr::from_fun(*sym));
                break 'inner;
            }
        }
    }

    drop(lock);
    res.ok_or_else(
        || err!(Scope, format!("Could not find symbol {name:?} in external libraries."); ?),
    )
}

pub unsafe fn call(cif: &Cif, fun: CodePtr, args: &[Arg], result_size: usize) -> Vec<u8> {
    let mut result = vec![0; result_size];
    unsafe {
        libffi::raw::ffi_call(
            cif.as_raw_ptr(),
            Some(*fun.as_safe_fun()),
            result.as_mut_ptr() as *mut c_void,
            args.as_ptr() as *mut *mut c_void,
        )
    };
    result
}

#[inline]
fn call_symbol_lead(symbol: CodePtr, arena: &Arena, a: List, b: Option<List>) -> Status<List> {
    let mut window1 = Window::create(&a)?;
    let mut w;
    let window2 = match &b {
        Some(b) => {
            w = Window::create(b)?;
            &mut w
        }
        None => std::ptr::null_mut(),
    };

    unsafe {
        // eprintln!("w1={:p} w2={:p} w1.i={:p} w1.r={:p} w2.i={:p}",
        //     &window1, &window2, window1.i, window1.r, (*window2).i);
        let return_value;
        let caller: unsafe extern "C" fn(*mut Window, *mut Window) -> Window =
            std::mem::transmute(symbol.0);
        let res = caller(&mut window1, window2);
        return_value = res.list(arena);
        // Window and List will both drop at the end of the scope.
        return return_value;
    }
}

#[inline]
pub(crate) fn call_symbol(
    symbol: CodePtr, vars: Option<&[ExternTypes]>, arena: &Arena, a: List, b: Option<List>,
) -> Status<LeadType> {
    let Some(vars) = vars else {
        return call_symbol_lead(symbol, arena, a, b).map(LeadType::List);
    };

    let Some((return_type, args)) = vars.split_first() else {
        return err!(Domain, "'[]foreign' missing return type.");
    };

    let cif = Cif::new(args.iter().map(ExternTypes::get_type), return_type.get_type());

    let passed: &[Boxed] = if let List::Boxes(b) = &a {
        b.list()
    } else if !a.is_empty() {
        &[scalar::boxed(arena, a)?]
    } else {
        &[]
    };
    let owned_args = ExternTypes::parse_types(&args, passed)?;
    let args: Vec<Arg> = owned_args.iter().map(OwnedArg::as_arg).collect();
    let ret = unsafe { call(&cif, symbol, &args, return_type.get_size()) };

    match unraw(return_type, &ret) {
        Ok(arg) => Ok(arg.into_inner()),
        Err(e) => Err(e),
    }
}

#[inline]
fn unraw(ret: &ExternTypes, repr: &[u8]) -> Status<OwnedArg> {
    use ExternTypes::*;
    macro_rules! value {
        ($c_ty:ty $(, $into:ty)?) => {
            <$c_ty>::from_ne_bytes(repr.try_into().map_err(|_| err!(Value, "repr slice is the same size as the type"; ?))?) $(as $into)?
        };
    }
    Ok(match ret {
        C_INT8 => OwnedArg::I64(value!(c_char, i64)),
        C_INT16 => OwnedArg::I64(value!(c_short, i64)),
        C_INT32 => OwnedArg::I64(value!(c_int, i64)),
        C_INT64 => OwnedArg::I64(value!(c_long, i64)),
        C_UINT8 => OwnedArg::I64(value!(c_uchar, i64)),
        C_UINT16 => OwnedArg::I64(value!(c_ushort, i64)),
        C_UINT32 => OwnedArg::I64(value!(c_uint, i64)),
        C_UINT64 => OwnedArg::I64(value!(c_ulong, i64)),
        C_FLOAT => OwnedArg::F64(value!(c_float, f64)),
        C_DOUBLE => OwnedArg::F64(value!(c_double, f64)),
        C_BOOL => OwnedArg::Bool(value!(u8).to_bool()?),
        C_CHAR => OwnedArg::Char(value!(c_uchar, u8)),
        C_STR => {
            let p = value!(usize, *const c_char);
            OwnedArg::Str(unsafe { CStr::from_ptr(p).to_owned() }, p as *const u8)
        }
        C_VOID => OwnedArg::Void,
    })
}

impl From<libloading::Error> for Error {
    fn from(f: libloading::Error) -> Self {
        Self::Internal(format!("{f}").into())
    }
}
