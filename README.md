<p align="center">
  <img src="docs/assets/hero-live-race.gif" alt="RubyRust Real-Time Multi-Engine Benchmark Race vs CRuby 3.2.3" width="920" />
</p>

<h1 align="center">RubyRust (<code>rubyrust</code>)</h1>

<p align="center">
  <strong>Hybrid 64-Bit NaN-Boxed Ruby Bytecode Virtual Machine &amp; Whole-Program Type-Specializing Native Rust AOT Compiler</strong>
</p>

<p align="center">
  <a href="https://github.com/ChiefVenzox/RubyRust/actions/workflows/ci.yml"><img src="https://github.com/ChiefVenzox/RubyRust/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="https://github.com/ChiefVenzox/RubyRust/releases/tag/v0.2.0"><img src="https://img.shields.io/badge/release-v0.2.0-8B5CF6" alt="v0.2.0 Release" /></a>
  <img src="https://img.shields.io/badge/rust-1.75%2B%20(zero%20deps)-F74C00?logo=rust" alt="Rust Zero Dependencies" />
  <img src="https://img.shields.io/badge/parity-CRuby%203.2%20verified-CC342D?logo=ruby" alt="CRuby Parity Verified" />
  <img src="https://img.shields.io/badge/AOT%20GeoMean-20.66x%20faster%20(peak%2050.21x)-10B981" alt="20.66x AOT Speedup" />
  <img src="https://img.shields.io/badge/unsafe%20blocks-0-brightgreen" alt="Zero Unsafe Rust" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
</p>

---

**RubyRust** (`rubyrust`) is a dual-engine Ruby execution and compilation toolchain written from scratch in **100% safe, zero-dependency Rust**. It runs standard `.rb` programs and inline `-e` snippets through two complementary execution engines verified bit-for-bit against **CRuby**:

1. **`rubyrust run` / `rubyrust -e` / `rubyrust repl` — 64-Bit NaN-Boxed Register/Stack Bytecode VM**: Compiles Ruby source in memory to compact 3-address & immediate-fused bytecode with zero-frame inline `@ivar` accessor vtables and executes immediately with a **4.80 ms cold start** (**20.0x faster** startup than CRuby 3.2.3), outperforming CRuby 3.2.3 on **8 out of 8 workloads** (**1.26x geometric-mean speedup**, up to **1.84x faster**) with zero `rustc` wait time.
2. **`rubyrust build` / `rubyrust exec` / `rubyrust --aot -e` — Whole-Program Type-Specializing Native AOT Compiler**: Performs fixed-point static type inference and flow-sensitive per-alias-group bounds/nullability specialization across Ruby constants, functions, arrays, insertion-ordered hashes, functional `Enumerable` pipelines, and classes, emitting unboxed safe Rust (`i64`, `f64`, `Option<T>`, `Cell<T>` object fields, `RrVec<T>`, `RrHash<K, V>`) compiled with `rustc -O3 -C target-cpu=native` and backed by a deterministic **FIPS 180-4 SHA-256 binary cache** (`.rubyrust-cache/`). Achieves a **20.66x geometric-mean speedup** (up to **50.21x faster**) and **3.0x lower average resident memory (RSS)** (up to **6.5x lower peak RSS**) than CRuby 3.2.3.

---

## Real Benchmark Results

Every benchmark chart and animation in this repository is generated directly from real hardware measurements stored in [`benchmarks/results/latest.json`](benchmarks/results/latest.json) and [`benchmarks/results/latest.md`](benchmarks/results/latest.md) by running unmodified `.rb` files from [`benchmarks/suite/`](benchmarks/suite/) across all three engines.

### Live CLI Benchmark Session

<p align="center">
  <img src="docs/assets/terminal-bench-session.gif" alt="RubyRust CLI Real Benchmark Suite Session" width="920" />
</p>

### Speedup Multipliers Over CRuby 3.2.3

<p align="center">
  <img src="docs/assets/speedup-breakdown.gif" alt="RubyRust VM and AOT Speedup Breakdown vs CRuby 3.2.3" width="920" />
</p>

### Memory Footprint (Kernel `ru_maxrss`) & Cold-Start Latency

<p align="center">
  <img src="docs/assets/memory-and-pipeline.gif" alt="RubyRust Peak Resident Memory and Cold-Start Latency Comparison" width="920" />
</p>

### Complete Measured Telemetry Table

