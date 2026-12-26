# Reproducible build

Requirements: Rust stable (edition 2021), `curl` at runtime for upstream fetch.

```bash
cargo build --release --locked
./target/release/taiwan-childcare   # 127.0.0.1:8934
cargo test --locked
```

Release profile: opt-level 3, fat LTO, codegen-units 1, panic=abort, strip.
Allocator: mimalloc (default feature); build without it via
`cargo build --release --no-default-features`.
Dependencies are pinned in Cargo.lock; `--locked` prevents drift.
Verify a release binary with SHA256SUMS and cosign (docs/SIGNING.md).
