use crate::cache::BinaryCache;
use crate::codegen_rust::{invoke_rustc, RustCodegen};
use crate::parser::Parser;
use crate::types::TypeEnv;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct Stats {
    pub samples_ms: Vec<f64>,
    pub median_ms: f64,
    pub mean_ms: f64,
    pub min_ms: f64,
    pub max_ms: f64,
    pub stddev_ms: f64,
    pub peak_rss_kb: u64,
}

#[derive(Debug, Clone)]
pub struct BenchmarkEntry {
    pub id: String,
    pub title: String,
    pub file: String,
    pub output_preview: String,
    pub verified_identical: bool,
    pub cruby: Stats,
    pub vm: Stats,
    pub aot: Stats,
    pub aot_compile_ms: f64,
    pub aot_cached_cli_ms: f64,
    pub vm_speedup: f64,
    pub aot_speedup: f64,
}

#[derive(Debug, Clone)]
pub struct StartupReport {
    pub cruby_ms: f64,
    pub cruby_rss_kb: u64,
    pub vm_ms: f64,
    pub vm_rss_kb: u64,
    pub aot_cached_cli_ms: f64,
    pub aot_cached_rss_kb: u64,
    pub aot_native_bin_ms: f64,
    pub aot_native_rss_kb: u64,
}

#[derive(Debug, Clone)]
pub struct SuiteReport {
    pub cpu_model: String,
    pub os_info: String,
    pub ruby_version: String,
    pub rustc_version: String,
    pub rubyrust_version: String,
    pub runs_per_engine: usize,
    pub entries: Vec<BenchmarkEntry>,
    pub startup: StartupReport,
    pub geomean_vm_speedup: f64,
    pub geomean_aot_speedup: f64,
}

pub fn run_benchmark_suite(paths: &[PathBuf], runs: usize) -> Result<SuiteReport, String> {
    let self_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {}", e))?;
    let cpu_model = detect_cpu_model();
    let os_info = run_simple_cmd("uname", &["-sr"]).unwrap_or_else(|| "Linux x86_64".to_string());
    let ruby_version =
        run_simple_cmd("ruby", &["--version"]).unwrap_or_else(|| "CRuby 3.x".to_string());
    let rustc_version =
        run_simple_cmd("rustc", &["--version"]).unwrap_or_else(|| "rustc".to_string());

    let cache = BinaryCache::default_cache()?;

    println!();
    println!(
        "╔══════════════════════════════════════════════════════════════════════════════════════╗"
    );
    println!(
        "║                    RubyRust Multi-Engine Real Benchmark Suite                        ║"
    );
    println!(
        "╚══════════════════════════════════════════════════════════════════════════════════════╝"
    );
    println!("  CPU      : {}", cpu_model);
    println!("  OS       : {}", os_info);
    println!("  Baseline : {}", ruby_version);
    println!("  Backend  : {}", rustc_version);
    println!(
        "  Samples  : 1 warmup + {} timed runs per engine (strict stdout parity check)",
        runs
    );
    println!();

    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut dir_entries: Vec<PathBuf> = fs::read_dir(p)
                .map_err(|e| format!("Failed reading {}: {}", p.display(), e))?
                .filter_map(|e| e.ok().map(|de| de.path()))
                .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("rb"))
                .collect();
            dir_entries.sort();
            files.extend(dir_entries);
        } else {
            files.push(p.clone());
        }
    }

    if files.is_empty() {
        return Err("No .rb benchmark files found".to_string());
    }

    println!(
        "{:<26} {:>11} {:>11} {:>11} {:>10} {:>11} {:>8}",
        "Benchmark", "CRuby", "RR-VM", "RR-AOT", "VM Speed", "AOT Speed", "Parity"
    );
    println!("{}", "─".repeat(94));

    let mut entries = Vec::new();
    for file in &files {
        let entry = bench_single_file(file, &self_exe, &cache, runs)?;
        println!(
            "{:<26} {:>9.2}ms {:>9.2}ms {:>9.2}ms {:>9.2}x {:>10.2}x {:>8}",
            entry.title,
            entry.cruby.median_ms,
            entry.vm.median_ms,
            entry.aot.median_ms,
            entry.vm_speedup,
            entry.aot_speedup,
            if entry.verified_identical {
                "✓ MATCH"
            } else {
                "✗ DIFF"
            }
        );
        entries.push(entry);
    }

    println!("{}", "─".repeat(94));

    let geomean_vm_speedup = entries
        .iter()
        .map(|e| e.vm_speedup.ln())
        .sum::<f64>()
        .div_euclid_f64(entries.len() as f64)
        .exp();
    let geomean_aot_speedup = entries
        .iter()
        .map(|e| e.aot_speedup.ln())
        .sum::<f64>()
        .div_euclid_f64(entries.len() as f64)
        .exp();

    println!(
        "{:<26} {:>11} {:>11} {:>11} {:>9.2}x {:>10.2}x {:>8}",
        "Geometric Mean", "1.00x", "—", "—", geomean_vm_speedup, geomean_aot_speedup, "100% OK"
    );
    println!();

    let startup = measure_startup(&self_exe, &cache)?;
    println!(
        "  Cold Startup & RSS : CRuby {:.2}ms ({:.1} MB) | RubyRust VM {:.2}ms ({:.1} MB) | AOT Binary {:.2}ms ({:.1} MB)",
        startup.cruby_ms,
        startup.cruby_rss_kb as f64 / 1024.0,
        startup.vm_ms,
        startup.vm_rss_kb as f64 / 1024.0,
        startup.aot_native_bin_ms,
        startup.aot_native_rss_kb as f64 / 1024.0,
    );
    println!();

    let report = SuiteReport {
        cpu_model,
        os_info,
        ruby_version,
        rustc_version,
        rubyrust_version: env!("CARGO_PKG_VERSION").to_string(),
        runs_per_engine: runs,
        entries,
        startup,
        geomean_vm_speedup,
        geomean_aot_speedup,
    };

    fs::create_dir_all("benchmarks/results").map_err(|e| e.to_string())?;
    fs::write("benchmarks/results/latest.json", format_json(&report)).map_err(|e| e.to_string())?;
    fs::write("benchmarks/results/latest.md", format_markdown(&report))
        .map_err(|e| e.to_string())?;
    println!("  Saved telemetry -> benchmarks/results/latest.json & benchmarks/results/latest.md");

    Ok(report)
}

