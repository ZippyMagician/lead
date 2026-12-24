use crate::ffi::*;
use crate::function::{Opts, function};
use crate::types::Type;
use crate::types::list::List;
use crate::types::scalar;
use crate::utils;

use utils::error::{Status, err};

// Extern declaration of shared object library
pub(crate) fn extern_monad(a: List, _: &Opts) -> Status<List> {
    internal::load_library(a.as_str()?)?;
    Ok(List::empty())
}

pub(crate) fn extern_dyad(_: List, _: List, _: &Opts) -> Status<List> {
    err!(Argument, "'[]extern' supports only 1 arg.")
}

// Yields a function pointer to the specified external function symbol. Searches
// through all currently declared shared object libraries. Expects specific
// signature to be valid.
pub(crate) fn link_monad(a: Type, _: &Opts) -> Status<Type> {
    let sym = internal::link_symbol(a.as_list()?.as_str()?)?;
    Ok(function!(uses = [a.clone()], move |a, b, o| {
        internal::call_symbol(sym, None, o.a, a.to_list()?, b.map(|n| n.to_list()).transpose()?)
            .map(Type::from)
    })
    .into())
}

pub(crate) fn link_dyad(_: Type, _: Type, _: &Opts) -> Status<Type> {
    err!(Argument, "'[]link' supports only 1 arg.")
}

// Yields function pointer to specified foreign function. Similar to `[]link` in search path
pub(crate) fn foreign_monad(_: Type, _: &Opts) -> Status<Type> {
    err!(Argument, "'[]foreign' requires 2 args.")
}

pub(crate) fn foreign_dyad(a: Type, b: Type, o: &Opts) -> Status<Type> {
    let name = b.as_list()?.as_str()?;
    let (args, store) = match a.to_list()? {
        s @ List::String(_) => {
            let v = vec![scalar::boxed(o.a, s)?];
            let store =
                unsafe { crate::types::list::Array::alloc_iter(&[v.len()], v.iter().copied()) };
            (v, store.unwrap().into())
        }
        List::Boxes(b) => (b.list().to_vec(), Type::List(List::Boxes(b))),
        _ => return err!(Domain, "'[]foreign' left arg. must be [`C] or [`X]."),
    };

    let args = ExternTypes::from_strings(args)?;
    let sym = internal::link_symbol(&name)?;
    Ok(function!(uses = [store], move |a, b, o| {
        if b.is_some() {
            std::hint::cold_path();
            return err!(Argument, "Foreign functions only take 1 arg.");
        }
        internal::call_symbol(sym, Some(&args), o.a, a.to_list()?, None)
    })
    .into())
}
