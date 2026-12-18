# Lympha

Rust bindings to the [Roc](https://www.roc-lang.org/) compiler's embedding API.

This workspace is intentionally small:

- [`roc-lang-sys`](crates/roc-lang-sys): raw FFI crate that builds and statically links a Zig
  shim over Roc's in-process embedding API (`compile`, `lir`, `eval`).
- [`roc-lang`](crates/roc-lang): safe Rust API wrapping `roc-lang-sys`.

## Pins

- Roc compiler: [0.1.0](https://github.com/roc-lang/roc/releases/tag/0.1.0)
  (`ee835686f9eae076bee7422c26e7cf8deb20aa0e`)
- Zig: `0.17.1`
- Rust: `1.97.1`

Roc is built from its pinned source tarball as a static library; no `roc`
binary or prebuilt compiler is required at runtime. The first build compiles
Roc's compiler modules and takes a few minutes; subsequent builds reuse Zig's
cache.

## Development

```sh
mise install          # installs Zig 0.17.1
cargo test --workspace
```

`ZIG` may be set to a custom Zig 0.17.1 binary. Cargo invokes `zig build` in
`crates/roc-lang-sys/zig` and links the resulting `libroc_lang.a`.