trait AvgLnExt {
    fn div_euclid_f64(self, n: f64) -> f64;
}
impl AvgLnExt for f64 {
    fn div_euclid_f64(self, n: f64) -> f64 {
        if n == 0.0 {
            0.0
        } else {
            self / n
        }
    }
}

fn bench_single_file(
    file: &Path,
    self_exe: &Path,
    cache: &BinaryCache,
    runs: usize,
) -> Result<BenchmarkEntry, String> {
    let src = fs::read_to_string(file).map_err(|e| format!("Read {}: {}", file.display(), e))?;
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("bench")
        .to_string();
    let title = pretty_title(&stem);
    let file_str = file.to_string_lossy().to_string();

    // 1. Cold AOT compilation timing (uncached rustc -O3 build)
    let compile_start = Instant::now();
    let prog = Parser::parse_source(&src)?;
    let tenv = TypeEnv::infer(&prog);
    let rust_code = RustCodegen::generate(&prog, &tenv)?;
    let (_digest, rs_path, bin_path, _was_hit) = cache.lookup_or_paths(&rust_code);
    fs::write(&rs_path, &rust_code).map_err(|e| e.to_string())?;
    invoke_rustc(&rs_path, &bin_path)?;
    let aot_compile_ms = compile_start.elapsed().as_secs_f64() * 1000.0;

    // 2. Measure CRuby
    let (cruby_out, cruby_stats) = measure_cmd("ruby", &[&file_str], runs)?;

    // 3. Measure RubyRust Bytecode VM (`rubyrust run <file>`)
    let self_str = self_exe.to_string_lossy().to_string();
    let (vm_out, vm_stats) = measure_cmd(&self_str, &["run", &file_str], runs)?;

    // 4. Measure RubyRust AOT Native standalone binary
    let bin_str = bin_path.to_string_lossy().to_string();
    let (aot_out, aot_stats) = measure_cmd(&bin_str, &[], runs)?;

    // 5. Measure `rubyrust exec <file>` cache-hit execution latency
    let (_, exec_cached_stats) = measure_cmd(&self_str, &["exec", &file_str], 3)?;

    let verified_identical =
        cruby_out.trim() == vm_out.trim() && cruby_out.trim() == aot_out.trim();
    if !verified_identical {
        return Err(format!(
            "Output parity mismatch on {}!\n  CRuby : {:?}\n  RR-VM : {:?}\n  RR-AOT: {:?}",
            file_str,
            cruby_out.trim(),
            vm_out.trim(),
            aot_out.trim()
        ));
    }

    let vm_speedup = cruby_stats.median_ms / vm_stats.median_ms.max(0.01);
    let aot_speedup = cruby_stats.median_ms / aot_stats.median_ms.max(0.01);
    let first_line = cruby_out.lines().next().unwrap_or("").trim().to_string();

    Ok(BenchmarkEntry {
        id: stem,
        title,
        file: file_str,
        output_preview: first_line,
        verified_identical,
        cruby: cruby_stats,
        vm: vm_stats,
        aot: aot_stats,
        aot_compile_ms,
        aot_cached_cli_ms: exec_cached_stats.median_ms,
        vm_speedup,
        aot_speedup,
    })
}

