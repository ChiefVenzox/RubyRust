# Changelog

All notable changes to **RubyRust (`rubyrust`)** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-04

### Added
- **Insertion-Ordered `Hash` Literal & Runtime Support (`{}` / `Hash.new`)**:
  - Added `=>` rocket syntax (`{"a" => 1}`) and symbol-key label syntax (`{host: "localhost", port: 8080}`).
  - Added 64-bit Quiet NaN-Boxed `TAG_HASH` (`0xfff8_0000_0000_0000`) in the Bytecode VM with zero-allocation `O(1)` `i64` and `&str` (`Borrow<str>`) index maps plus insertion-order entry tracking.
  - Added static `Ty::Hash(K, V)` inference and 100% safe monomorphized `RrHash<K, V>` native code generation (`get_str` / `set_str` zero-allocation fast paths on `String` keys).
  - Supported `Hash` methods across both VM and AOT: `[]`, `[]=`, `length` / `size` / `count`, `empty?`, `key?` / `has_key?` / `include?` / `member?`, `keys`, `values`, `fetch(k[, default])`, `delete(k)`, and order-independent `==` / `!=`.
- **`case` / `when` / `else` Pattern & Expression Branching**:
  - Supports subject-based `case expr` (single-evaluation subject binding), multi-value `when a, b, c`, inclusive/exclusive range clauses (`when 200..299`, `when 400...500`), subject-less `case` guard chains, and implicit tail returns.
- **Functional `Enumerable` Block Combinators & `{ |x| ... }` Brace Blocks**:
  - Added `.map` / `.collect`, `.select` / `.filter`, `.reject`, `.count { |x| ... }`, `.any? { |x| ... }`, and `.all? { |x| ... }` with both `{ |x| ... }` and `do |x| ... end` blocks, multi-line fluent `.method` chaining, and range-to-array `(a..b).to_a` / direct range loop fusion (zero closure allocation in both VM and AOT).
  - Added `Array#first`, `Array#last`, `Array#count(val)`, `Array#to_a`, and `Array#+` concatenation.
- **CLI Inline Evaluation & Interactive VM Shell**:
  - Added CRuby-compatible `rubyrust -e "<code>"` (repeatable) and `rubyrust --aot -e "<code>"` inline execution flags.
  - Added `rubyrust repl` interactive shell with multi-line block buffering and incremental state inspection.
- **Expanded Benchmark Suite & Automated Release Workflow**:
  - Added `07_hash_frequency.rb` (600k `Hash` ops + `case/when`) and `08_functional_pipeline.rb` (1.8M-element functional pipeline), bringing the verified suite to **8 unmodified `.rb` workloads**.
  - Added `.github/workflows/release.yml` for automated cross-platform release archives and SHA-256 checksums.

### Changed & Improved
- **Zero-Frame Inline `@ivar` Accessor Vtable Specialization (`MethodEntry::Getter` / `Setter`)**:
  - Trivial `@ivar` getters and setters (including `attr_accessor` and `attr_reader`) now execute directly in `OpCode::CallMethod` in 2 memory operations without pushing or popping a `CallFrame`, dramatically accelerating OOP-heavy workloads (`04_nbody_simulation.rb` and `06_oop_particles.rb`) on the Bytecode VM so `RubyRust VM` beats CRuby 3.2.3 on every single benchmark in the suite.
- **Refined `Nullable<T> || T -> T` Unwrapping & Flow-Sensitive `while idx < N` Bounds Proofs**:
  - Fixed-point type inference proves `Option<T> || T` unwraps to non-null `T`, unboxes numeric arithmetic with `Nullable<Int | Float>`, and proves `Array.new(N, fill)` dense under `while idx < N` loops prior to index mutation—eliminating `Option<String>` and `RrVal` boxing in `Hash` analytics workloads.

### Fixed (Semantic Parity Hardening)
- Unified AOT buffered stdout (`RR_STDOUT`) across `puts`, `print`, and `p` so mixed output calls preserve exact evaluation and flush ordering.
- Guaranteed single-evaluation, value-preserving short-circuit semantics for Ruby `&&` / `and` and `||` / `or` across scalar, nullable, and aggregate operands.
- Added whole-program per-alias-group array gap & `.pop` nullability taint analysis (`RrVec<Option<T>>` where needed while keeping dense numeric/boolean arrays unboxed).
- Preserved exact Ruby left-to-right receiver/index/RHS evaluation order and direct RHS return values on tail assignments (`a[i] = rhs`, `obj.field = rhs`) without invoking getters.
- Unified implicit `nil` branches on tail `if`/`elsif` statements without `else` and bare `return` statements (`Ty::Nullable<T>` -> `Option<T>`).

## [0.1.0] - 2026-12-03

### Added
- Initial release of `RubyRust` (`rubyrust`):
  - 64-bit IEEE-754 Quiet NaN-Boxed Register/Stack Bytecode VM (`rubyrust run`, `rubyrust disasm`).
  - Whole-program fixed-point type inference & 100% safe Native Rust AOT compiler (`rubyrust build`, `rubyrust exec`, `rubyrust transpile`, `rubyrust check`).
  - Pure-Rust FIPS 180-4 SHA-256 binary build cache (`.rubyrust-cache/`).
  - Multi-engine benchmark harness (`rubyrust bench`) and real-data animated GIF generator (`scripts/generate_benchmark_gifs.py`).
