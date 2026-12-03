<p align="center">
  <img src="docs/assets/hero-live-race.gif" alt="RubyRust Real-Time Multi-Engine Benchmark Race vs CRuby 3.2.3" width="920" />
</p>

<h1 align="center">RubyRust (<code>rubyrust</code>)</h1>

<p align="center">
  <strong>Hybrid 64-Bit NaN-Boxed Ruby Bytecode Virtual Machine &amp; Whole-Program Type-Specializing Native Rust AOT Compiler</strong>
</p>

<p align="center">
  <a href="https://github.com/ChiefVenzox/RubyRust/actions/workflows/ci.yml"><img src="https://github.com/ChiefVenzox/RubyRust/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/rust-1.75%2B%20(zero%20deps)-F74C00?logo=rust" alt="Rust Zero Dependencies" />
  <img src="https://img.shields.io/badge/parity-CRuby%203.2%20verified-CC342D?logo=ruby" alt="CRuby Parity Verified" />
  <img src="https://img.shields.io/badge/AOT%20GeoMean-23.30x%20faster%20(peak%2046.18x)-10B981" alt="23.30x AOT Speedup" />
  <img src="https://img.shields.io/badge/unsafe%20blocks-0-brightgreen" alt="Zero Unsafe Rust" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
</p>

---

**RubyRust** (`rubyrust`) is a dual-engine Ruby execution and compilation toolchain written from scratch in **100% safe, zero-dependency Rust**. It runs standard `.rb` programs through two complementary execution engines verified bit-for-bit against **CRuby**:

1. **`rubyrust run` — 64-Bit NaN-Boxed Register/Stack Bytecode VM**: Compiles Ruby source in memory to compact 3-address & immediate-fused bytecode and executes immediately with a **4.20 ms cold start** (**21.8x faster** startup than CRuby 3.2.3) and **1.14x geometric-mean speedup** across compute workloads with zero `rustc` wait time.
2. **`rubyrust build` / `rubyrust exec` — Whole-Program Type-Specializing Native AOT Compiler**: Performs fixed-point static type inference and per-alias-group bounds/nullability specialization across Ruby constants, functions, arrays, and classes, emitting unboxed safe Rust (`i64`, `f64`, `Option<T>`, `Cell<T>` object fields, `RrVec<T>`) compiled with `rustc -O3 -C target-cpu=native` and backed by a deterministic **FIPS 180-4 SHA-256 binary cache** (`.rubyrust-cache/`). Achieves a **23.30x geometric-mean speedup** (up to **46.18x faster**) and up to **6.4x lower peak resident memory (RSS)** than CRuby 3.2.3.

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
| **[Fibonacci(35) Recursive](benchmarks/suite/01_fibonacci_recursive.rb)** | 1,340.70 ms | 1,196.16 ms | **46.42 ms** | **1.12x** | **28.88x** | 20.5 MB | 9.1 MB | `fib(35) = 9227465` ✓ |
| **[Mandelbrot 400x400](benchmarks/suite/02_mandelbrot_fractal.rb)** | 2,688.27 ms | 2,395.74 ms | **87.54 ms** | **1.12x** | **30.71x** | 20.6 MB | 9.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **[Prime Sieve (5,000,000)](benchmarks/suite/03_prime_sieve.rb)** | 910.78 ms | 619.53 ms | **72.32 ms** | **1.47x** | **12.59x** | 58.8 MB | **9.2 MB** | `primes(<=5000000) = 348513` ✓ |
| **[N-Body Physics (200k)](benchmarks/suite/04_nbody_simulation.rb)** | 2,458.68 ms | 2,792.04 ms | **53.24 ms** | 0.88x | **46.18x** | 20.5 MB | 9.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **[Quicksort (250k Ints)](benchmarks/suite/05_quicksort_array.rb)** | 445.71 ms | 407.34 ms | **53.29 ms** | **1.09x** | **8.36x** | 22.5 MB | 9.2 MB | `quicksort(250k) = 1074856771` ✓ |
| **[OOP Particles (2M Calls)](benchmarks/suite/06_oop_particles.rb)** | 645.96 ms | 528.02 ms | **17.44 ms** | **1.22x** | **37.05x** | 21.4 MB | 9.1 MB | `particles_ke = 2485841.4837` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.14x** | **23.30x** | **27.4 MB** *(avg)* | **9.2 MB** *(avg)* | **6/6 Match (100%)** |

#### Cold-Start, Build & SHA-256 Cache Telemetry

| Execution Mode | Command | Median Wall Time | Peak RSS Memory | Notes |
| :--- | :--- | ---: | ---: | :--- |
| **CRuby 3.2.3 Cold Start** | `ruby script.rb` | 91.44 ms | 20.5 MB | Standard Ruby VM initialization |
| **RubyRust Bytecode VM** | `rubyrust run script.rb` | **4.20 ms** | **9.2 MB** | **21.8x faster** startup, zero external build step |
| **RubyRust Cached Native CLI** | `rubyrust exec script.rb` | **5.71 ms** | **9.2 MB** | SHA-256 cache hit in `.rubyrust-cache/` (cold `rustc -O3` build: ~385–898 ms once) |
| **Standalone AOT Native Binary** | `./script` | **2.75 ms** | **9.1 MB** | **33.3x faster** startup, zero runtime dependencies |

