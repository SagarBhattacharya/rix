# Rix

Rix is an experimental, statically and gradually typed language compiled to native code. The Rust compiler lowers `.rix` programs through a typed SSA IR to [QBE](https://c9x.me/compile/) and links them with the `rix-rt` runtime. Language features and interfaces may change.

The compiler supports optional type annotations, multi-file modules (`import` and `pub`), structs, enums and exhaustive `match`, growable lists, interfaces, inherent methods, and dynamic dispatch. Functions can return optional values (`T?`) or fallible results (`T throws E`); postfix `?` propagates failures. In a context with a known optional or result type, plain success values are wrapped automatically; `None` and `Err(value)` need that type context. Values share a 64-bit tagged representation.

## Prerequisites

The following dependencies are required to build and run Rix:

| Dependency | Requirement |
|---|---|
| Rust | Stable toolchain |
| QBE | `qbe` available on `PATH` |
| C compiler | `cc`, GCC, or Clang |
| Boehm GC | Development library and headers (for example, `libgc-dev` on Debian/Ubuntu) |

## Building and Running

Run unit tests and compile and execute the single-file and multi-module example programs:

```bash
cargo test --workspace
```

```bash
cargo run -- run examples/14_modules/main.rix
```

Use `--emit-ir` and `--emit-ssa` to print the core IR and QBE IL:

```bash
cargo run -- run examples/14_modules/main.rix --emit-ir --emit-ssa
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md) — Compiler pipeline and runtime representation.
- [Roadmap](docs/ROADMAP.md) — Implemented features and possible future work.
- [Syntax reference](GRAMMAR.ebnf) — Current language syntax.