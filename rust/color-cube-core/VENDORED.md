# Vendored `color-cube`

This crate is a verbatim vendoring of the `color-cube` crate from
<https://github.com/jpeckenpaugh/cc-livive-net> (`crates/color-cube`), which is
licensed MIT OR Apache-2.0. The engine (`lib.rs`, `coords.rs`, `error.rs`,
`geometry.rs`, `notation.rs`, `rng.rs`, `scramble.rs`) is copied without
functional changes; only the package manifest was rewritten so it builds
standalone (no Cargo workspace, no workspace-inherited lints).

Local changes: none to the engine source. The `tests/` and workspace lint
config of the upstream crate are not vendored here.
