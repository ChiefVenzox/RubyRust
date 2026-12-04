# RubyRust Real Benchmark Telemetry

- **CPU**: `Intel(R) Xeon(R) CPU @ 2.30GHz`
- **OS**: `Linux 6.18.65`
- **CRuby Baseline**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux-gnu]`
- **Rust Compiler**: `rustc 1.100.0 (0ef1bc386 2026-11-09)`
- **Methodology**: 1 warmup + 5 timed process executions per engine, strict `stdout` parity verification

| Workload | CRuby (median) | RubyRust VM | RubyRust AOT | VM Speedup | AOT Speedup | CRuby RSS | AOT RSS | Verified Output |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **Fibonacci(35) Recursive** | 1351.39 ms | 1341.98 ms | **47.37 ms** | **1.01x** | **28.53x** | 20.5 MB | 9.2 MB | `fib(35) = 9227465` ✓ |
| **Mandelbrot 400x400** | 2734.63 ms | 2681.05 ms | **89.90 ms** | **1.02x** | **30.42x** | 20.6 MB | 9.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **Prime Sieve (5,000,000)** | 970.70 ms | 679.91 ms | **80.38 ms** | **1.43x** | **12.08x** | 58.8 MB | 9.1 MB | `primes(<=5000000) = 348513` ✓ |
| **N-Body Physics (200k)** | 2452.52 ms | 2001.18 ms | **53.28 ms** | **1.23x** | **46.03x** | 20.6 MB | 9.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **Quicksort (250k Ints)** | 482.59 ms | 427.63 ms | **58.76 ms** | **1.13x** | **8.21x** | 22.5 MB | 9.1 MB | `quicksort(250k) = 1074856771` ✓ |
| **OOP Particles (2M Calls)** | 645.26 ms | 570.50 ms | **17.04 ms** | **1.13x** | **37.87x** | 21.2 MB | 9.1 MB | `particles_ke = 2485841.4837` ✓ |
| **Hash Analytics (600k Ops)** | 191.24 ms | 104.13 ms | **43.38 ms** | **1.84x** | **4.41x** | 20.6 MB | 9.1 MB | `unique=2048 top=213 hits=300000 score=731072` ✓ |
| **Enumerable Pipeline (1.8M)** | 515.49 ms | 336.32 ms | **10.27 ms** | **1.53x** | **50.21x** | 30.5 MB | 9.0 MB | `pipeline_rounds=12 span=150000 checksum=1615174391` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.26x** | **20.66x** | — | — | **100% Match** |