- **Hardware**: `Intel(R) Xeon(R) CPU @ 2.30GHz` (`x86_64`, AVX2 + FMA)
- **Operating System**: `Linux 6.18.65`
- **Baseline Interpreter**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux-gnu]`
- **Native Backend**: `rustc 1.100.0 (0ef1bc386 2026-11-09)` (`-C opt-level=3 -C codegen-units=1 -C target-cpu=native`)
- **Methodology**: Full OS process-to-process wall-clock timing (`1` warmup + `5` timed process executions per engine), kernel peak resident set size via POSIX `wait4(ru_maxrss)`, and mandatory `stdout` equality assertion across all three engines.

| Benchmark Workload | CRuby 3.2.3 (median) | RubyRust VM (median) | RubyRust AOT (median) | VM Speedup | AOT Speedup | CRuby Peak RSS | AOT Peak RSS | Verified `stdout` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| **[Fibonacci(35) Recursive](benchmarks/suite/01_fibonacci_recursive.rb)** | 1,351.39 ms | 1,341.98 ms | **47.37 ms** | **1.01x** | **28.53x** | 20.5 MB | 9.2 MB | `fib(35) = 9227465` ✓ |
| **[Mandelbrot 400x400](benchmarks/suite/02_mandelbrot_fractal.rb)** | 2,734.63 ms | 2,681.05 ms | **89.90 ms** | **1.02x** | **30.42x** | 20.6 MB | 9.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **[Prime Sieve (5,000,000)](benchmarks/suite/03_prime_sieve.rb)** | 970.70 ms | 679.91 ms | **80.38 ms** | **1.43x** | **12.08x** | 58.8 MB | **9.1 MB** | `primes(<=5000000) = 348513` ✓ |
| **[N-Body Physics (200k)](benchmarks/suite/04_nbody_simulation.rb)** | 2,452.52 ms | 2,001.18 ms | **53.28 ms** | **1.23x** | **46.03x** | 20.6 MB | 9.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **[Quicksort (250k Ints)](benchmarks/suite/05_quicksort_array.rb)** | 482.59 ms | 427.63 ms | **58.76 ms** | **1.13x** | **8.21x** | 22.5 MB | 9.1 MB | `quicksort(250k) = 1074856771` ✓ |
| **[OOP Particles (2M Calls)](benchmarks/suite/06_oop_particles.rb)** | 645.26 ms | 570.50 ms | **17.04 ms** | **1.13x** | **37.87x** | 21.2 MB | 9.1 MB | `particles_ke = 2485841.4837` ✓ |
| **[Hash Analytics (600k Ops)](benchmarks/suite/07_hash_frequency.rb)** | 191.24 ms | 104.13 ms | **43.38 ms** | **1.84x** | **4.41x** | 20.6 MB | 9.1 MB | `unique=2048 top=213 hits=300000 score=731072` ✓ |
| **[Enumerable Pipeline (1.8M)](benchmarks/suite/08_functional_pipeline.rb)** | 515.49 ms | 336.32 ms | **10.27 ms** | **1.53x** | **50.21x** | 30.5 MB | **9.0 MB** | `pipeline_rounds=12 span=150000 checksum=1615174391` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.26x** | **20.66x** | **26.9 MB** *(avg)* | **9.1 MB** *(avg)* | **8/8 Match (100%)** |

#### Cold-Start, Build & SHA-256 Cache Telemetry

| Execution Mode | Command | Median Wall Time | Peak RSS Memory | Notes |
| :--- | :--- | ---: | ---: | :--- |
| **CRuby 3.2.3 Cold Start** | `ruby script.rb` | 96.09 ms | 20.5 MB | Standard Ruby VM initialization |
| **RubyRust Bytecode VM** | `rubyrust run script.rb` | **4.80 ms** | **9.2 MB** | **20.0x faster** startup, zero external build step |
| **RubyRust Cached Native CLI** | `rubyrust exec script.rb` | **5.80 ms** | **9.2 MB** | SHA-256 cache hit in `.rubyrust-cache/` (cold `rustc -O3` build: ~486–890 ms once) |
| **Standalone AOT Native Binary** | `./script` | **2.43 ms** | **9.2 MB** | **39.5x faster** startup, zero runtime dependencies |

> **Engineering Highlights in v0.2.0**:
> - **Zero-Frame Inline `@ivar` Accessor Vtables (`MethodEntry::Getter` / `Setter`)**: Trivial `@ivar` getters and setters (including `attr_accessor` and `attr_reader`) execute directly inside `OpCode::CallMethod` without pushing or popping a `CallFrame`, propelling `RubyRust VM` past CRuby 3.2.3 on every single workload—including N-Body (`1.23x`) and OOP Particles (`1.13x`).
> - **Zero-Closure Functional `Enumerable` Fusion**: Block combinators (`.map`, `.select`, `.reject`, `.count`, `.any?`, `.all?`) compile to inline bytecode and monomorphized Rust loops (fusing `(a..b).select { ... }.map { ... }` directly over integer ranges without materializing range arrays or heap closures), reaching **`50.21x` (`10.27 ms` vs `515.49 ms`)** on `08_functional_pipeline.rb`.
> - **Zero-Allocation `Borrow<str>` Hash Specialization**: Insertion-ordered `RrHash<String, V>` and `VmHash` index string keys via `&str` without cloning `String` keys on lookup, containment, or in-place updates, while flow-sensitive `while idx < N` bounds proofs keep vocabulary arrays and frequency counters 100% unboxed.

---

## Architecture Overview

```mermaid
flowchart LR
    Src["Ruby Source (.rb / -e)"] --> Lex["Lexer, Labels & String Interp Scanner"]
    Lex --> Parse["Recursive-Descent + Pratt Parser"]
    Parse --> Norm["AST Normalizer (Implicit Returns, case/when, Blocks)"]

    Norm --> VMComp["Register-Fused Bytecode Compiler"]
    VMComp --> IR["64-Bit Bytecode IR (Superinstructions + Inline Ivar Vtables)"]
    IR --> VM["Quiet NaN-Boxed Arena VM (run / -e / repl)"]

    Norm --> Infer["Fixed-Point Type + Flow-Sensitive Bounds Inference"]
    Infer --> Codegen["Type-Specializing Safe Rust Codegen"]
    Codegen --> Cache{"SHA-256 Merkle Cache (.rubyrust-cache)"}
    Cache -- "Cache Hit (~6 ms)" --> Bin["Standalone Native Binary"]
    Cache -- "Cache Miss" --> Rustc["rustc -O3 -C target-cpu=native"]
    Rustc --> Bin