> **Engineering Note on VM vs. AOT Trade-offs**: Notice that on `04_nbody_simulation.rb`, the interpreted Bytecode VM runs at `0.88x` of CRuby (`2,792.04 ms` vs `2,458.68 ms`) because `attr_accessor` getters and setters (`bi.vx`, `bi.vx = ...`) execute millions of distinct bytecode method frames per timestep, whereas CRuby 3.2 uses specialized inline ivar caches for `attr_accessor`. When compiled through `rubyrust build` (AOT), whole-program type inference specializes every `Body` coordinate and velocity field into zero-overhead `std::cell::Cell<f64>` slots and inlines every getter/setter into flat AVX2/FMA scalar registers—accelerating the exact same `.rb` file to **`53.24 ms` (`46.18x` faster than CRuby)**.

---

## Architecture Overview

```mermaid
flowchart LR
    Src["Ruby Source (.rb)"] --> Lex["Lexer & String Interp Scanner"]
    Lex --> Parse["Recursive-Descent + Pratt Parser"]
    Parse --> Norm["AST Normalizer (Implicit Returns, Desugaring)"]

    Norm --> VMComp["Register-Fused Bytecode Compiler"]
    VMComp --> IR["64-Bit Bytecode IR (3-Addr & Superinstructions)"]
    IR --> VM["Quiet NaN-Boxed Arena VM (rubyrust run)"]

    Norm --> Infer["Fixed-Point Whole-Program Type Inference"]
    Infer --> Codegen["Type-Specializing Safe Rust Codegen"]
    Codegen --> Cache{"SHA-256 Merkle Cache (.rubyrust-cache)"}
    Cache -- "Cache Hit (~6 ms)" --> Bin["Standalone Native Binary"]
    Cache -- "Cache Miss" --> Rustc["rustc -O3 -C target-cpu=native"]
    Rustc --> Bin
```

### Key Compiler & VM Internals

- **IEEE-754 Quiet NaN-Boxed VM Values (`src/vm.rs`)**: Every runtime value inside the VM is an 8-byte `Copy` `Val(u64)` with zero `Drop` glue, zero `Rc` reference-counting overhead, and zero `RefCell` flags. Doubles are unboxed IEEE-754 `f64` bit patterns; 48-bit signed integers (`±140.7 trillion`), booleans, `nil`, and arena handles (`strings`, `arrays`, `objects`) are encoded inside negative quiet-NaN bit patterns (`0xfff9..0xffff`).
- **Register-Fused Superinstructions (`src/bytecode.rs`, `src/compiler.rs`)**: Frequently executed Ruby idioms compile directly into single-dispatch register instructions (`ADD_REG`, `SUB_REG`, `MUL_REG`, `INC_LOCAL_IMM`, `LOCAL_SUB_IMM`, `ARRAY_GET_LOC`, `ARRAY_SET_LOC`, `JMP_LOC_GE_IMM`, `JMP_LOC_GE_LOC`, `JMP_LOC_GT_LOC`) and O(1) flat class `vtable` lookups.
- **Whole-Program Type Inference (`src/types.rs`)**: Fixed-point dataflow propagation infers concrete static types (`Int(i64)`, `Float(f64)`, `Bool`, `String`, `Array<T>`, `Class`) across constants, functions, array mutations (`[]` unified with `.push(x)`), and `@ivar` class fields without requiring type annotations in Ruby.
- **100% Safe Rust AOT Codegen (`src/codegen_rust.rs`)**: Unboxed primitives compile to native `i64`/`f64`/`bool` SSA variables; class primitive fields compile to zero-cost `Cell<T>` inside `Rc<Struct>` so aliased object references (such as pairwise planetary bodies `bi` and `bj`) mutate safely in 1 machine instruction without `RefCell` borrow conflicts or `unsafe` blocks.
- **Exact CRuby Numeric & Formatting Semantics (`src/value.rs`)**: Preserves Ruby floor division (`-7 / 2 == -4`), Euclidean/floor modulo sign rules (`-7 % 2 == 1`), Ruby float formatting (`3.0` -> `"3.0"`), string interpolation `"#{expr}"`, and `sprintf` / `"%.9f" % [a, b]`.

---

## Quick Start & CLI Usage

### Prerequisites

- **Rust** `1.75+` (`rustc` & `cargo` on `PATH`)
- **Ruby** `3.0+` *(optional — only needed when running head-to-head parity comparisons in `rubyrust bench`)*

### Build from Source

```bash
git clone https://github.com/ChiefVenzox/RubyRust.git
cd RubyRust
cargo build --release
```

### CLI Commands

