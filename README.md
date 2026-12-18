# Lympha

Rust bindings to the [Roc](https://www.roc-lang.org/) compiler's embedding API.

This workspace is intentionally small:

- [`roc-lang-sys`](crates/roc-lang-sys): raw FFI crate that builds and statically links a Zig
  shim over Roc's in-process embedding API (`compile`, `lir`, `eval`). It exposes compiler
  sessions, diagnostics, lowering/entrypoint preparation, and Roc entrypoint execution with
  the compiler's `RocOps` callback table.
- [`roc-lang`](crates/roc-lang): safe Rust API wrapping `roc-lang-sys` with RAII sessions,
  structured diagnostics, entrypoint lookup, and a host allocator/callback implementation.

## Pins

- Roc compiler: [0.1.0](https://github.com/roc-lang/roc/releases/tag/0.1.0)
  (`ee835686f9eae076bee7422c26e7cf8deb20aa0e`)
- Zig: `0.17.1`
- Rust: `1.97.1`

Roc is built from its pinned source tarball as a static library; no `roc`
binary or prebuilt compiler is required at runtime. The first build compiles
Roc's compiler modules and takes a few minutes; subsequent builds reuse Zig's
cache.

## Usage

```rust,no_run
use roc_lang::{Host, Session};

let mut session = Session::compile("app.roc")?;
assert!(session.diagnostics().is_empty());
session.prepare()?;
assert_eq!(session.entrypoint_name(0), Some("roc_main"));

let host = Host::new();
let mut result = 0u64;
unsafe {
    session.run_entrypoint_raw(
        0,
        core::ptr::null_mut(),
        (&mut result as *mut u64).cast(),
        &host,
    )?;
}
# Ok::<(), roc_lang::Error>(())
```

`run_entrypoint_raw` is unsafe because the caller must pass buffers whose
layout matches the Roc entrypoint's argument and return types.

## Development

```sh
mise install          # installs Zig 0.17.1
./scripts/check.sh     # fmt, clippy, and tests
cargo test --workspace
```

`ZIG` may be set to a custom Zig 0.17.1 binary. Cargo invokes `zig build` in
`crates/roc-lang-sys/zig` and links the resulting `libroc_lang.a`.
`ROC_LANG_ZIG_OPTIMIZE`, `ROC_LANG_ZIG_JOBS`, and `ROC_LANG_ZIG_TARGET` are
optional build overrides.
