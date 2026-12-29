use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;

use lead_core::{
    exec::Exec,
    lex::Lexer,
    parse::Parser,
    scope::{ScopeInternal, new_scope},
    utils::heap::Heap,
};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn log(msg: String);
}

thread_local! {
    static SCOPE: Rc<RefCell<ScopeInternal>> = new_scope();
    static ARENA: Rc<RefCell<Heap>> = Rc::new(RefCell::new(Heap::new()));
}

#[cfg(feature = "wasm-debug")]
#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub fn exec_lead(input: &str) -> String {
    let a = ARENA.with(|a| a.clone());
    let s = SCOPE.with(|s| s.clone());

    let mut lexer = Lexer::new(input);
    if let Err(e) = lexer.tokenize() {
        return e.to_string();
    }

    let mut parser = Parser::new(a.clone(), s.clone(), lexer.tokens());
    if let Err(e) = parser.parse() {
        return e.to_string();
    }

    let mut exec = Exec::new(a.clone(), s.clone());
    exec.silent = true;

    let res = exec.exec_wasm(parser.borrow_nodes()).map_or_else(|e| e.to_string(), |v| v);
    res
}

#[wasm_bindgen]
pub fn exec_lead_cli(input: &str) -> String {
    let a = ARENA.with(|a| a.clone());
    let s = SCOPE.with(|s| s.clone());

    let mut lexer = Lexer::new(input);
    if let Err(e) = lexer.tokenize() {
        return e.to_string();
    }

    let mut parser = Parser::new(a.clone(), s.clone(), lexer.tokens());
    if let Err(e) = parser.parse() {
        return e.to_string();
    }

    let mut exec = Exec::new(a.clone(), s.clone());
    exec.silent = true;

    let res = exec.exec_wasm_cli(parser.borrow_nodes()).map_or_else(|e| e.to_string(), |v| v);
    res
}

#[wasm_bindgen]
extern "C" {}