fn measure_startup(self_exe: &Path, cache: &BinaryCache) -> Result<StartupReport, String> {
    let tmp_rb = PathBuf::from(".rubyrust-cache/startup_probe.rb");
    fs::write(&tmp_rb, "puts 42\n").map_err(|e| e.to_string())?;
    let tmp_str = tmp_rb.to_string_lossy().to_string();
    let self_str = self_exe.to_string_lossy().to_string();

    let prog = Parser::parse_source("puts 42\n")?;
    let tenv = TypeEnv::infer(&prog);
    let rust_code = RustCodegen::generate(&prog, &tenv)?;
    let (_, rs_path, bin_path, _) = cache.lookup_or_paths(&rust_code);
    fs::write(&rs_path, &rust_code).map_err(|e| e.to_string())?;
    invoke_rustc(&rs_path, &bin_path)?;
    let bin_str = bin_path.to_string_lossy().to_string();

    let (_, cruby) = measure_cmd("ruby", &[&tmp_str], 7)?;
    let (_, vm) = measure_cmd(&self_str, &["run", &tmp_str], 7)?;
    let (_, aot_cli) = measure_cmd(&self_str, &["exec", &tmp_str], 7)?;
    let (_, aot_bin) = measure_cmd(&bin_str, &[], 7)?;

    Ok(StartupReport {
        cruby_ms: cruby.median_ms,
        cruby_rss_kb: cruby.peak_rss_kb,
        vm_ms: vm.median_ms,
        vm_rss_kb: vm.peak_rss_kb,
        aot_cached_cli_ms: aot_cli.median_ms,
        aot_cached_rss_kb: aot_cli.peak_rss_kb,
        aot_native_bin_ms: aot_bin.median_ms,
        aot_native_rss_kb: aot_bin.peak_rss_kb,
    })
}

fn measure_cmd(program: &str, args: &[&str], runs: usize) -> Result<(String, Stats), String> {
    // 1 Warmup run
    let warmup = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to spawn '{}': {}", program, e))?;
    if !warmup.status.success() {
        return Err(format!(
            "Command '{} {:?}' failed:\n{}",
            program,
            args,
            String::from_utf8_lossy(&warmup.stderr)
        ));
    }
    let stdout_str = String::from_utf8_lossy(&warmup.stdout).into_owned();

    // Timed runs
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t0 = Instant::now();
        let out = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("Failed to spawn '{}': {}", program, e))?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        if !out.status.success() {
            return Err(format!("Command '{}' exited non-zero", program));
        }
        samples.push(elapsed_ms);
    }

    let peak_rss_kb = measure_rss_kb(program, args);

    let mut sorted = samples.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median_ms = sorted[sorted.len() / 2];
    let mean_ms = samples.iter().sum::<f64>() / samples.len() as f64;
    let min_ms = *sorted.first().unwrap();
    let max_ms = *sorted.last().unwrap();
    let variance =
        samples.iter().map(|x| (x - mean_ms).powi(2)).sum::<f64>() / samples.len() as f64;
    let stddev_ms = variance.sqrt();

    Ok((
        stdout_str,
        Stats {
            samples_ms: samples,
            median_ms,
            mean_ms,
            min_ms,
            max_ms,
            stddev_ms,
            peak_rss_kb,
        },
    ))
}