```

### Key Compiler & VM Internals

- **IEEE-754 Quiet NaN-Boxed VM Values (`src/vm.rs`)**: Every runtime value inside the VM is an 8-byte `Copy` `Val(u64)` with zero `Drop` glue, zero `Rc` reference-counting overhead, and zero `RefCell` flags. Doubles are unboxed IEEE-754 `f64` bit patterns; 48-bit signed integers (`±140.7 trillion`), booleans, `nil`, symbols, and arena handles (`strings`, `arrays`, `hashes`, `objects`) are encoded inside negative quiet-NaN bit patterns (`0xfff8..0xffff`).
- **Register-Fused Superinstructions & Inline Accessors (`src/bytecode.rs`, `src/compiler.rs`)**: Hot Ruby idioms compile into single-dispatch register instructions (`ADD_REG`, `SUB_REG`, `MUL_REG`, `INC_LOCAL_IMM`, `LOCAL_SUB_IMM`, `ARRAY_GET_LOC`, `ARRAY_SET_LOC`, `ARRAY_PUSH_LOC`, `JMP_LOC_GE_IMM`, `JMP_LOC_GE_LOC`, `JMP_LOC_GT_LOC`) and O(1) class `vtable` entries with specialized inline `@ivar` load/store descriptors.
- **Whole-Program Type & Nullability Inference (`src/types.rs`)**: Fixed-point dataflow propagation infers concrete static types (`Int(i64)`, `Float(f64)`, `Bool`, `String`, `Nullable<T>`, `Array<T>`, `Hash<K, V>`, `Class`) with flow-sensitive dense-write proofs (`for i in 0...N`, `while i < N`, `while j <= limit`, numeric comparison bounds) and `Nullable<T> || T -> T` unwrapping—requiring zero type annotations in Ruby.
- **100% Safe Rust AOT Codegen (`src/codegen_rust.rs`)**: Unboxed primitives compile to native `i64`/`f64`/`bool` SSA variables; class primitive fields compile to zero-cost `Cell<T>` inside `Rc<Struct>`; arrays and insertion-ordered hashes compile to `RrVec<T>` and `RrHash<K, V>`—with zero `unsafe` blocks anywhere in `rubyrust` or generated code.
- **Exact CRuby Semantics (`src/value.rs`)**: Preserves Ruby floor division (`-7 / 2 == -4`), Euclidean/floor modulo sign rules (`-7 % 2 == 1`), single-evaluation value-preserving short-circuit `&&`/`||`, left-to-right assignment evaluation order, unified buffered `stdout` across `puts`/`print`/`p`, Ruby float formatting (`3.0` -> `"3.0"`), `{k=>v}` hash formatting, string interpolation `"#{expr}"`, and `sprintf` / `"%.9f" % [a, b]`.

---

## Quick Start & CLI Usage

### Prerequisites

- **Rust** `1.75+` (`rustc` & `cargo` on `PATH`)
- **Ruby** `3.0+` *(optional — only needed when running head-to-head parity comparisons in `rubyrust bench`)*

### Build from Source (or Download Prebuilt Release)

Prebuilt archives with SHA-256 checksums are published on the [GitHub Releases](https://github.com/ChiefVenzox/RubyRust/releases) page, or build directly with Cargo:

```bash
git clone https://github.com/ChiefVenzox/RubyRust.git
cd RubyRust
cargo build --release
```

### CLI Commands

```bash
# 1. Execute a Ruby script immediately on the 64-bit NaN-Boxed Bytecode VM
./target/release/rubyrust run examples/hello_rubyrust.rb

