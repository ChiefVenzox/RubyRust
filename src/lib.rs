pub mod ast;
pub mod bench;
pub mod bytecode;
pub mod cache;
pub mod codegen_rust;
pub mod compiler;
pub mod lexer;
pub mod parser;
pub mod token;
pub mod types;
pub mod value;
pub mod vm;

use bytecode::BytecodeModule;
use codegen_rust::RustCodegen;
use compiler::Compiler;
use parser::Parser;
use types::TypeEnv;
use value::Value;
use vm::VM;

/// Compiles and runs Ruby source code on the RubyRust Bytecode VM, capturing stdout.
pub fn eval_vm_capture(src: &str) -> Result<(Value, String), String> {
    let prog = Parser::parse_source(src)?;
    let module: BytecodeModule = Compiler::compile(&prog)?;
    let mut vm = VM::new();
    vm.execute_capture(&module)
}

/// Transpiles Ruby source code into specialized native Rust source code.
pub fn transpile_to_rust(src: &str) -> Result<String, String> {
    let prog = Parser::parse_source(src)?;
    let env = TypeEnv::infer(&prog);
    RustCodegen::generate(&prog, &env)
}
