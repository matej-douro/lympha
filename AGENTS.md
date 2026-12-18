# AGENTS

## Rust conventions

- Define tests in a separate file instead of inline in the module. Module-specific unit tests may use a nested `#[cfg(test)] mod tests;` module that lives in its own file.
