# RubyRust Real Benchmark Telemetry

- **CPU**: `Intel(R) Xeon(R) CPU @ 2.30GHz`
- **OS**: `Linux 6.18.65`
- **CRuby Baseline**: `ruby 3.2.3 (2024-01-18 revision 52bb2ac0a6) [x86_64-linux-gnu]`
- **Rust Compiler**: `rustc 1.100.0 (0ef1bc386 2026-11-09)`
- **Methodology**: 1 warmup + 5 timed process executions per engine, strict `stdout` parity verification

| Workload | CRuby (median) | RubyRust VM | RubyRust AOT | VM Speedup | AOT Speedup | CRuby RSS | AOT RSS | Verified Output |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| **Fibonacci(35) Recursive** | 1340.70 ms | 1196.16 ms | **46.42 ms** | **1.12x** | **28.88x** | 20.5 MB | 9.1 MB | `fib(35) = 9227465` ✓ |
| **Mandelbrot 400x400** | 2688.27 ms | 2395.74 ms | **87.54 ms** | **1.12x** | **30.71x** | 20.6 MB | 9.1 MB | `mandelbrot(400x400) = 16572474` ✓ |
| **Prime Sieve (5,000,000)** | 910.78 ms | 619.53 ms | **72.32 ms** | **1.47x** | **12.59x** | 58.8 MB | 9.2 MB | `primes(<=5000000) = 348513` ✓ |
| **N-Body Physics (200k)** | 2458.68 ms | 2792.04 ms | **53.24 ms** | **0.88x** | **46.18x** | 20.5 MB | 9.1 MB | `nbody = -0.169075164 -> -0.169083713` ✓ |
| **Quicksort (250k Ints)** | 445.71 ms | 407.34 ms | **53.29 ms** | **1.09x** | **8.36x** | 22.5 MB | 9.2 MB | `quicksort(250k) = 1074856771` ✓ |
| **OOP Particles (2M Calls)** | 645.96 ms | 528.02 ms | **17.44 ms** | **1.22x** | **37.05x** | 21.4 MB | 9.1 MB | `particles_ke = 2485841.4837` ✓ |
| **Geometric Mean** | **1.00x** | — | — | **1.14x** | **23.30x** | — | — | **100% Match** |
