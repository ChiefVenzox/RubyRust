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
  <img src="https://img.shields.io/badge/AOT%20GeoMean-23.13x%20faster-10B981" alt="23.13x AOT geometric mean speedup" />
  <img src="https://img.shields.io/badge/unsafe%20blocks-0-brightgreen" alt="Zero Unsafe Rust" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License" /></a>
</p>

---

**RubyRust** (`rubyrust`) is a dual-engine Ruby execution and compilation toolchain written from scratch in **100% safe, zero-dependency Rust**. It runs standard `.rb` programs and inline `-e` snippets through two complementary execution engines verified bit-for-bit against **CRuby**:

1. **`rubyrust run` / `rubyrust -e` / `rubyrust repl` — Bytecode VM**: Compiles Ruby source to compact register and stack bytecode and executes it without a native compilation step. On the measured suite, the VM beats CRuby 3.2.3 on **10/10 workloads**, with a **1.52x geometric mean speedup**.
2. **`rubyrust build` / `rubyrust exec` / `rubyrust --aot -e` — Native AOT compiler**: Infers types across Ruby functions, arrays, hashes, pipelines, and classes, then emits safe Rust compiled with `rustc -O3 -C target-cpu=native`. Its SHA-256 cache avoids recompilation on a hit. On the measured suite, AOT beats CRuby 3.2.3 on **10/10 workloads**, with a measured **23.13x geometric mean speedup**.

---

## Real Benchmark Results

The charts and animations below are generated from real process timings in [`benchmarks/results/latest.json`](benchmarks/results/latest.json). All ten unmodified Ruby workloads in [`benchmarks/suite/`](benchmarks/suite/) ran on CRuby, the RubyRust VM, and standalone AOT binaries. The benchmark runner requires identical stdout for every workload.

### Live Multi-Engine Race

<p align="center">
  <img src="docs/assets/hero-live-race.gif" alt="Measured execution race for ten RubyRust workloads" width="920" />
</p>

### New String and Array Benchmarks

The new [string indexing](benchmarks/suite/09_string_indexing.rb) workload makes 400,000 positive and negative character lookups. The new [dense array access](benchmarks/suite/10_dense_array_access.rb) workload performs 200,000 writes and 500,000 reads. The GIF below uses their measured medians; shorter bars mean less execution time.

<p align="center">
  <img src="docs/assets/new-benchmarks.gif" alt="Measured CRuby, VM, and AOT times for string indexing and dense array access" width="920" />
</p>

### Benchmark Session and Speedups

<p align="center">
  <img src="docs/assets/terminal-bench-session.gif" alt="RubyRust ten-workload benchmark session" width="920" />
</p>

<p align="center">
  <img src="docs/assets/speedup-breakdown.gif" alt="Measured speedups across ten RubyRust workloads" width="920" />
</p>

### Memory and Startup

<p align="center">
  <img src="docs/assets/memory-and-pipeline.gif" alt="Measured peak memory and startup latency" width="920" />
</p>

### Complete Measured Telemetry

