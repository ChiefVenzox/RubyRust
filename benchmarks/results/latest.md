# RubyRust Real Benchmark Telemetry

- **CPU**: `Intel(R) Xeon(R) CPU @ 2.30GHz`
- **OS**: `Linux 6.18.65`
- **CRuby Baseline**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux-gnu]`
- **Rust Compiler**: `rustc 1.100.0 (0ef1bc386 2026-11-09)`
- **Methodology**: 1 warmup + 5 timed process executions per engine, strict `stdout` parity verification

| Workload | CRuby (median) | RubyRust VM | RubyRust AOT | VM Speedup | AOT Speedup | CRuby RSS | AOT RSS | Verified Output |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **Fibonacci(35) Recursive** | 1377.65 ms | 1247.63 ms | **38.89 ms** | **1.10x** | **35.43x** | 20.5 MB | 9.2 MB | `fib(35) = 9227465` ✓ |
| **Mandelbrot 400x400** | 2732.66 ms | 2457.95 ms | **94.62 ms** | **1.11x** | **28.88x** | 20.6 MB | 9.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **Prime Sieve (5,000,000)** | 975.14 ms | 637.57 ms | **75.71 ms** | **1.53x** | **12.88x** | 58.6 MB | 9.1 MB | `primes(<=5000000) = 348513` ✓ |
| **N-Body Physics (200k)** | 2505.18 ms | 2879.65 ms | **57.67 ms** | **0.87x** | **43.44x** | 20.6 MB | 9.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **Quicksort (250k Ints)** | 440.99 ms | 377.44 ms | **49.58 ms** | **1.17x** | **8.90x** | 22.5 MB | 9.1 MB | `quicksort(250k) = 1074856771` ✓ |
| **OOP Particles (2M Calls)** | 660.56 ms | 510.63 ms | **16.82 ms** | **1.29x** | **39.27x** | 21.4 MB | 9.2 MB | `particles_ke = 2485841.4837` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.16x** | **24.18x** | — | — | **100% Match** |
