# Optional Rattle-Dialect Kernel Spec (`anthropics/rattle`)

This directory mirrors the tiny pure-arithmetic and container-validation invariants from
`crates/scan-core` as standalone Rattle (`.rt`) specifications.

## Status & Platform Limits

- **Not executed in this VM**: [`anthropics/rattle`](https://github.com/anthropics/rattle)
  (December 2026 research preview) only targets **x86-64 Linux**, requires **32 GiB RAM**,
  **12 cores**, **AVX2**, and **4–6 hours** to bootstrap via Bazel. This environment has
  `15 GiB RAM` / `4 cores`, and Pixel 9 requires **Android ARM64 (`aarch64-linux-android`)**.
- **Production code lives in `crates/scan-core`**: pure Rust compiled with
  `#![forbid(unsafe_code)]`, strict panic-free Clippy lints (`unwrap_used`, `expect_used`,
  `panic`, `indexing_slicing`), checked arithmetic, `catch_unwind` at the JNI boundary,
  and automated unit/fuzz-style tests.
- Upstream warns Rattle is an unmaintained, unaudited research preview—do not deploy Rattle
  binaries in production or rely on it to verify untrusted inputs.

## Running on a 32 GiB x86-64 Linux Machine (Optional Research)

1. Bootstrap `anthropics/rattle` per upstream `rattle/README.md` (`./bootstrap.sh`).
2. Add a Bazel target referencing `kernel_invariants.rt` and discharge the AnTT proof
   obligations for pure byte/bounds checks (`glb_chunks_fit`, `ply_bounds_safe`,
   `f16_exponent_bounded`, `entry_path_segment_safe`).
