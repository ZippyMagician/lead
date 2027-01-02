use std::rc::Rc;

use crate::function::{Callable, Function, Rank, function};
use crate::lex::{Tag, Token};
use crate::parse::{AccessorHead, Assignment, Node, OpHead};
use crate::scope::Scope;
use crate::types::Type;
use crate::types::list::{List, lstr};
use crate::types::map;
use crate::utils::error::{Error, Status, err};
use crate::utils::{self, Arena};

use smallvec::{SmallVec, smallvec};

pub struct Exec {
    scope: Scope,
    arena: Arena,

    pub silent: bool,
    pub(crate) block: bool,
    pub(crate) no_gc: bool,
    pub(crate) reference: Option<(Rc<Callable>, Rank)>,
    pub right: Option<Type>,
}

impl Exec {
    #[inline]
    pub fn new(arena: Arena, scope: Scope) -> Self {
        Self {
            scope,
            arena: arena,
            silent: false,
            block: false,
            no_gc: false,
            reference: None,
            right: None,
        }
    }

    #[inline]
    pub fn new_imm(arena: Arena, scope: Scope) -> Self {
        Self {
            scope,
            arena: arena,
            silent: false,
            block: true,
            no_gc: true, // blocks don't gc
            reference: None,
            right: None,
        }
    }

    #[inline]
    pub fn pass_reference(&mut self, v: Rc<Callable>, r: Rank) {
        self.reference = Some((v, r));
    }

    #[inline]
    pub(crate) fn run_gc(&self) {
        let mut a = self.arena.borrow_mut();
        if !self.no_gc && a.should_collect() {
            let trace = a.build_trace(self.scope.borrow().get_inner());
            a.collect(trace);
        }
    }