fn measure_rss_kb(program: &str, args: &[&str]) -> u64 {
    let py_snippet = concat!(
        "import subprocess, os, sys\n",
        "p = subprocess.Popen(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)\n",
        "_, _, r = os.wait4(p.pid, 0)\n",
        "print(r.ru_maxrss)\n"
    );
    let mut cmd = Command::new("python3");
    cmd.arg("-c").arg(py_snippet).arg(program);
    for a in args {
        cmd.arg(a);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            if let Ok(kb) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                return kb;
            }
        }
    }
    0
}

fn detect_cpu_model() -> String {
    if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
        for line in cpuinfo.lines() {
            if line.starts_with("model name") {
                if let Some((_, val)) = line.split_once(':') {
                    return val.trim().to_string();
                }
            }
        }
    }
    "x86_64 Processor".to_string()
}

fn run_simple_cmd(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog).args(args).output().ok()?;
    if out.status.success() {
        Some(
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string(),
        )
    } else {
        None
    }
}

fn pretty_title(stem: &str) -> String {
    let trimmed = stem.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_');
    match trimmed {
        "fibonacci_recursive" => "Fibonacci(35) Recursive".to_string(),
        "mandelbrot_fractal" => "Mandelbrot 400x400".to_string(),
        "prime_sieve" => "Prime Sieve (5,000,000)".to_string(),
        "nbody_simulation" => "N-Body Physics (200k)".to_string(),
        "quicksort_array" => "Quicksort (250k Ints)".to_string(),
        "oop_particles" => "OOP Particles (2M Calls)".to_string(),
        "hash_frequency" => "Hash Analytics (600k Ops)".to_string(),
        "functional_pipeline" => "Enumerable Pipeline (1.8M)".to_string(),
        "string_indexing" => "String Indexing (200k)".to_string(),
        "dense_array_access" => "Dense Array Access (700k)".to_string(),
        other => other.replace('_', " "),
    }
}

fn json_esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn format_stats_json(st: &Stats) -> String {
    let samples_str: Vec<String> = st.samples_ms.iter().map(|v| format!("{:.4}", v)).collect();
    format!(
        "{{ \"median_ms\": {:.4}, \"mean_ms\": {:.4}, \"min_ms\": {:.4}, \"max_ms\": {:.4}, \"stddev_ms\": {:.4}, \"peak_rss_kb\": {}, \"samples_ms\": [{}] }}",
        st.median_ms,
        st.mean_ms,
        st.min_ms,
        st.max_ms,
        st.stddev_ms,
        st.peak_rss_kb,
        samples_str.join(", ")
    )
}

