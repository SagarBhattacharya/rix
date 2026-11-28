# Rix Architecture

The compiler and runtime are split across three workspace crates:

- `rix` parses and checks programs, lowers them to core SSA IR, emits QBE IL, and invokes QBE and `cc`.
- `rix-abi` defines the shared value representation, heap metadata, and runtime symbols.
- `rix-rt` provides allocation, built-ins, object operations, and dynamic dispatch; it uses Boehm GC.

## Compilation

```text
.rix source -> parser -> ParsedUnit -> Collector -> SymbolEnv
            -> Checker -> CheckedModule -> Rix IR -> QBE IL -> native executable
```

`ParsedUnit` owns the arena AST and program. Semantic analysis collects declarations before checking uses; the checked module keeps inferred types, call targets, and other metadata in side tables. The backend lowers this result to SSA before emitting QBE IL.

Expected types guide implicit `Some`/`Ok` wrapping and resolve bare `None` or `Err(value)`. The wrappers are recorded by semantic analysis and lowered to the existing enum representation.

## Runtime representation

Every value is a 64-bit `Tagged` word (`rix-abi/src/tag.rs`):

| Value | Representation |
|---|---|
| Integer | `(n << 1) \| 1`, a signed 63-bit value |
| `false`, `true`, `Unit` | `0b010`, `0b110`, `0b100` |
| Heap object | Non-zero, 8-byte-aligned pointer |

Heap objects start with a 64-bit header containing an 8-bit kind, 24-bit variant/type field, and 32-bit auxiliary field (`rix-abi/src/heap.rs`). Strings, structs, enums, and lists use this layout; enum and struct payloads use tagged slots.

## Dispatch and diagnostics

Known calls are resolved during checking. Concrete methods use static dispatch, interface-typed calls use runtime itable lookup, and calls on `Unknown` use name-based duck dispatch. Inherent methods take priority over interface methods.

Parsing and semantic analysis report structured errors through an explicitly passed `DiagBag`. The CLI renders diagnostics and drives QBE, native linking, and execution.