# 2. Evaluate inline Ruby expressions directly (Bytecode VM or Native AOT)
./target/release/rubyrust -e 'puts((1..10).select { |x| x.odd? }.map { |x| x * x }.sum)'
./target/release/rubyrust --aot -e 'h = {a: 21}; puts h[:a] * 2'

# 3. Launch the interactive RubyRust VM shell
./target/release/rubyrust repl

# 4. Compile to a native -O3 binary (cached via SHA-256) and execute immediately
./target/release/rubyrust exec benchmarks/suite/08_functional_pipeline.rb

# 5. Build a standalone native executable binary
./target/release/rubyrust build benchmarks/suite/04_nbody_simulation.rb -o nbody_native
./nbody_native

# 6. Inspect inferred static types for all constants, classes, @ivars, and methods
./target/release/rubyrust check benchmarks/suite/04_nbody_simulation.rb

# 7. Disassemble the compiled Register/Stack Bytecode IR
./target/release/rubyrust disasm benchmarks/suite/01_fibonacci_recursive.rb

# 8. Inspect the generated type-specialized Rust source code
./target/release/rubyrust transpile benchmarks/suite/07_hash_frequency.rb
```

### Example: Static Type Inference & Bytecode Disassembly

Running `rubyrust disasm benchmarks/suite/01_fibonacci_recursive.rb` shows how `fib(n)` compiles down to just 9 instructions with fused immediate comparisons and register arithmetic:

```text
=== RubyRust NaN-Boxed Register/Stack Bytecode IR (2 functions, 0 classes, 0 globals) ===

fn #0 fib (arity=1, locals=1):
  0000  JMP_LOC_GE_IMM  r0 >= 2 -> 0003
  0001  GET_LOCAL       r0 (n)
  0002  Return
  0003  LOCAL_SUB_IMM   r0, 1
  0004  CALL_DIRECT     #0 (fib) argc=1
  0005  LOCAL_SUB_IMM   r0, 2
  0006  CALL_DIRECT     #0 (fib) argc=1
  0007  Add
  0008  Return
```

Running `rubyrust check benchmarks/suite/04_nbody_simulation.rb` automatically infers unboxed `Float(f64)` and `Array<Body>` signatures from plain, unannotated Ruby:

```text
Constants:
  const DAYS_PER_YEAR      : Float(f64)
  const PI                 : Float(f64)
  const SOLAR_MASS         : Float(f64)

Classes:
  class Body
    @x, @y, @z             : Float(f64)
    @vx, @vy, @vz, @mass   : Float(f64)
    def initialize(x: Float(f64), y: Float(f64), z: Float(f64), ...) -> Nil

Functions:
  def offset_momentum(bodies: Array<Body>) -> Nil
  def total_energy(bodies: Array<Body>) -> Float(f64)
  def advance_system(bodies: Array<Body>, dt: Float(f64), steps: Int(i64)) -> Nil
```

---

## Reproducing the Benchmarks & Regenerating GIFs

Nothing in `docs/assets/` is hand-drawn or mocked. Anyone can re-run the 8-workload benchmark suite and regenerate all four animated GIFs on their own hardware:

```bash
# 1. Run CRuby parity, P2 regression & v0.2 feature test suites
cargo test --release --all-targets

# 2. Run the 8-workload benchmark suite (writes benchmarks/results/latest.json & latest.md)
./target/release/rubyrust bench --runs 5