fn format_json(r: &SuiteReport) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "  \"cpu_model\": \"{}\",\n",
        json_esc(&r.cpu_model)
    ));
    out.push_str(&format!("  \"os_info\": \"{}\",\n", json_esc(&r.os_info)));
    out.push_str(&format!(
        "  \"ruby_version\": \"{}\",\n",
        json_esc(&r.ruby_version)
    ));
    out.push_str(&format!(
        "  \"rustc_version\": \"{}\",\n",
        json_esc(&r.rustc_version)
    ));
    out.push_str(&format!(
        "  \"rubyrust_version\": \"{}\",\n",
        json_esc(&r.rubyrust_version)
    ));
    out.push_str(&format!("  \"runs_per_engine\": {},\n", r.runs_per_engine));
    out.push_str(&format!(
        "  \"geomean_vm_speedup\": {:.4},\n",
        r.geomean_vm_speedup
    ));
    out.push_str(&format!(
        "  \"geomean_aot_speedup\": {:.4},\n",
        r.geomean_aot_speedup
    ));
    out.push_str(&format!(
        "  \"startup\": {{ \"cruby_ms\": {:.4}, \"cruby_rss_kb\": {}, \"vm_ms\": {:.4}, \"vm_rss_kb\": {}, \"aot_cached_cli_ms\": {:.4}, \"aot_cached_rss_kb\": {}, \"aot_native_bin_ms\": {:.4}, \"aot_native_rss_kb\": {} }},\n",
        r.startup.cruby_ms,
        r.startup.cruby_rss_kb,
        r.startup.vm_ms,
        r.startup.vm_rss_kb,
        r.startup.aot_cached_cli_ms,
        r.startup.aot_cached_rss_kb,
        r.startup.aot_native_bin_ms,
        r.startup.aot_native_rss_kb
    ));
    out.push_str("  \"benchmarks\": [\n");
    for (i, e) in r.entries.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": \"{}\",\n", json_esc(&e.id)));
        out.push_str(&format!("      \"title\": \"{}\",\n", json_esc(&e.title)));
        out.push_str(&format!("      \"file\": \"{}\",\n", json_esc(&e.file)));
        out.push_str(&format!(
            "      \"output_preview\": \"{}\",\n",
            json_esc(&e.output_preview)
        ));
        out.push_str(&format!(
            "      \"verified_identical\": {},\n",
            e.verified_identical
        ));
        out.push_str(&format!(
            "      \"aot_compile_ms\": {:.4},\n",
            e.aot_compile_ms
        ));
        out.push_str(&format!(
            "      \"aot_cached_cli_ms\": {:.4},\n",
            e.aot_cached_cli_ms
        ));
        out.push_str(&format!("      \"vm_speedup\": {:.4},\n", e.vm_speedup));
        out.push_str(&format!("      \"aot_speedup\": {:.4},\n", e.aot_speedup));
        out.push_str(&format!(
            "      \"cruby\": {},\n",
            format_stats_json(&e.cruby)
        ));
        out.push_str(&format!("      \"vm\": {},\n", format_stats_json(&e.vm)));
        out.push_str(&format!("      \"aot\": {}\n", format_stats_json(&e.aot)));
        if i + 1 < r.entries.len() {
            out.push_str("    },\n");
        } else {
            out.push_str("    }\n");
        }
    }
    out.push_str("  ]\n}\n");
    out
}

fn format_markdown(r: &SuiteReport) -> String {
    let mut md = String::new();
    md.push_str("# RubyRust Real Benchmark Telemetry\n\n");
    md.push_str(&format!("- **CPU**: `{}`\n", r.cpu_model));
    md.push_str(&format!("- **OS**: `{}`\n", r.os_info));
    md.push_str(&format!("- **CRuby Baseline**: `{}`\n", r.ruby_version));
    md.push_str(&format!("- **Rust Compiler**: `{}`\n", r.rustc_version));
    md.push_str(&format!(
        "- **Methodology**: 1 warmup + {} timed process executions per engine, strict `stdout` parity verification\n\n",
        r.runs_per_engine
    ));

    md.push_str("| Workload | CRuby (median) | RubyRust VM | RubyRust AOT | VM Speedup | AOT Speedup | CRuby RSS | AOT RSS | Verified Output |\n");
    md.push_str("| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |\n");
    for e in &r.entries {
        md.push_str(&format!(
            "| **{}** | {:.2} ms | {:.2} ms | **{:.2} ms** | **{:.2}x** | **{:.2}x** | {:.1} MB | {:.1} MB | `{}` ✓ |\n",
            e.title,
            e.cruby.median_ms,
            e.vm.median_ms,
            e.aot.median_ms,
            e.vm_speedup,
            e.aot_speedup,
            e.cruby.peak_rss_kb as f64 / 1024.0,
            e.aot.peak_rss_kb as f64 / 1024.0,
            e.output_preview
        ));
    }
    md.push_str(&format!(
        "| **Geometric Mean** | **1.00x** | — | — | **{:.2}x** | **{:.2}x** | — | — | **100% Match** |\n",
        r.geomean_vm_speedup, r.geomean_aot_speedup
    ));
    md
}