    pub fn exec<'a>(&mut self, node_lines: &[Node<'a>]) -> Status {
        for line in node_lines.split(|n| matches!(n, Node::Line)) {
            self.exec_line(line)?;
            if !self.block
                && !self.silent
                && let Some(v) = self.right.take()
                && !v.is_empty_strict()
            {
                utils::check_utf8(&v)?;
                println!("{}", v);
            } else {
                // NOTE: this is faster then taking the option first
                self.right = None;
            }
        }
        self.run_gc();
        Ok(())
    }

    #[cfg(feature = "wasm")]
    pub fn exec_wasm_cli<'a>(&mut self, line: &[Node<'a>]) -> Status<String> {
        let mut s = String::new();
        self.exec_line(line)?;
        if let Some(v) = self.right.take() {
            utils::check_utf8(&v)?;
            s.push_str(&format!("{v}"));
        }

        self.run_gc();
        return Ok(s);
    }

    #[cfg(feature = "wasm")]
    pub fn exec_wasm<'a>(&mut self, node_lines: &[Node<'a>]) -> Status<String> {
        let mut s = String::new();
        for line in node_lines.split(|n| matches!(n, Node::Line)) {
            self.exec_line(line)?;
            if let Some(v) = self.right.take()
                && !v.is_empty_strict()
            {
                utils::check_utf8(&v)?;
                s.push_str(&format!("{v}"));
                s.push('\n');
            }
        }

        self.run_gc();
        Ok(s)
    }

    pub fn exec_block(&mut self, body: &[Node<'static>]) -> Status {
        for chunk in body.split(|n| matches!(n, Node::Line)) {
            self.exec_line(chunk)?;
        }
        Ok(())
    }

    #[inline(always)]
    fn store(&mut self, v: Type) {
        // NOTE: Could check if self.right is already set and throw and error,
        // but this adds a bit of overhead, and the check itself isn't *really*
        // neccessary in my opinion.
        self.right = Some(v);
    }

    #[inline]
    fn exec_line<'a>(&mut self, line: &[Node<'a>]) -> Status {
        if line.is_empty() {
            return Ok(());
        }
        use Node::*;

        let mut i = line.len() - 1;
        loop {
            match unsafe { line.get_unchecked(i) } {
                Type(t) => self.store(t.clone()),
                Literal(l) => {
                    let t = self.exec_literal(l, line, &mut i)?;
                    self.store(t);
                }
                LiteralInternal(l) => {
                    let t = self.exec_internal(l, line, &mut i)?;
                    if let Some(t) = t {
                        self.store(t);
                    }
                }
                Tag(t) => self.exec_tag(t, line, &mut i)?,
                Function(f) => {
                    let t = self.exec_function(&f, line, &mut i)?;
                    self.store(t);
                }
                BlockOpL => {
                    let t = self.operand(true)?;
                    let t = if t.is_function() {
                        let f = unsafe { t.as_function_unchecked() };
                        self.exec_function(f, line, &mut i)?
                    } else {
                        t
                    };
                    self.store(t);
                }
                BlockOpR => {
                    let t = self.operand(false)?;
                    let t = if t.is_function() {
                        let f = unsafe { t.as_function_unchecked() };
                        self.exec_function(f, line, &mut i)?
                    } else {
                        t
                    };
                    self.store(t);
                }
                Op(o, l, r) => {
                    let op = self.exec_operator(o, l.as_ref(), r.as_ref().map(|r| r.as_ref()))?;
                    let t = self.exec_function(&op, line, &mut i)?;
                    self.store(t);
                }
                Assign { head, body, global } => self.exec_assignment(
                    head,
                    body,
                    *global,
                    i > 0 && !utils::is_instant(&line[i - 1], &self.scope),
                )?,
                If { cond, body, otherwise } => {
                    let t = self.exec_if(cond, body, otherwise, line, &mut i)?;
                    self.store(t);
                }
                n @ Group(_) if utils::is_instant(&n, &self.scope) => {
                    let t = self.exec_instant(n)?;
                    self.store(t);
                }
                Group(g) => {
                    let train = self.exec_train(g)?;
                    let t = self.exec_function(&train, line, &mut i)?;
                    self.store(t);
                }
                n @ Map(_) => self.right = Some(self.exec_instant(n)?),
                n @ Accessor(_, _) if utils::is_instant(&n, &self.scope) => {
                    let t = self.exec_instant(n)?;
                    self.store(t);
                }
                Accessor(head, body) => {
                    let sc = self.scope.clone();
                    let s = sc.borrow();
                    let t = match head {
                        AccessorHead::Literal(head) => s.with(head, |m| {
                            self.exec_function(
                                m.as_map()?.get_into(&body[0], &body[1..])?.as_function()?,
                                line,
                                &mut i,
                            )
                        }).ok_or_else(|| err!(Scope, format!("Could not find value {head:?} in scope."); ?))?,
                        AccessorHead::Internal(head) => self.exec_function(
                            s.internals.borrow().get(head)?.as_map()?.get_into(&body[0], &body[1..])?.as_function()?,
                            line,
                            &mut i,
                        ),
                    }?;
                    self.store(t);
                }
                #[cfg(feature = "wasm")]
                Line => {
                    if self.block {
                        self.right = None;
                    }
                }
                #[cfg(not(feature = "wasm"))]
                Line => {
                    if !self.block {
                        return err!(Internal, "Unexpected node in line");
                    }
                    // On second thought, blocks shouldn't drop values
                    // self.right = None;
                }
                MonadicOp(_) | DyadicOp(_) => {
                    return err!(Syntax, "Missing operator parameter.");
                }
                node => return err!(Internal, format!("TODO: Execute node {node:?}.")),
            }

            if i == 0 {
                break;
            } else {
                i -= 1;
            }
        }
        Ok(())
    }

    #[inline]
    fn exec_instant_slice<'a>(&mut self, nodes: &[Node<'a>]) -> Status<Type> {
        self.exec_line(nodes)?;
        Ok(self.right.take().unwrap_or_else(|| List::empty().into()))
    }

    #[inline]
    fn exec_instant<'a>(&mut self, node: &Node<'a>) -> Status<Type> {
        use Node::*;

        match node {
            Type(t) => Ok(t.clone()),
            Literal(l) => self.scope.borrow().get(l),
            LiteralInternal(s) => self.scope.borrow().internals.borrow().get(s).cloned(),
            Assign { head, body, global } => {
                let list = self.exec_instant_slice(body)?;
                self.exec_instant_assignment(head, list.clone(), *global)?;
                Ok(list)
            }
            Group(body) if body.is_empty() => Ok(List::empty().into()),
            Group(body) => {
                let r = self.right.take();
                let out = self.exec_instant_slice(body)?;
                self.right = r;
                Ok(out)
            }
            If { cond, body, otherwise } => {
                let prev = self.right.take();
                let list = self.exec_instant(cond.as_ref())?.to_list()?;
                if list.is_truthy() {
                    self.exec_line(body)?;
                } else {
                    self.exec_line(otherwise)?;
                }
                let res = self.right.take();
                self.right = prev;
                Ok(res.ok_or_else(|| err!(Value, "If statement did not yield value."; ?))?)
            }
            Map(m) => {
                let mut map = map::Map::new();
                for (key, value) in m {
                    if utils::is_instant(value, &self.scope) {
                        map.insert(key, self.exec_instant(value)?);
                    } else if let Node::Group(g) = value {
                        map.insert_function(key, self.exec_train(g)?)?;
                    } else {
                        // FIXME: Could be better
                        map.insert_function(key, self.exec_train(&[value.clone()])?)?;
                    }
                }
                Ok(map.into())
            }
            Accessor(AccessorHead::Literal(head), body) => {
                let s = self.scope.borrow();
                s.with(head, |m| m.as_map()?.get_into(&body[0], &body[1..]).cloned())
                    .ok_or_else(|| err!(Scope, format!("Literal {head:?} not defined."); ?))?
            }
            Accessor(AccessorHead::Internal(head), body) => {
                let s = self.scope.borrow();
                s.internals.borrow().get(head)?.as_map()?.get_into(&body[0], &body[1..]).cloned()
            }
            _ => unreachable!(),
        }
    }

    fn exec_instant_assignment<'a>(
        &mut self, acc: &Assignment<'a>, list: Type, is_global: bool,
    ) -> Status {
        if let Assignment::Literal(head) = &acc {
            self.scope.borrow_mut().set_g(head, list, is_global);
            Ok(())
        } else if let Assignment::Accessor(AccessorHead::Literal(head), body) = &acc {
            let mut sc = self.scope.borrow_mut();
            if is_global {
                sc.with_mut(head, |m| {
                    let m = m.as_map_mut()?;
                    let last = if body.len() == 1 {
                        m
                    } else {
                        m.get_into_mut(&body[0], &body[1..body.len() - 1])?.as_map_mut()?
                    };
                    last.insert(body.last().unwrap(), list);
                    Ok::<(), Error>(())
                })
                .ok_or_else(|| err!(Scope, format!("Literal '{head}' not found."); ?))??;
            } else {
                let m = sc.get_mut(head)?.as_map_mut()?;
                let last = if body.len() == 1 {
                    m
                } else {
                    m.get_into_mut(&body[0], &body[1..body.len() - 1])?.as_map_mut()?
                };
                last.insert(body.last().unwrap(), list);
            }
            Ok(())
        } else if let Assignment::Internal(head) = &acc {
            let sc = self.scope.borrow_mut();
            let mut it = sc.internals.borrow_mut();
            it.write_internal(head, list.into())
        } else if let Assignment::Destruct(names) = &acc
            && list.is_map()
        {
            let mut sc = self.scope.borrow_mut();
            let map = unsafe { list.to_map_unchecked() };

            // ```
            // [:] :: []import '..'
            // ```
            // assigns each key to global scope
            if names.is_empty() {
                std::hint::cold_path();
                for (key, value) in map.internal {
                    sc.set_g(key, value, is_global);
                }
                return Ok(());
            }

            for name in names {
                if *name == "" {
                    continue;
                }

                let t = map.get(name).cloned()?;
                sc.set_g(name, t, is_global);
            }
            Ok(())
        } else if let Assignment::Destruct(names) = &acc {
            let mut sc = self.scope.borrow_mut();
            let list = list
                .to_list()
                .map_err(|_| err!(Value, "Cannot destructure a non-list type."; ?))?;
            if list.is_empty() || list.is_scalar() && names.len() > 1 {
                std::hint::cold_path();
                return err!(
                    Value,
                    format!("Cannot destructure:\n{list}\n:into {} values", names.len())
                );
            }

            let (mut leading, [trail]) = list.rank().split_at(list.dims() - 1) else {
                unreachable!()
            };
            let lead = leading.iter().product::<usize>().max(1);
            if lead == 1 {
                leading = &[1];
            }
            if names.len() > *trail {
                std::hint::cold_path();
                return err!(
                    Value,
                    format!("Cannot destructure:\n{list}\n:into {} values", names.len())
                );
            }

            // For a row
            if list.dims() == 1 {
                let mut i = 0;
                for (j, name) in names.iter().enumerate() {
                    if *name == "" {
                        i += 1;
                        continue;
                    }
                    let l = if j == names.len() - 1 {
                        list.sliced(i, list.len(), &[list.len() - j])
                    } else {
                        list.sliced(i, i + 1, &[1])
                    };
                    sc.set_g(name, Type::List(l), is_global);
                    i += 1;
                }
                return Ok(());
            }

            let mut i = 0;
            for (j, name) in names.iter().enumerate() {
                if *name == "" {
                    i += lead;
                    continue;
                }
                if j == names.len() - 1 {
                    let mut s: SmallVec<[usize; 2]> = SmallVec::from_slice(leading);
                    if lead > j + 1 {
                        s.push(lead - j);
                    }
                    let rest = list.sliced(i, list.len(), &s);
                    sc.set_g(name, Type::List(rest), is_global);
                    break;
                }

                let slice = list.sliced(i, i + lead, leading);
                sc.set_g(name, Type::List(slice), is_global);
                i += lead;
            }

            Ok(())
        } else {
            err!(Domain, "Assignment to internal maps is forbidden.")
        }
    }

    #[inline]
    fn exec_literal<'a>(
        &mut self, name: &'a str, list: &[Node<'a>], i: &mut usize,
    ) -> Status<Type> {
        if self.block && name == "v" {
            if self.right.is_none() {
                let (v, r) = self.reference.as_ref().unwrap();
                return Ok(Type::Function(Function::Callable(v.clone(), *r)));
                // return err!(Argument, "Missing argument for 'v'.");
            }
            let mut left = None;
            let right = self.right.take().unwrap();
            if *i > 0 && utils::is_instant(&list[*i - 1], &self.scope) {
                left = Some(self.exec_instant(&list[*i - 1])?);
                *i -= 1;
            }
            /*if *i == 0 {
                let mut sc = s.borrow_mut();
                // TODO: Check for maps, support alternate calls for blocks
                if let Some(left) = left {
                    sc.set_instant("x", left.to_list()?);
                }
                sc.set_instant("y", right.to_list()?);
                *list = self.reference.as_ref().unwrap().clone();
                *i = list.len();
                Ok(List::empty().into())
            } else*/
            {
                let (v, r) = self.reference.as_ref().unwrap();
                // TODO: Check for maps, support alternate calls for blocks
                if let Some(left) = left {
                    v.dyadic_callr(&self.arena, &self.scope, *r, left, right).map(Type::from)
                } else {
                    v.monadic_callr(&self.arena, &self.scope, *r, right).map(Type::from)
                }
            }
        } else {
            let typ = self.scope.borrow().get(name)?;
            if typ.is_function() {
                let f = unsafe { typ.as_function_unchecked() };
                self.exec_function(f, list, i)
            } else {
                Ok(typ)
            }
        }
    }

    #[inline]
    fn exec_internal<'a>(
        &mut self, name: &'a str, list: &[Node<'a>], i: &mut usize,
    ) -> Status<Option<Type>> {
        let s = self.scope.clone();
        let sc = s.borrow();
        let itc = sc.internals.clone();
        let it = itc.borrow();
        drop(sc);
        if !it.has(name) {
            drop(it);
            return err!(Scope, format!("Internal '[]{name}' not does exist."));
        }

        if it.is_instant(name) {
            Ok(Some(it.get(name)?.clone()))
        } else {
            if self.right.is_none() {
                return Ok(Some(unsafe { it.get_function(name).clone().into() }));
                // return err!(Argument, format!("Missing argument for '[]{name}'."));
            }
            let right = self.right.take().unwrap();
            let f = unsafe { it.get_function(name).clone() };
            drop(it);
            if *i > 0 && utils::is_instant(&list[*i - 1], &self.scope) {
                let left = self.exec_instant(&list[*i - 1])?;
                *i -= 1;
                f.dyadic_call(&self.arena, &self.scope, left, right).map(Some)
            } else {
                f.monadic_call(&self.arena, &self.scope, right).map(Some)
            }
        }
    }

    // TODO: Maybe split `Callable` separately
    #[inline]
    fn exec_function<'a>(
        &mut self, f: &Function, line: &[Node<'a>], i: &mut usize,
    ) -> Status<Type> {
        if self.right.is_none() {
            return Ok(Type::Function(f.clone()));
            // return err!(Argument, "Missing argument for function.");
        }
        let right = self.right.take().unwrap();
        // TODO: Check is value is map, support alternate block calls
        if *i > 0 && utils::is_instant(&line[*i - 1], &self.scope) {
            let left = self.exec_instant(&line[*i - 1])?;
            *i -= 1;
            f.dyadic_call(&self.arena, &self.scope, left, right).map(Type::from)
        } else {
            f.monadic_call(&self.arena, &self.scope, right).map(Type::from)
        }
    }

    fn operand(&self, left: bool) -> Status<Type> {
        let (c, _) = self
            .reference
            .as_ref()
            .ok_or_else(|| err!(Domain, "Use of reserved keyword 'xx'/'yy'."; ?))?;
        let o = c.o.as_ref().ok_or_else(|| err!(Domain, "Missing operand(s) for block."; ?))?;
        if left {
            Ok(o.l.clone())
        } else {
            o.r.clone().ok_or_else(|| err!(Domain, "Missing right operand 'yy' for block."; ?))
        }
    }

    #[inline]
    fn exec_operator<'a>(
        &mut self, o: &OpHead, l: &Node<'a>, r: Option<&Node<'a>>,
    ) -> Status<Function> {
        let l = self.maybe_instant(l)?;
        let r = r.map_or(Ok(None), |n| self.maybe_instant(n).map(Some))?;

        match o {
            OpHead::Operator(o) => o.getop(l, r, &self.arena, &self.scope),
            OpHead::Callable(c) => Ok(c.bind(l, r)),
            OpHead::Assigned(Assignment::Literal(lit)) => {
                let c = self
                    .scope
                    .borrow()
                    .with(lit, |t| match t {
                        Type::Function(Function::Callable(c, _)) => Some(c.clone()),
                        _ => None,
                    })
                    .flatten()
                    .ok_or_else(
                        || err!(Internal, "Interpreter bug @ exec.rs, Exec::exec_operator"; ?),
                    )?;
                Ok(c.bind(l, r))
            }
            OpHead::Assigned(Assignment::Internal(i)) => {
                let s = self.scope.borrow();
                let it = s.internals.borrow();
                let Ok(Type::Function(Function::Callable(c, _))) = it.get(i) else {
                    return err!(Internal, "Interpreter bug @ exec.rs, Exec::exec_operator.");
                };
                Ok(c.bind(l, r))
            }
            OpHead::Assigned(Assignment::Accessor(head, body)) => {
                let s = self.scope.borrow();
                match head {
                    AccessorHead::Literal(lit) => {
                        let c = s.with(lit, |t| match t.as_map().ok()?.get_into(&body[0], &body[1..]) {
                            Ok(Type::Function(Function::Callable(c, _))) => Some(c.clone()),
                            _ => None,
                        })
                        .flatten()
                        .ok_or_else(|| err!(Internal, "Interpreter bug @ exec.rs, Exec::exec_operator"; ?))?;
                        Ok(c.bind(l, r))
                    }
                    AccessorHead::Internal(i) => {
                        let it = s.internals.borrow();
                        let map = it.get(i)?.as_map()?;
                        let Ok(Type::Function(Function::Callable(c, _))) =
                            map.get_into(&body[0], &body[1..])
                        else {
                            return err!(
                                Internal,
                                "Interpreter bug @ exec.rs, Exec::exec_operator."
                            );
                        };
                        Ok(c.bind(l, r))
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    #[inline]
    pub(crate) fn exec_train<'a>(&mut self, g: &[Node<'a>]) -> Status<Function> {
        if g.is_empty() {
            return Ok(Function::scalar(Type::List(List::empty())));
        }
        let mut has_colon = false;
        let end = if matches!(&g[0], Node::Colon) {
            has_colon = true;
            1
        } else {
            0
        };

        let mut build: SmallVec<[Function; 3]> = smallvec![];
        let mut i = g.len() - 1;
        loop {
            let n = unsafe { g.get_unchecked(i) };
            let f: Function;
            // I don't have to check for operators since these are only stored for now
            if utils::is_instant(&n, &self.scope) {
                let top = build.pop().unwrap();
                let left = self.exec_instant(n)?;
                if build.is_empty() {
                    build.push(function!(uses = [left, top.into()], |a, b, o| unsafe {
                        crate::check!(o.c.len() == 2);
                        let top = o.c[1].as_function_unchecked();
                        top.dyadic_call(o.a, o.s, o.c[0].clone(), b.unwrap_or(a))
                    }));
                } else {
                    let rightfn = build.pop().unwrap();
                    build.push(function!(
                        uses = [left, top.into(), rightfn.into()],
                        |a, b, o| unsafe {
                            crate::check!(o.c.len() == 3);
                            let top = o.c[1].as_function_unchecked();
                            let rightfn = o.c[2].as_function_unchecked();
                            top.dyadic_call(
                                o.a,
                                o.s,
                                o.c[0].clone(),
                                rightfn.call_fn(o.a, o.s, a, b)?,
                            )
                        }
                    ));
                }

                if i == end {
                    break;
                }
                i -= 1;
                continue;
            } else if let Node::Function(func) = n {
                f = func.clone();
            } else if let Node::Op(o, l, r) = n {
                f = self.exec_operator(o, l.as_ref(), r.as_ref().map(|r| r.as_ref()))?;
            } else if let Node::Literal(n) = n {
                if self.block && *n == "v" {
                    let (v, r) = self.reference.as_ref().unwrap();
                    f = Function::Callable(v.clone(), *r);
                } else {
                    f = self.scope.borrow().get(n)?.to_function()?;
                }
            } else if matches!(n, Node::BlockOpL) {
                let (v, _) = self
                    .reference
                    .as_ref()
                    .ok_or_else(|| err!(Domain, "Use of reserved keyword 'xx'."; ?))?;
                f = v.o.as_ref().unwrap().l.as_function()?.clone();
            } else if matches!(n, Node::BlockOpR) {
                let (v, _) = self
                    .reference
                    .as_ref()
                    .ok_or_else(|| err!(Domain, "Use of reserved keyword 'yy'."; ?))?;
                f = v.o.as_ref().unwrap().r.as_ref().unwrap().as_function()?.clone();
            } else if let Node::LiteralInternal(s) = n {
                f = self.scope.borrow().internals.borrow().get(s)?.as_function()?.clone();
            } else if let Node::Group(g) = n {
                f = self.exec_train(g)?;
            } else if let Node::Accessor(AccessorHead::Literal(head), body) = n {
                let s = self.scope.borrow();
                let map = s.get(head)?.to_map()?;
                f = map.get_into(&body[0], &body[1..])?.as_function()?.clone();
            } else if let Node::Accessor(AccessorHead::Internal(head), body) = n {
                let s = self.scope.borrow();
                let it = s.internals.borrow();
                let map = it.get(head)?.as_map()?;
                f = map.get_into(&body[0], &body[1..])?.as_function()?.clone();
            } else {
                return err!(Syntax, "Unexpected node in train");
            }

            if has_colon {
                if build.is_empty() || i > end && utils::is_instant(&g[i - 1], &self.scope) {
                    build.push(f);
                } else {
                    let g = build.pop().unwrap();
                    build.push(function!(uses = [f.into(), g.into()], |a, b, o| unsafe {
                        crate::check!(o.c.len() == 2);
                        let f = o.c[0].as_function_unchecked();
                        let g = o.c[1].as_function_unchecked();
                        f.monadic_call(o.a, o.s, g.call_fn(o.a, o.s, a, b)?)
                    }));
                }
            } else {
                if build.len() == 2 {
                    let g = build.pop().unwrap();
                    let h = build.pop().unwrap();
                    build.push(function!(
                        uses = [f.into(), g.into(), h.into()],
                        |a, b, o| unsafe {
                            crate::check!(o.c.len() == 3);
                            let f = o.c[0].as_function_unchecked();
                            let g = o.c[1].as_function_unchecked();
                            let h = o.c[2].as_function_unchecked();
                            g.dyadic_call(
                                o.a,
                                o.s,
                                f.call_fn(o.a, o.s, a.clone(), b.clone())?,
                                h.call_fn(o.a, o.s, a, b)?,
                            )
                        }
                    ));
                } else {
                    build.push(f);
                }
            }

            if i == end {
                break;
            }
            i -= 1;
        }

        if build.len() == 2 {
            let f = build.pop().unwrap();
            let g = build.pop().unwrap();
            Ok(function!(uses = [f.into(), g.into()], |a, b, o| unsafe {
                crate::check!(o.c.len() == 2);
                let f = o.c[0].as_function_unchecked();
                let g = o.c[1].as_function_unchecked();
                f.monadic_call(o.a, o.s, g.call_fn(o.a, o.s, a, b)?)
            }))
        } else {
            build.pop().ok_or(Error::Syntax("Empty expression.".into()))
        }
    }

    #[inline]
    fn exec_assignment<'a>(
        &mut self, head: &Assignment<'a>, body: &[Node<'a>], is_global: bool,
        preserve_instant: bool,
    ) -> Status {
        if utils::is_instant_slice(body, &self.scope) {
            let list = self.exec_instant_slice(body)?;
            self.exec_instant_assignment(head, list.clone(), is_global)?;
            if preserve_instant {
                // Preserves when used
                // Already errors above, no need to use `self.store` here
                self.right = Some(list);
            }
        } else {
            let res = self.exec_train(body)?;
            if let Assignment::Literal(head) = head {
                self.scope.borrow_mut().set_g(head, Type::Function(res), is_global);
            } else if let Assignment::Accessor(AccessorHead::Literal(head), body) = head {
                let mut sc = self.scope.borrow_mut();
                if is_global {
                    sc.with_mut(head, |m| {
                        let m = m.as_map_mut()?;
                        let last = if body.len() == 1 {
                            m
                        } else {
                            m.get_into_mut(&body[0], &body[1..body.len() - 1])?.as_map_mut()?
                        };
                        last.insert_function(body.last().unwrap(), res)
                    })
                    .ok_or_else(|| err!(Scope, format!("Literal '{head}' not found."); ?))??;
                } else {
                    let m = sc.get_mut(head)?.as_map_mut()?;
                    let last = if body.len() == 1 {
                        m
                    } else {
                        m.get_into_mut(&body[0], &body[1..body.len() - 1])?.as_map_mut()?
                    };
                    last.insert_function(body.last().unwrap(), res)?;
                }
            } else if let Assignment::Internal(head) = head {
                let sc = self.scope.borrow_mut();
                let mut it = sc.internals.borrow_mut();
                it.write_internal(head, res.into())?;
            } else if let Assignment::Destruct(_) = head {
                return err!(Value, "Cannot destructure non-instant expression.");
            } else {
                return err!(Domain, "Assigment to internal maps is forbidden.");
            }
        }

        Ok(())
    }

    #[inline]
    fn exec_if<'a>(
        &mut self, cond: &Node<'a>, body: &[Node<'a>], otherwise: &[Node<'a>], _: &[Node<'a>],
        _: &mut usize,
    ) -> Status<Type> {
        let list = self.exec_instant(cond)?.to_list()?;
        if list.is_truthy() {
            self.exec_instant_slice(body)
        } else {
            self.exec_instant_slice(otherwise)
        }
    }

    #[inline]
    fn exec_tag<'a>(&mut self, tag: &Token<'a>, _line: &[Node<'a>], _i: &mut usize) -> Status {
        match tag {
            // Silent
            Token(Tag::Symbol, "~") => self.right = None,
            // Get type
            Token(Tag::Symbol, "?") => {
                let right = self
                    .right
                    .take()
                    .ok_or_else(|| err!(Argument, "Missing argument for tag '[?]'."; ?))?;
                if right.is_map() {
                    self.right = Some(lstr!(":"));
                } else if right.is_function() {
                    self.right = Some(lstr!("@"));
                } else {
                    let right = unsafe { right.to_list_unchecked() };
                    self.right = Some(right.get_type().into())
                }
            }
            Token(Tag::Symbol, ">") => {
                let right = self
                    .right
                    .take()
                    .ok_or_else(|| err!(Argument, "Missing argument for tag '[>]'."; ?))?;
                if right.is_empty() || right.is_map() {
                    return err!(Value, "Cannot take type of provided instant.");
                }
                // SAFETY: `is_empty` returns true for functions
                let right = unsafe { right.to_list_unchecked() };
                if right.get_type() != b'X' {
                    return err!(Domain, "Cannot take from non-boxed type.");
                }
                let obj = unsafe { right.listx_unchecked()[0].steal_box() };
                // Can treat a stolen function as an actual function
                self.right = Some(obj);
            }
            Token(Tag::String, s) if s.len() == 1 => {
                let right = self
                    .right
                    .take()
                    .ok_or_else(|| err!(Argument, "Missing argument to cast."; ?))?
                    .to_list()?;
                if right.is_empty() {
                    self.right = Some(right.into());
                } else {
                    let ident = s.as_bytes()[0];
                    let right = right.to_cast(ident)?;
                    self.right = Some(right.into());
                }
            }
            _ => return err!(Syntax, "Unrecognized tag."),
        }

        Ok(())
    }

    #[inline]
    fn maybe_instant<'a>(&mut self, node: &Node<'a>) -> Status<Type> {
        if utils::is_instant(&node, &self.scope) {
            Ok(self.exec_instant(node)?)
        } else if let Node::Function(f) = node {
            Ok(Type::Function(f.clone()))
        } else if let Node::Op(o, l, r) = node {
            Ok(Type::Function(self.exec_operator(o, l.as_ref(), r.as_ref().map(|r| r.as_ref()))?))
        } else if let Node::Group(g) = node {
            Ok(Type::Function(self.exec_train(g)?))
        } else if let Node::Literal(name) = node {
            if self.block && *name == "v" {
                let (v, r) = self.reference.as_ref().unwrap();
                Ok(Type::Function(Function::Callable(v.clone(), *r)))
            } else {
                let t = self.scope.borrow().get(name)?;
                Ok(t)
            }
        } else if matches!(node, Node::BlockOpL) {
            let (v, _) = self
                .reference
                .as_ref()
                .ok_or_else(|| err!(Domain, "Use of reserved keyword 'xx'."; ?))?;
            Ok(v.o.as_ref().unwrap().l.clone())
        } else if matches!(node, Node::BlockOpR) {
            let (v, _) = self
                .reference
                .as_ref()
                .ok_or_else(|| err!(Domain, "Use of reserved keyword 'yy'."; ?))?;
            Ok(v.o.as_ref().unwrap().r.clone().unwrap())
        } else if let Node::LiteralInternal(name) = node {
            let t = self.scope.borrow().internals.borrow().get(name)?.clone();
            Ok(t)
        } else if let Node::Accessor(AccessorHead::Literal(head), body) = node {
            let s = self.scope.borrow();
            let map = s.get(head)?.to_map()?;
            let t = map.get_into(&body[0], &body[1..])?.clone();
            Ok(t)
        } else if let Node::Accessor(AccessorHead::Internal(head), body) = node {
            let s = self.scope.borrow();
            let it = s.internals.borrow();
            let map = it.get(head)?.as_map()?;
            let t = map.get_into(&body[0], &body[1..])?.clone();
            Ok(t)
        } else if matches!(node, Node::Line) {
            // This can happen if dyadic op. only has left operand @ EOL/F..
            err!(Syntax, "Missing operator parameter.")
        } else {
            err!(Syntax, "Unsupported node provided to operator")
        }
    }
}
