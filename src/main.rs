use rubyrust::ast::Stmt;
use rubyrust::bench::run_benchmark_suite;
use rubyrust::cache::BinaryCache;
use rubyrust::codegen_rust::{invoke_rustc, RustCodegen};
use rubyrust::compiler::Compiler;
use rubyrust::parser::Parser;
use rubyrust::types::TypeEnv;
use rubyrust::vm::VM;
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::{self, Command};
use std::time::Instant;

fn print_usage() {
    println!(
        "\
RubyRust v{} — Hybrid Ruby Bytecode VM & Type-Specializing Native Rust AOT Compiler

USAGE:
    rubyrust <COMMAND> [OPTIONS] [FILE]
    rubyrust [-e '<code>'] [--aot]

COMMANDS:
    run <script.rb>                 Execute Ruby script immediately on the Register/Stack Bytecode VM
    exec <script.rb>                Compile to native machine code (SHA-256 cached) and execute
    build <script.rb> [-o <out>]    Ahead-of-Time (AOT) compile Ruby script into a standalone native binary
    transpile <script.rb>           Emit type-specialized Rust source code to stdout
    disasm <script.rb>              Disassemble compiled RubyRust Bytecode IR & constant pools
    check <script.rb>               Validate syntax and print whole-program inferred static types
    repl                            Launch interactive RubyRust VM session
    bench [dir_or_files...] [--runs N]
                                    Run reproducible head-to-head benchmark suite (CRuby vs VM vs AOT)
    help                            Show this help message

INLINE FLAGS:
    -e '<code>'                     Evaluate inline Ruby expression/script (repeatable, CRuby-compatible)
    --aot -e '<code>'               AOT-compile inline Ruby snippet to native code and execute
",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    if let Err(err) = try_main() {
        eprintln!("error: {}", err);
        process::exit(1);
    }
}

