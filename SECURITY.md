# Security Policy

## Supported Versions

The following versions of **RubyRust** receive active security updates:

| Version | Supported          |
| ------- | ------------------ |
| `0.2.x` | :white_check_mark: |
| `0.1.x` | :white_check_mark: |

## Security Model & Supply Chain

- **Zero External Runtime Crate Dependencies**: `rubyrust` is implemented entirely against the Rust standard library (`std`), eliminating third-party transitive crate supply-chain exposure.
- **Memory Safety**: Both the `RubyRust` compiler/VM and all generated Ahead-of-Time (AOT) Rust binaries compile without `unsafe` blocks.
- **Deterministic Build Cache**: Content-addressable native artifacts in `.rubyrust-cache/` are keyed by FIPS 180-4 SHA-256 digests of the generated Rust IR.

## Reporting a Vulnerability

If you discover a memory-safety issue, compiler code-generation soundness bug, or VM sandbox escape:

1. Please open a private [GitHub Security Advisory](https://github.com/ChiefVenzox/RubyRust/security/advisories/new) rather than a public issue.
2. Include a minimal `.rb` reproduction script, platform details (`uname -a`, `rustc --version`), and expected vs. observed behavior.
3. You can expect an initial acknowledgment within 72 hours.
