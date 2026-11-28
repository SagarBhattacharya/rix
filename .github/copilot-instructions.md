# Copilot instructions for Rix

## Working in this repository

- Treat this file as repository guidance. Follow the user's current request if it differs.
- For requested code changes, inspect the relevant implementation and tests first, then make focused edits in the working tree.
- Before a substantial language feature or new module, explain the design trade-offs, ABI or memory-layout impact, and important edge cases before implementing.
- Keep changes incremental and focused. Preserve unrelated work and do not revert changes you did not make.
- Follow existing Rust style and patterns: explicit types, small focused modules, and minimal comments.
- Validate changes with the narrowest relevant existing tests or checks. Do not claim checks passed unless they were run.
- Do not create commits unless asked.
- Keep documentation concise and update relevant docs when behavior or architecture changes.

## Project overview

Rix is an experimental, statically and gradually typed native-compiled language implemented in Rust (Edition 2024). The compiler lowers source through a typed SSA core IR to QBE IL, then links against the `no_std` C-ABI runtime `rix-rt`, which uses Boehm GC.

Workspace crates:

- `rix` — lexer, parser, semantic analysis, IR lowering, QBE code generation, and CLI.
- `rix-abi` — shared compiler/runtime ABI definitions, tagged values, heap headers, and runtime symbols.
- `rix-rt` — native runtime, object operations, built-ins, and dynamic method dispatch.

Native builds and end-to-end example tests require Rust, `qbe`, a C compiler, and Boehm GC development libraries.

## Architecture

The compilation stages are:

`ParsedUnit` (arena AST and program) → `Collector` → `SymbolEnv` → `Checker` → `CheckedModule` → `RixModuleBuilder` → core SSA IR → `emit_qbe`.

- `src/frontend/ast/` stores syntax in `AstRepo`; identifiers are interned and AST nodes use typed arena IDs.
- `src/frontend/parser/` uses recursive-descent parsing for declarations/statements and Pratt parsing for expressions.
- `src/frontend/semantic/collect/` gathers declarations and builds type and symbol environments before checking.
- `src/frontend/semantic/check/` type-checks expressions, resolves calls and patterns, and stores results in `CheckedModule` side tables.
- `src/backend/rix_ir/` lowers checked syntax into SSA; `src/backend/codegen/` emits QBE IL.
- `src/errors/` contains structured parse and semantic diagnostics. Pass `DiagBag` explicitly; do not introduce global or thread-local diagnostic state.

## Runtime and language invariants

- Every Rix value is one 64-bit `Tagged` word (`rix-abi/src/tag.rs`): integers use `(n << 1) | 1`; `false`, `true`, and `Unit` are `0b010`, `0b110`, and `0b100`; non-zero, 8-byte-aligned words with low three bits clear represent heap pointers.
- Heap objects begin with a 64-bit header (`rix-abi/src/heap.rs`): 8-bit kind, 24-bit variant/type field, and 32-bit auxiliary field. Struct and enum payloads use inline `Tagged` slots; lists keep growable-buffer metadata in `RixList`.
- `Option[T]` is represented by enum ID 0 (`Some` variant 0, `None` variant 1); `Result[T, E]` uses enum ID 1 (`Ok` variant 0, `Err` variant 1). User enum IDs begin after these reserved IDs.
- Optional types use `T?`; fallible returns use `T throws E`. Postfix `?` unwraps success or returns the failure value from the enclosing compatible function.
- Expected optional/result types allow plain success values to be wrapped as `Some`/`Ok`; `None` and `Err(value)` require contextual types.
- Method dispatch priority is: `Unknown` receiver via duck lookup; list receiver via intrinsic methods; interface receiver via itable; concrete struct/enum receiver via static resolution. Inherent methods take priority over interface methods; ambiguous interface methods are errors.
- Static and gradual values share the tagged runtime representation. Preserve this ABI unless a change explicitly updates compiler, runtime, and ABI together.

## Current feature coverage

Examples `examples/01`–`examples/12` cover the implemented language: core control flow, strings and interpolation, structs, enums and exhaustive pattern matching, lists and iteration, interfaces, inherent/associated methods, duck dispatch, `Option`, `Result`, and `?` propagation. Check the implementation and tests before assuming a roadmap item is still pending.

## Documentation and tests

- `README.md` is the short project overview and build/run guide.
- `docs/ARCHITECTURE.md` describes the compiler pipeline and runtime representation.
- `docs/ROADMAP.md` lists implemented features and possible future directions.
- `GRAMMAR.ebnf` is the syntax reference; semantic constraints may be stricter than its grammar.
- `examples/` programs are compiled and run by `tests/example_runner.rs`; `// expect: ...` comments define expected output.
- CI builds and tests the workspace with `cargo build --workspace` and `cargo test --workspace`.