fn run_source_aot(src: &str) -> Result<(), String> {
    let prog = Parser::parse_source(src)?;
    let env = TypeEnv::infer(&prog);
    let rust_code = RustCodegen::generate(&prog, &env)?;
    let cache = BinaryCache::default_cache()?;
    let (_digest, rs_path, bin_path, hit) = cache.lookup_or_paths(&rust_code);
    if !hit {
        fs::write(&rs_path, &rust_code).map_err(|e| e.to_string())?;
        invoke_rustc(&rs_path, &bin_path)?;
    }
    let status = Command::new(&bin_path)
        .status()
        .map_err(|e| format!("Failed to execute cached binary: {}", e))?;
    if !status.success() {
        process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

fn try_main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return Ok(());
    }

    // Handle `-e` / `--aot -e` inline evaluation flags
    if args[0] == "-e" || args[0] == "--aot" {
        let mut use_aot = false;
        let mut snippets: Vec<String> = Vec::new();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--aot" => {
                    use_aot = true;
                    i += 1;
                }
                "-e" => {
                    let code = args.get(i + 1).ok_or("Missing Ruby code after -e")?;
                    snippets.push(code.clone());
                    i += 2;
                }
                other => {
                    return Err(format!("Unexpected argument '{}' with -e", other));
                }
            }
        }
        if snippets.is_empty() {
            return Err("Expected at least one -e '<code>' snippet".to_string());
        }
        let combined = snippets.join("\n");
        if use_aot {
            run_source_aot(&combined)?;
        } else {
            let prog = Parser::parse_source(&combined)?;
            let module = Compiler::compile(&prog)?;
            let mut vm = VM::new();
            vm.execute(&module)?;
        }
        return Ok(());
    }

    match args[0].as_str() {
        "help" | "--help" | "-h" => {
            print_usage();
            Ok(())
        }
        "--version" | "-V" | "version" => {
            println!("rubyrust {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "repl" => run_repl(),
        "run" => {
            if args.get(1).map(|s| s.as_str()) == Some("-e") {
                let code = args.get(2).ok_or("Missing Ruby code after -e")?;
                let prog = Parser::parse_source(code)?;
                let module = Compiler::compile(&prog)?;
                let mut vm = VM::new();
                vm.execute(&module)?;
                return Ok(());
            }
            let file = args.get(1).ok_or("Missing <script.rb> for 'run'")?;
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            let prog = Parser::parse_source(&src)?;
            let module = Compiler::compile(&prog)?;
            let mut vm = VM::new();
            vm.execute(&module)?;
            Ok(())
        }
        "exec" => {
            if args.get(1).map(|s| s.as_str()) == Some("-e") {
                let code = args.get(2).ok_or("Missing Ruby code after -e")?;
                return run_source_aot(code);
            }
            let file = args.get(1).ok_or("Missing <script.rb> for 'exec'")?;
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            run_source_aot(&src)
        }
        "build" => {
            let file = args.get(1).ok_or("Missing <script.rb> for 'build'")?;
            let mut out_path: Option<PathBuf> = None;
            let mut i = 2usize;
            while i < args.len() {
                if args[i] == "-o" || args[i] == "--output" {
                    let val = args.get(i + 1).ok_or("Expected path after -o")?;
                    out_path = Some(PathBuf::from(val));
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let target_bin = out_path.unwrap_or_else(|| {
                let p = PathBuf::from(file);
                PathBuf::from(p.file_stem().and_then(|s| s.to_str()).unwrap_or("a.out"))
            });

            let t0 = Instant::now();
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            let prog = Parser::parse_source(&src)?;
            let env = TypeEnv::infer(&prog);
            let rust_code = RustCodegen::generate(&prog, &env)?;
            let cache = BinaryCache::default_cache()?;
            let (digest, rs_path, cached_bin, hit) = cache.lookup_or_paths(&rust_code);
            if !hit {
                fs::write(&rs_path, &rust_code).map_err(|e| e.to_string())?;
                invoke_rustc(&rs_path, &cached_bin)?;
            }
            fs::copy(&cached_bin, &target_bin)
                .map_err(|e| format!("Failed to write '{}': {}", target_bin.display(), e))?;
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            println!(
                "✓ Built native binary '{}' in {:.1}ms (sha256:{}, cache={})",
                target_bin.display(),
                elapsed_ms,
                &digest[..12],
                if hit { "HIT" } else { "MISS" }
            );
            Ok(())
        }
        "transpile" => {
            let file = args.get(1).ok_or("Missing <script.rb> for 'transpile'")?;
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            let prog = Parser::parse_source(&src)?;
            let env = TypeEnv::infer(&prog);
            let rust_code = RustCodegen::generate(&prog, &env)?;
            print!("{}", rust_code);
            Ok(())
        }
        "disasm" => {
            let file = args.get(1).ok_or("Missing <script.rb> for 'disasm'")?;
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            let prog = Parser::parse_source(&src)?;
            let module = Compiler::compile(&prog)?;
            print!("{}", module.disassemble());
            Ok(())
        }
        "check" => {
            let file = args.get(1).ok_or("Missing <script.rb> for 'check'")?;
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            let prog = Parser::parse_source(&src)?;
            let env = TypeEnv::infer(&prog);

            println!("=== RubyRust Static Type Inference Report: {} ===", file);
            if !env.constants.is_empty() {
                println!("\nConstants:");
                let mut keys: Vec<_> = env.constants.keys().collect();
                keys.sort();
                for k in keys {
                    println!("  const {:<18} : {}", k, env.constants[k]);
                }
            }
            if !prog.classes.is_empty() {
                println!("\nClasses:");
                for cls in &prog.classes {
                    let csig = &env.classes[&cls.name];
                    println!("  class {}", cls.name);
                    for fld in &cls.fields {
                        println!("    @{:<20} : {}", fld, csig.fields[fld]);
                    }
                    for m in &cls.methods {
                        let msig = &csig.methods[&m.name];
                        let pstr: Vec<String> = m
                            .params
                            .iter()
                            .enumerate()
                            .map(|(i, (pn, _))| format!("{}: {}", pn, msig.params[i]))
                            .collect();
                        println!("    def {}({}) -> {}", m.name, pstr.join(", "), msig.ret);
                    }
                }
            }
            if !prog.functions.is_empty() {
                println!("\nFunctions:");
                for f in &prog.functions {
                    let fsig = &env.functions[&f.name];
                    let pstr: Vec<String> = f
                        .params
                        .iter()
                        .enumerate()
                        .map(|(i, (pn, _))| format!("{}: {}", pn, fsig.params[i]))
                        .collect();
                    println!("  def {}({}) -> {}", f.name, pstr.join(", "), fsig.ret);
                }
            }
            println!("\n✓ Syntax & type specialization check passed.");
            Ok(())
        }
        "bench" => {
            let mut paths: Vec<PathBuf> = Vec::new();
            let mut runs: usize = 5;
            let mut i = 1usize;
            while i < args.len() {
                if args[i] == "--runs" || args[i] == "-n" {
                    let r = args
                        .get(i + 1)
                        .ok_or("Expected integer after --runs")?
                        .parse::<usize>()
                        .map_err(|_| "Invalid --runs integer")?;
                    runs = r.max(1);
                    i += 2;
                } else {
                    paths.push(PathBuf::from(&args[i]));
                    i += 1;
                }
            }
            if paths.is_empty() {
                paths.push(PathBuf::from("benchmarks/suite"));
            }
            run_benchmark_suite(&paths, runs)?;
            Ok(())
        }
        other => {
            // Convenience: if user passes `<script.rb>` directly, run it on the VM!
            if other.ends_with(".rb") {
                let src = fs::read_to_string(other)
                    .map_err(|e| format!("Failed to read '{}': {}", other, e))?;
                let prog = Parser::parse_source(&src)?;
                let module = Compiler::compile(&prog)?;
                let mut vm = VM::new();
                vm.execute(&module)?;
                Ok(())
            } else {
                Err(format!(
                    "Unknown subcommand '{}'. Run 'rubyrust --help' for usage.",
                    other
                ))
            }
        }
    }
}

fn run_repl() -> Result<(), String> {
    println!(
        "RubyRust v{} Interactive VM Shell — type 'exit' or Ctrl-D to quit",
        env!("CARGO_PKG_VERSION")
    );
    let stdin = io::stdin();
    let mut history_defs = String::new();
    let mut history_stmts = String::new();
    let mut pending = String::new();
    let mut line_no = 1usize;

    loop {
        if pending.is_empty() {
            print!("rr({:03})> ", line_no);
        } else {
            print!("rr({:03})* ", line_no);
        }
        io::stdout().flush().map_err(|e| e.to_string())?;

        let mut line = String::new();
        let n = stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            println!();
            break;
        }
        let trimmed = line.trim();
        if pending.is_empty() && (trimmed == "exit" || trimmed == "quit") {
            break;
        }
        if pending.is_empty() && trimmed.is_empty() {
            continue;
        }

        pending.push_str(&line);

        let full_src = format!("{}\n{}\n{}", history_defs, history_stmts, pending);
        match Parser::parse_source(&full_src) {
            Ok(mut prog) => {
                // If the last top-level statement is an expression, turn it into a return so the REPL can inspect its value
                let has_expr_tail = matches!(prog.stmts.last(), Some(Stmt::Expr(_)));
                if has_expr_tail {
                    if let Some(Stmt::Expr(e)) = prog.stmts.pop() {
                        prog.stmts.push(Stmt::Return(Some(e)));
                    }
                }
                match Compiler::compile(&prog) {
                    Ok(module) => {
                        let mut vm = VM::new();
                        let prev_out = if !history_stmts.is_empty() {
                            let prev_prog = Parser::parse_source(&format!(
                                "{}\n{}",
                                history_defs, history_stmts
                            ))?;
                            let prev_mod = Compiler::compile(&prev_prog)?;
                            vm.execute_capture(&prev_mod)?.1
                        } else {
                            String::new()
                        };
                        match vm.execute_capture(&module) {
                            Ok((val, full_out)) => {
                                let delta = full_out.strip_prefix(&prev_out).unwrap_or(&full_out);
                                print!("{}", delta);
                                println!("=> {}", val.to_inspect_string(&module.class_names));
                                if trimmed.starts_with("def ") || trimmed.starts_with("class ") {
                                    history_defs.push_str(&pending);
                                    history_defs.push('\n');
                                } else {
                                    history_stmts.push_str(&pending);
                                    history_stmts.push('\n');
                                }
                                pending.clear();
                                line_no += 1;
                            }
                            Err(e) => {
                                eprintln!("RuntimeError: {}", e);
                                pending.clear();
                                line_no += 1;
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("CompileError: {}", e);
                        pending.clear();
                        line_no += 1;
                    }
                }
            }
            Err(parse_err) => {
                if parse_err.contains("found Eof") || parse_err.contains("Expected End, found Eof")
                {
                    // Multi-line block still open; keep reading!
                    continue;
                }
                eprintln!("{}", parse_err);
                pending.clear();
                line_no += 1;
            }
        }
    }
    Ok(())
}