- **Hardware**: `AMD EPYC 9V74 80-Core Processor`
- **Operating system**: `Linux 6.18.64`
- **Baseline interpreter**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux]`
- **Native backend**: `rustc 1.100.1 (20ddd0171 2026-11-25)` (`-C opt-level=3 -C codegen-units=1 -C target-cpu=native`)
- **Method**: One warmup and 5 timed process executions per engine; median wall time, kernel peak RSS, and required stdout equality. Performance figures apply to this machine and build.

| Workload | CRuby | VM | AOT | VM speed | AOT speed | CRuby RSS | AOT RSS | Verified output |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| **[Fibonacci(35) Recursive](benchmarks/suite/01_fibonacci_recursive.rb)** | 862.02 ms | 628.31 ms | **26.80 ms** | 1.37x | 32.16x | 13.9 MB | 8.1 MB | `fib(35) = 9227465` ✓ |
| **[Mandelbrot 400x400](benchmarks/suite/02_mandelbrot_fractal.rb)** | 2,038.49 ms | 1,207.56 ms | **47.64 ms** | 1.69x | 42.79x | 13.9 MB | 8.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **[Prime Sieve (5,000,000)](benchmarks/suite/03_prime_sieve.rb)** | 370.93 ms | 316.14 ms | **21.23 ms** | 1.17x | 17.47x | 51.9 MB | 8.1 MB | `primes(<=5000000) = 348513` ✓ |
| **[N-Body Physics (200k)](benchmarks/suite/04_nbody_simulation.rb)** | 1,304.23 ms | 911.20 ms | **31.83 ms** | 1.43x | 40.98x | 14.1 MB | 8.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **[Quicksort (250k Ints)](benchmarks/suite/05_quicksort_array.rb)** | 280.30 ms | 189.20 ms | **24.95 ms** | 1.48x | 11.24x | 15.8 MB | 8.1 MB | `quicksort(250k) = 1074856771` ✓ |
| **[OOP Particles (2M Calls)](benchmarks/suite/06_oop_particles.rb)** | 341.99 ms | 294.17 ms | **7.52 ms** | 1.16x | 45.45x | 14.6 MB | 8.1 MB | `particles_ke = 2485841.4837` ✓ |
| **[Hash Analytics (600k Ops)](benchmarks/suite/07_hash_frequency.rb)** | 93.96 ms | 53.10 ms | **22.80 ms** | 1.77x | 4.12x | 14.0 MB | 8.1 MB | `unique=2048 top=213 hits=300000 score=731072` ✓ |
| **[Enumerable Pipeline (1.8M)](benchmarks/suite/08_functional_pipeline.rb)** | 212.81 ms | 142.47 ms | **3.72 ms** | 1.49x | 57.28x | 23.9 MB | 8.1 MB | `pipeline_rounds=12 span=150000 checksum=1615174391` ✓ |
| **[String Indexing (200k)](benchmarks/suite/09_string_indexing.rb)** | 80.71 ms | 41.21 ms | **6.50 ms** | 1.96x | 12.42x | 13.9 MB | 8.1 MB | `string_index(200000) = 15384` ✓ |
| **[Dense Array Access (700k)](benchmarks/suite/10_dense_array_access.rb)** | 67.77 ms | 35.89 ms | **2.28 ms** | 1.89x | 29.69x | 15.4 MB | 8.1 MB | `dense_array(200000,500000) = 90106384` ✓ |
| **Geometric mean** | 1.00x | — | — | **1.52x** | **23.13x** | **19.1 MB** avg | **8.1 MB** avg | **10/10 match** |

#### Cold start and cache telemetry

| Execution mode | Median wall time | Peak RSS |
| :--- | ---: | ---: |
| CRuby | 39.78 ms | 13.9 MB |
| RubyRust VM | 1.56 ms | 8.1 MB |
| Cached AOT CLI | 1.98 ms | 8.1 MB |
| Standalone AOT binary | 0.78 ms | 8.1 MB |

The VM and AOT string index helpers use direct byte lookup for ASCII and character iteration for Unicode. AOT also borrows string receivers for side-effect-free indexes and compares an indexed character directly with a one-character literal. In a paired local process measurement, the AOT string workload fell from 78.91 ms to 9.50 ms with identical output. Dense array reads and writes avoid unnecessary `Rc` clones when the receiver and index expressions are safe to borrow. The table above contains the full-suite measurements for this machine.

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
    Cache -- "Cache Hit" --> Bin["Standalone Native Binary"]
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

Nothing in `docs/assets/` is hand-drawn or mocked. Anyone can re-run the 10-workload benchmark suite and regenerate all five animated GIFs on their own hardware:

```bash
# 1. Run CRuby parity, P2 regression & v0.2 feature test suites
cargo test --release --all-targets

# 2. Run the 10-workload benchmark suite (writes benchmarks/results/latest.json & latest.md)
./target/release/rubyrust bench --runs 5

# 3. Regenerate all 5 animated GIFs in docs/assets/ directly from latest.json (requires Pillow)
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
│   ├── suite/                         # 10 unmodified Ruby benchmark scripts (.rb)
│   └── results/                       # Real measured JSON & Markdown telemetry
├── examples/                          # Example Ruby programs (Vector3, Collatz, ASCII Sphere Raycaster)
├── scripts/generate_benchmark_gifs.py # Reproducible Pillow renderer for animated benchmark GIFs
├── docs/assets/                       # Real-data animated benchmark GIFs displayed in README
└── tests/                             # 22 CRuby parity, P2 semantic regression & v0.2 feature tests
```

---

## License

Released under the [MIT License](LICENSE). Copyright (c) 2026 Hakan Batuhan Kaba.
