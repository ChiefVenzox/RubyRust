use rubyrust::bench::run_benchmark_suite;
use rubyrust::cache::BinaryCache;
use rubyrust::codegen_rust::{invoke_rustc, RustCodegen};
use rubyrust::compiler::Compiler;
use rubyrust::parser::Parser;
use rubyrust::types::TypeEnv;
use rubyrust::vm::VM;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{self, Command};
use std::time::Instant;

fn print_usage() {
    println!(
        "\
RubyRust v{} — Hybrid Ruby Bytecode VM & Type-Specializing Native Rust AOT Compiler

USAGE:
    rubyrust <COMMAND> [OPTIONS] [FILE]

COMMANDS:
    run <script.rb>                 Execute Ruby script immediately on the Register/Stack Bytecode VM
    exec <script.rb>                Compile to native machine code (SHA-256 cached) and execute
    build <script.rb> [-o <out>]    Ahead-of-Time (AOT) compile Ruby script into a standalone native binary
    transpile <script.rb>           Emit type-specialized Rust source code to stdout
    disasm <script.rb>              Disassemble compiled RubyRust Bytecode IR & constant pools
    check <script.rb>               Validate syntax and print whole-program inferred static types
    bench [dir_or_files...] [--runs N]
                                    Run reproducible head-to-head benchmark suite (CRuby vs VM vs AOT)
    help                            Show this help message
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

fn try_main() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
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
        "run" => {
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
            let file = args.get(1).ok_or("Missing <script.rb> for 'exec'")?;
            let src = fs::read_to_string(file)
                .map_err(|e| format!("Failed to read '{}': {}", file, e))?;
            let prog = Parser::parse_source(&src)?;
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