# 3. Regenerate all 4 animated GIFs in docs/assets/ directly from latest.json (requires Pillow)
python3 scripts/generate_benchmark_gifs.py
```

---

## Supported Ruby Language Subset

| Category | Supported Ruby Constructs |
| :--- | :--- |
| **Primitives & Literals** | `Integer` (`1_000_000`, `0xff`, `0b1010`), `Float` (`3.14`, `1.5e-5`), `true`, `false`, `nil`, `String` (`'...'`, `"..."`), `:symbols`, hash labels (`key: val`) |
| **Strings & Formatting** | Interpolation `"Result: #{expr}"`, `sprintf(fmt, ...)` / `fmt % val` (`%.9f`, `%d`, `%x`, `%e`, `%s`), `+`, `*`, `[]`, `.length`, `.upcase`, `.downcase`, `.reverse`, `.include?` |
| **Operators** | `+`, `-`, `*`, `/` *(floor div)*, `%` *(floor mod)*, `**`, `&`, `\|`, `^`, `<<`, `>>`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`/`and`, `\|\|`/`or`, `!`/`not`, `+=`, `-=`, `*=`, `/=`, `%=`, ternary `? :` |
| **Control Flow & Pattern Branching** | `if` / `elsif` / `else` / `end`, `unless`, `case` / `when` *(multi-value `when a, b` & range patterns `when 200..299`, `when 400...500`)*, expression-position `x = if/case ... end`, statement modifiers (`return n if n < 2`, `break if ...`, `next if ...`), `while`, `until`, `for x in a..b` / `a...b` |
| **Blocks & `Enumerable`** | Both `do \|x\| ... end` and `{ \|x\| ... }` blocks with multi-line fluent `.method` chaining: `n.times`, `(a..b).each`, `arr.each`, `.map` / `.collect`, `.select` / `.filter`, `.reject`, `.count { ... }`, `.any? { ... }`, `.all? { ... }`, `(a..b).to_a` |
| **Functions** | `def name(a, b = default)` with Ruby implicit tail returns, explicit `return`, mutual & self recursion |
| **Classes & OOP** | `class Name`, `initialize`, `@ivar` instance fields, `attr_accessor`, `attr_reader`, custom getters/setters (`def x=(v)`), `self`, `ClassName.new(...)` |
| **Arrays, Hashes & Intrinsics** | `[...]`, `Array.new(len, fill)`, `arr[i]` *(including negative indices `arr[-1]`)*, `arr[i] = v`, `+`, `.push` / `<<`, `.pop`, `.first`, `.last`, `.count`, `.length`/`.size`, `.sum`, `.min`, `.max`, `.reverse`, `.empty?`, `.include?`, `{k => v}` / `{k: v}` / `Hash.new`, `h[k]`, `h[k] = v`, `.key?`/`.has_key?`, `.keys`, `.values`, `.fetch`, `.delete`, `Math.sqrt/sin/cos/tan/log/exp/abs`, `Process.clock_gettime` |

---

## Project Layout

```text
RubyRust/
├── Cargo.toml                         # Zero-dependency Rust crate configuration (v0.2.0)
├── CHANGELOG.md & SECURITY.md         # Release history & security disclosure policy
├── .github/workflows/
│   ├── ci.yml                         # Ubuntu + macOS build, lint & CRuby parity CI
│   └── release.yml                    # Automated Linux/macOS binary release & SHA-256 publisher
├── src/
│   ├── token.rs & lexer.rs            # Ruby lexer, hash labels & string interpolation scanner
│   ├── ast.rs & parser.rs             # Recursive-descent + Pratt parser, case/when & block lowering
│   ├── types.rs                       # Fixed-point whole-program type & flow-sensitive bounds inference
│   ├── bytecode.rs & compiler.rs      # 3-address & superinstruction bytecode compiler + disassembler
│   ├── value.rs & vm.rs               # 64-bit Quiet NaN-Boxed Bytecode VM + inline @ivar vtables
│   ├── codegen_rust.rs                # Type-specializing Ruby -> Safe Native Rust AOT compiler
│   ├── cache.rs                       # Pure-Rust FIPS 180-4 SHA-256 binary build cache
│   ├── bench.rs                       # Multi-engine benchmark harness & JSON/Markdown telemetry writer
│   └── main.rs                        # CLI entrypoint (run, -e, repl, exec, build, transpile, disasm, check, bench)
├── benchmarks/
│   ├── suite/                         # 8 unmodified Ruby benchmark scripts (.rb)
│   └── results/                       # Real measured JSON & Markdown telemetry
├── examples/                          # Example Ruby programs (Vector3, Collatz, ASCII Sphere Raycaster)
├── scripts/generate_benchmark_gifs.py # Reproducible Pillow renderer for animated benchmark GIFs
├── docs/assets/                       # Real-data animated benchmark GIFs displayed in README
└── tests/                             # 22 CRuby parity, P2 semantic regression & v0.2 feature tests
```

---

## License

Released under the [MIT License](LICENSE). Copyright (c) 2026 Hakan Batuhan Kaba.