```bash
# 1. Execute a Ruby script immediately on the 64-bit NaN-Boxed Bytecode VM
./target/release/rubyrust run examples/hello_rubyrust.rb

# 2. Compile to a native -O3 binary (cached via SHA-256) and execute immediately
./target/release/rubyrust exec benchmarks/suite/01_fibonacci_recursive.rb

# 3. Build a standalone native executable binary
./target/release/rubyrust build benchmarks/suite/04_nbody_simulation.rb -o nbody_native
./nbody_native

# 4. Inspect inferred static types for all constants, classes, @ivars, and methods
./target/release/rubyrust check benchmarks/suite/04_nbody_simulation.rb

# 5. Disassemble the compiled Register/Stack Bytecode IR
./target/release/rubyrust disasm benchmarks/suite/01_fibonacci_recursive.rb

# 6. Inspect the generated type-specialized Rust source code
./target/release/rubyrust transpile examples/hello_rubyrust.rb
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

Nothing in `docs/assets/` is hand-drawn or mocked. Anyone can re-run the benchmark suite and regenerate all four animated GIFs on their own hardware:

```bash
# 1. Run CRuby parity & unit tests
cargo test --release

# 2. Run the 6-workload benchmark suite (writes benchmarks/results/latest.json & latest.md)
./target/release/rubyrust bench --runs 5

# 3. Regenerate all 4 animated GIFs in docs/assets/ directly from latest.json (requires Pillow)
python3 scripts/generate_benchmark_gifs.py
```

---

## Supported Ruby Language Subset

| Category | Supported Ruby Constructs |
| :--- | :--- |
| **Primitives & Literals** | `Integer` (`1_000_000`, `0xff`, `0b1010`), `Float` (`3.14`, `1.5e-5`), `true`, `false`, `nil`, `String` (`'...'`, `"..."`), `:symbols` |
| **Strings & Formatting** | Interpolation `"Result: #{expr}"`, `sprintf(fmt, ...)` / `fmt % val` (`%.9f`, `%d`, `%x`, `%e`, `%s`), `+`, `*`, `[]`, `.length`, `.upcase`, `.downcase`, `.reverse`, `.include?` |
| **Operators** | `+`, `-`, `*`, `/` *(floor div)*, `%` *(floor mod)*, `**`, `&`, `\|`, `^`, `<<`, `>>`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`/`and`, `\|\|`/`or`, `!`/`not`, `+=`, `-=`, `*=`, `/=`, `%=`, ternary `? :` |
| **Control Flow & Loops** | `if` / `elsif` / `else` / `end`, `unless`, statement modifiers (`return n if n < 2`, `break if ...`, `next if ...`), `while`, `until`, `for x in a..b` / `a...b`, `n.times do \|i\|`, `(a...b).each do \|i\|`, `arr.each do \|x\|` |
| **Functions** | `def name(a, b = default)` with Ruby implicit tail returns, explicit `return`, mutual & self recursion |
| **Classes & OOP** | `class Name`, `initialize`, `@ivar` instance fields, `attr_accessor`, `attr_reader`, custom getters/setters (`def x=(v)`), `self`, `ClassName.new(...)` |
| **Arrays & Intrinsics** | `[...]`, `Array.new(len, fill)`, `arr[i]` *(including negative indices `arr[-1]`)*, `arr[i] = v`, `.push` / `<<`, `.pop`, `.length`/`.size`, `.sum`, `.min`, `.max`, `.reverse`, `.empty?`, `.include?`, `Math.sqrt/sin/cos/tan/log/exp/abs`, `Process.clock_gettime` |

---

## Project Layout

```text
RubyRust/
├── Cargo.toml                         # Zero-dependency Rust crate configuration
├── src/
│   ├── token.rs & lexer.rs            # Ruby lexer + string interpolation scanner
│   ├── ast.rs & parser.rs             # Recursive-descent + Pratt parser & AST normalizer
│   ├── types.rs                       # Fixed-point whole-program static type inference
│   ├── bytecode.rs & compiler.rs      # 3-address & superinstruction bytecode compiler + disassembler
│   ├── value.rs & vm.rs               # 64-bit Quiet NaN-Boxed Bytecode VM + Ruby stdlib helpers
│   ├── codegen_rust.rs                # Type-specializing Ruby -> Safe Native Rust AOT compiler
│   ├── cache.rs                       # Pure-Rust FIPS 180-4 SHA-256 binary build cache
│   ├── bench.rs                       # Multi-engine benchmark harness & JSON/Markdown telemetry writer
│   └── main.rs                        # CLI entrypoint (run, exec, build, transpile, disasm, check, bench)
├── benchmarks/
│   ├── suite/                         # 6 unmodified Ruby benchmark scripts (.rb)
│   └── results/                       # Real measured JSON & Markdown telemetry
├── examples/                          # Example Ruby programs (Vector3, Collatz, ASCII Sphere Raycaster)
├── scripts/generate_benchmark_gifs.py # Reproducible Pillow renderer for animated benchmark GIFs
├── docs/assets/                       # Real-data animated benchmark GIFs displayed in README
└── tests/parity_tests.rs              # Automated CRuby vs VM vs AOT output parity test suite
```

---

## License

Released under the [MIT License](LICENSE). Copyright (c) 2026 Hakan Batuhan Kaba.
