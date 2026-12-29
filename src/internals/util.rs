use std::borrow::Cow;
use std::fs::read_to_string;
use std::time::Instant;

use crate::exec::Exec;
use crate::function::Opts;
use crate::lex::Lexer;
use crate::parse::Parser;
use crate::scope::ScopeInternal;
use crate::types::Type;
use crate::types::list::List;
use crate::types::map::Map;
use crate::utils;

use utils::error::{Status, err};

// Import file from within lead's path
pub(crate) fn import_monad(a: Type, o: &Opts) -> Status<Type> {
    let name = a.as_list()?.as_str()?;
    let contents = 'c: {
        for (file, contents) in crate::build::IMPORTS {
            if file == name {
                break 'c Cow::Borrowed(contents);
            }
        }
        Cow::Owned(
            read_to_string(name)
                .map_err(|_| err!(Scope, format!("File {name:?} not found to import."); ?))?,
        )
    };
    let scope = ScopeInternal::child(o.s.clone());
    scope.borrow_mut().mutate_parent = false;

    let mut l = Lexer::new(&contents);
    l.tokenize()?;
    let mut p = Parser::new(o.a.clone(), scope.clone(), l.tokens());
    p.parse()?;
    let mut executor = Exec::new(o.a.clone(), scope.clone());
    executor.silent = true;
    executor.no_gc = true;
    executor.exec(p.borrow_nodes())?;
    Map::from_scope(scope).map(Type::Map)
}

pub(crate) fn import_dyad(a: Type, _: Type, o: &Opts) -> Status<Type> {
    import_monad(a, o)
}

// Timing function, evaluates string input. Optional left arg is iterations
// Reuses buffers from previous iterations, which is similar to how parsing
// speed will be for a long program. NOTE: Maybe add a separate function that
// doesn't reuse `Parser` and `Exec`, i.e. runs full lex -> exec in each iter?
#[inline]
fn time(a: List, iterations: usize, o: &Opts) -> Status<List> {
    let line = a.as_str()?;
    let mut times = Vec::with_capacity(iterations);
    let mut l = crate::lex::Lexer::new(&line);
    l.tokenize()?;
    let mut p = crate::parse::Parser::new(o.a.clone(), o.s.clone(), &[]);
    let mut exec = crate::exec::Exec::new(o.a.clone(), o.s.clone());
    exec.silent = true;
    exec.no_gc = true;

    for _ in 0..iterations {
        let t0 = Instant::now();
        p.reset_with(l.tokens());
        p.parse()?;
        exec.exec(p.borrow_nodes())?;
        let t1 = Instant::now();
        times.push(t1 - t0);
    }

    let mut acc = times[0];
    for i in 1..iterations {
        acc += times[i];
    }
    acc /= iterations as u32;
    Ok(List::string(&format!("{acc:?}")))
}

pub(crate) fn time_monad(a: List, o: &Opts) -> Status<List> {
    time(a, 1, o)
}

pub(crate) fn time_dyad(a: List, b: List, o: &Opts) -> Status<List> {
    let Ok([iterations]) = a.listi() else {
        return err!(Value, "'[]time' invalid integer provided for iteration count.");
    };

    match iterations {
        it @ 1.. => time(b, *it as usize, o),
        _ => err!(Value, "'[]time' iteration count must be positive."),
    }
}
