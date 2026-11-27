# Rix

> **Status: Active Development (Pre-Alpha)**
>
> Rix is an experimental programming language and compiler under active development. Language syntax, type system semantics, ABI layouts, and standard library APIs are incomplete and subject to potentially breaking changes between commits.

Rix is a statically and gradually typed, native-compiled programming language implemented in Rust. Source programs are lowered through a typed SSA core intermediate representation into [QBE](https://c9x.me/compile/) intermediate language and linked against a `no_std` C-ABI runtime (`rix-rt`) backed by the Boehm garbage collector (`libgc`).

## Highlights

- **Gradual and Static Typing:** Optional type annotations (`final x: Int = 10;` or `var y = 20;`) backed by a uniform 64-bit tagged value representation. Static and dynamically typed (`Unknown`) values share the same runtime representation without boxing boundaries.

- **Algebraic Data Types and Pattern Matching:** Nominal `struct` types, algebraic `enum` types with unit, tuple, and struct variants, and `match` expressions with compile-time exhaustiveness checking.

- **Interfaces and Hybrid Dispatch:** Interface declarations and `impl Interface for Type` conformance checks, supporting static dispatch for concrete receivers, itable-based dynamic dispatch for interface receivers, and runtime duck-typed dispatch for `Unknown` values.

- **Collections and Control Flow:** Generic growable `List[T]` collections with indexing, `for` loops, `while` loops, `if`/`else` expressions, short-circuit evaluation (`&&` and `||`), and offset-preserving string interpolation (`"$ident and ${expr}"`).

- **Native QBE Backend:** Compiles `.rix` programs into native machine code through QBE and `cc`. Compiler flags allow inspection of the lowered core SSA IR (`--emit-ir`) and generated QBE IL (`--emit-ssa`).

## Quick Example

```rix
interface Shape {
    fn area(self) -> Int;
    fn label(self) -> Str;
}

struct Rect {
    w: Int,
    h: Int,
}

impl Rect {
    fn new(w: Int, h: Int) -> Rect {
        Rect { w: w, h: h }
    }
}

impl Shape for Rect {
    fn area(self) -> Int {
        self.w * self.h
    }

    fn label(self) -> Str {
        "Rect"
    }
}

fn describe(s: Shape) {
    print("${s.label()}:${s.area()}");
}

fn main() {
    final r = Rect::new(4, 5);
    describe(r);
}
```

## Prerequisites

The following dependencies are required to build and run Rix:

| Dependency | Requirement |
|---|---|
| Rust | Rust toolchain (Edition 2024) |
| QBE | `qbe` binary available on `PATH` (tested with QBE 1.2+) |
| C Compiler | `cc`, GCC, or Clang |
| Boehm GC | Development library and headers (`libgc-dev` on Debian/Ubuntu, `gc` on Fedora/Arch, or Homebrew `b dw-gc` on macOS) |

## Building and Running

### Run Tests

Run all workspace unit tests and end-to-end native integration tests:

```bash
cargo test --workspace
```

### Compile and Run a Program

```bash
cargo run -- run examples/10_interfaces.rix
```

### Inspect Compiler Output

Inspect the lowered core SSA IR and generated QBE IL:

```bash
cargo run -- run examples/10_interfaces.rix --emit-ir --emit-ssa
```

## Project Structure

```text
rix/
├── rix-abi/              # Shared compiler/runtime ABI definitions
├── rix-rt/               # Native runtime and GC integration
├── src/
│   ├── errors/           # Structured compiler diagnostics
│   ├── frontend/
│   │   ├── lexer/        # Tokenization using logos
│   │   ├── ast/          # Arena-allocated AST and interning
│   │   ├── parser/       # Recursive-descent and Pratt parser
│   │   └── semantic/     # Two-stage semantic analysis
│   └── backend/
│       ├── rix_ir/       # Core SSA IR and AST lowering
│       └── codegen/      # QBE IL generation
├── examples/             # Rix example programs
└── tests/
    └── example_runner.rs # End-to-end integration tests
```

### Workspace Components

- **`rix-abi/`** — `#![no_std]` ABI definitions shared between the compiler and runtime, including `Tagged` value encoding, `HeapHeader`, runtime symbol definitions, and name mangling.

- **`rix-rt/`** — `#![no_std]` static runtime library (`librix_rt.a`) providing GC allocation, strings, structs, enums, growable lists, and dynamic dispatch lookups.

- **`src/errors/`** — Structured compiler diagnostics, including `thiserror`-derived `ParseError` and `SemaError` types and the centralized `DiagBag`.

- **`src/frontend/`** — The `logos` lexer, arena-allocated AST (`AstRepo`), recursive-descent and Pratt parser, and two-stage semantic analysis (`Collector` → `Checker`).

- **`src/backend/`** — Core SSA IR construction and lowering (`rix_ir`) and QBE IL generation (`codegen`).

- **`examples/`** — End-to-end `.rix` programs used to exercise language features and verify native compilation.

- **`tests/`** — Integration tests, including the automated example runner.

## Documentation

Further documentation is available in the repository:

- [Architecture](docs/ARCHITECTURE.md) — Compiler architecture, ABI contracts, runtime representation, semantic analysis, and code generation.
- [Roadmap](docs/ROADMAP.md) — Completed implementation slices, upcoming language features, and future development plans.

## Development Status

Rix is currently in its pre-alpha development phase. The compiler, runtime, and language features are evolving together.

The implementation roadmap tracks completed milestones and upcoming development work. Contributions, experimentation, and architectural feedback are welcome, but interfaces and language semantics should be considered unstable until the project reaches a more mature release.