use std::cell::RefCell;

use crate::function::Function;
use crate::parse::Node;
use crate::types::Type;
use crate::types::list::List;
use crate::types::scalar::Boxed;

use rustc_hash::{FxHashMap, FxHashSet};
use typed_arena::Arena;

#[derive(Default)]
pub struct Heap {
    arena: Arena<Type>,
    // For debugging
    pub(crate) live: RefCell<Vec<*mut Type>>,
    pub(crate) free: RefCell<Vec<*mut Type>>,

    last_free: usize,
}

impl Heap {
    #[inline]
    pub fn new() -> Self {
        Self {
            arena: Arena::new(),
            live: RefCell::new(Vec::new()),
            free: RefCell::new(Vec::new()),
            last_free: 1,
        }
    }

    #[inline]
    pub fn alloc(&self, t: Type) -> *mut Type {
        let mut free = self.free.borrow_mut();
        let mut live = self.live.borrow_mut();
        let p = if let Some(p) = free.pop() {
            println!("--- USING ---\n{X:?}\n-------------", X = unsafe { &*p });
            unsafe {
                *p = t;
            }
            p
        } else {
            self.arena.alloc(t)
        };

        live.push(p);
        p
    }

    #[inline]
    pub fn should_collect(&self) -> bool {
        self.free.borrow().is_empty() && self.last_free * 4 < self.live.borrow().len()
    }

    #[inline]
    pub fn collect(&mut self, mut stack: Vec<Boxed>) {
        // mark
        let mut marked = FxHashSet::default();
        while let Some(b) = stack.pop() {
            if marked.insert(b.0) {
                unsafe {
                    self.trace(&*b.0, &mut stack);
                }
            }
        }
        // free
        let mut keep = Vec::with_capacity(marked.len());
        let mut live = self.live.borrow_mut();
        let mut free = self.free.borrow_mut();
        for p in live.drain(..) {
            if marked.contains(&p) {
                keep.push(p);
            } else {
                unsafe {
                    println!("--- FREE ---\n{X:?}\n------------", X = &*p);
                    *p = Default::default();
                } // cheapest type
                free.push(p);
            }
        }
        drop(live);
        self.last_free = keep.len();
        self.live.replace(keep);
    }

    fn trace(&self, t: &Type, stack: &mut Vec<Boxed>) {
        match t {
            Type::List(List::Boxes(b)) => {
                for x in b.list() {
                    self.trace_box(x, stack);
                }
            }
            Type::Function(Function::Callable(c, _)) => {
                for x in c.f.as_ref() {
                    self.trace_node(x, stack);
                }
            }
            Type::Function(Function::Derived(d, _)) => {
                for t in d.c.as_ref() {
                    self.trace(t, stack);
                }
            }
            Type::Map(m) => {
                for t in m.internal.values() {
                    self.trace(t, stack);
                }
            }
            _ => {}
        }
    }

    #[inline]
    fn trace_slice(&self, s: &[Node<'_>], stack: &mut Vec<Boxed>) {
        for n in s {
            self.trace_node(n, stack);
        }
    }

    #[inline]
    fn trace_node(&self, n: &Node<'_>, stack: &mut Vec<Boxed>) {
        match n {
            Node::Type(t) => self.trace(t, stack),
            Node::Group(g) => {
                self.trace_slice(g, stack);
            }
            Node::Op(_, l, None) => self.trace_node(l, stack),
            Node::Op(_, l, Some(r)) => {
                self.trace_node(l, stack);
                self.trace_node(&*r, stack);
            }
            Node::Assign { body, .. } => self.trace_slice(body, stack),
            Node::If { cond, body, otherwise } => {
                self.trace_node(cond, stack);
                self.trace_slice(body, stack);
                self.trace_slice(otherwise, stack);
            }
            Node::Map(m) => {
                for (_, n) in m {
                    self.trace_node(n, stack);
                }
            }
            _ => {}
        }
    }

    #[inline]
    fn trace_box(&self, b: &Boxed, stack: &mut Vec<Boxed>) {
        stack.push(*b);
        unsafe {
            self.trace(&*b.0, stack);
        }
    }

    #[inline]
    pub fn build_trace(&self, env: &FxHashMap<&'static str, Type>) -> Vec<Boxed> {
        let live = self.live.borrow();
        let mut trace = Vec::with_capacity(live.len());
        for t in env.values() {
            self.trace(t, &mut trace);
        }

        trace
    }
}
