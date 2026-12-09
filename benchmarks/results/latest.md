# RubyRust Real Benchmark Telemetry

- **CPU**: `AMD EPYC 9V74 80-Core Processor`
- **OS**: `Linux 6.18.64`
- **CRuby Baseline**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux]`
- **Rust Compiler**: `rustc 1.100.1 (20ddd0171 2026-11-25)`
- **Methodology**: 1 warmup + 5 timed process executions per engine, strict `stdout` parity verification

| Workload | CRuby (median) | RubyRust VM | RubyRust AOT | VM Speedup | AOT Speedup | CRuby RSS | AOT RSS | Verified Output |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **Fibonacci(35) Recursive** | 862.02 ms | 628.31 ms | **26.80 ms** | **1.37x** | **32.16x** | 13.9 MB | 8.1 MB | `fib(35) = 9227465` ✓ |
| **Mandelbrot 400x400** | 2038.49 ms | 1207.56 ms | **47.64 ms** | **1.69x** | **42.79x** | 13.9 MB | 8.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **Prime Sieve (5,000,000)** | 370.93 ms | 316.14 ms | **21.23 ms** | **1.17x** | **17.47x** | 51.9 MB | 8.1 MB | `primes(<=5000000) = 348513` ✓ |
| **N-Body Physics (200k)** | 1304.23 ms | 911.20 ms | **31.83 ms** | **1.43x** | **40.98x** | 14.1 MB | 8.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **Quicksort (250k Ints)** | 280.30 ms | 189.20 ms | **24.95 ms** | **1.48x** | **11.24x** | 15.8 MB | 8.1 MB | `quicksort(250k) = 1074856771` ✓ |
| **OOP Particles (2M Calls)** | 341.99 ms | 294.17 ms | **7.52 ms** | **1.16x** | **45.45x** | 14.6 MB | 8.1 MB | `particles_ke = 2485841.4837` ✓ |
| **Hash Analytics (600k Ops)** | 93.96 ms | 53.10 ms | **22.80 ms** | **1.77x** | **4.12x** | 14.0 MB | 8.1 MB | `unique=2048 top=213 hits=300000 score=731072` ✓ |
| **Enumerable Pipeline (1.8M)** | 212.81 ms | 142.47 ms | **3.72 ms** | **1.49x** | **57.28x** | 23.9 MB | 8.1 MB | `pipeline_rounds=12 span=150000 checksum=1615174391` ✓ |
| **String Indexing (200k)** | 80.71 ms | 41.21 ms | **6.50 ms** | **1.96x** | **12.42x** | 13.9 MB | 8.1 MB | `string_index(200000) = 15384` ✓ |
| **Dense Array Access (700k)** | 67.77 ms | 35.89 ms | **2.28 ms** | **1.89x** | **29.69x** | 15.4 MB | 8.1 MB | `dense_array(200000,500000) = 90106384` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.52x** | **23.13x** | — | — | **100% Match** |
