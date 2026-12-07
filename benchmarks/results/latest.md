# RubyRust Real Benchmark Telemetry

- **CPU**: `AMD EPYC 9V74 80-Core Processor`
- **OS**: `Linux 6.18.64`
- **CRuby Baseline**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux]`
- **Rust Compiler**: `rustc 1.100.1 (20ddd0171 2026-11-25)`
- **Methodology**: 1 warmup + 5 timed process executions per engine, strict `stdout` parity verification

| Workload | CRuby (median) | RubyRust VM | RubyRust AOT | VM Speedup | AOT Speedup | CRuby RSS | AOT RSS | Verified Output |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **Fibonacci(35) Recursive** | 892.75 ms | 600.67 ms | **26.27 ms** | **1.49x** | **33.99x** | 14.0 MB | 8.1 MB | `fib(35) = 9227465` ✓ |
| **Mandelbrot 400x400** | 2038.15 ms | 1200.41 ms | **49.41 ms** | **1.70x** | **41.25x** | 14.0 MB | 8.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **Prime Sieve (5,000,000)** | 402.17 ms | 295.92 ms | **17.77 ms** | **1.36x** | **22.63x** | 52.1 MB | 8.1 MB | `primes(<=5000000) = 348513` ✓ |
| **N-Body Physics (200k)** | 1268.85 ms | 937.32 ms | **33.66 ms** | **1.35x** | **37.69x** | 14.2 MB | 8.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **Quicksort (250k Ints)** | 303.18 ms | 203.14 ms | **28.18 ms** | **1.49x** | **10.76x** | 15.9 MB | 8.1 MB | `quicksort(250k) = 1074856771` ✓ |
| **OOP Particles (2M Calls)** | 350.50 ms | 281.42 ms | **7.13 ms** | **1.25x** | **49.15x** | 14.8 MB | 8.1 MB | `particles_ke = 2485841.4837` ✓ |
| **Hash Analytics (600k Ops)** | 103.94 ms | 54.60 ms | **23.21 ms** | **1.90x** | **4.48x** | 14.1 MB | 8.1 MB | `unique=2048 top=213 hits=300000 score=731072` ✓ |
| **Enumerable Pipeline (1.8M)** | 214.48 ms | 150.57 ms | **3.59 ms** | **1.42x** | **59.72x** | 24.2 MB | 8.1 MB | `pipeline_rounds=12 span=150000 checksum=1615174391` ✓ |
| **String Indexing (200k)** | 85.32 ms | 109.81 ms | **94.08 ms** | **0.78x** | **0.91x** | 14.0 MB | 8.1 MB | `string_index(200000) = 15384` ✓ |
| **Dense Array Access (700k)** | 74.15 ms | 37.75 ms | **2.28 ms** | **1.96x** | **32.51x** | 15.5 MB | 8.1 MB | `dense_array(200000,500000) = 90106384` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.43x** | **18.61x** | — | — | **100% Match** |
