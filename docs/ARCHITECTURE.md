# Rix Compiler Architecture

Rix is a statically and gradually typed, native-compiled programming language targeting [QBE](https://c9x.me/compile/) (4.0.0). Generated native binaries link against a `no_std` C-ABI runtime (`rix-rt`) backed by the Boehm garbage collector (`libgc`).

## Workspace Layout

The workspace consists of three primary components:

### `rix-abi`

A `#![no_std]` library containing shared ABI definitions used by both the compiler and runtime.

Responsibilities:
- 64-bit `Tagged` value representation.
- `HeapHeader` bit packing and heap metadata.
- Runtime symbol definitions: `BuiltinFn`, `IntrinsicMethod`, and `InternalFn`.
- Symbol naming and mangling through `Mangler`.

### `rix-rt`

A static runtime library (`librix_rt.a`) providing the execution environment for compiled Rix programs.

Responsibilities:
- C ABI entry point (`main`), GC initialization, and `rix_main` invocation.
- Heap allocation through `GC_malloc` and `GC_malloc_atomic`.
- String allocation and concatenation.
- Struct and enum object management.
- Growable `List` implementation.
- Interface dispatch through runtime itables.
- Dynamic duck-typed method dispatch.

The runtime uses `#![cfg_attr(not(test), no_std)]`.

### `src/` — Compiler

Contains the `rix` binary and compiler library.

#### Errors — `src/errors/`

Centralized diagnostic infrastructure:
- `DiagBag` for collecting diagnostics.
- `Diagnostic` for structured diagnostic information.
- `ParseError` and `SemaError` enums implemented using `thiserror`.
- Conversion into diagnostics for `ariadne` rendering.

#### Frontend — `src/frontend/`

**Lexer (`lexer/`)**
- Tokenization using `logos`.
- Fieldless `TokenKind` representation.
- `EnumSet<TokenKind>` bitmasks for parser recovery sets.

**AST (`ast/`)**
- Arena-allocated syntax tree through `AstRepo`.
- `TiVec`-indexed identifiers: `ItemId`, `StmtId`, `ExprId`, and `PatternId`.
- String interning through `lasso::Rodeo` and `Symbol`.

**Parser (`parser/`)**
- Recursive-descent parsing for declarations and statements.
- Pratt parsing for expressions.
- Expression context tracking through `ExprCtx` (`NORMAL` and `NO_STRUCT`).
- Error recovery using token-kind sets.
- Offset-preserving string interpolation desugaring.

**Semantic Analysis (`semantic/`)**

A two-stage semantic pipeline:

1. **Collection (`collect/`)** — `Collector`
   - Collects nominal type definitions.
   - Builds the `TypePool`.
   - Resolves struct layouts and method signatures.
   - Validates interface conformance.
   - Produces `SymbolEnv`.

2. **Checking (`check/`)** — `Checker`
   - Performs expression and statement type checking.
   - Resolves method and function calls.
   - Validates patterns and control flow.
   - Produces `CheckedModule`, which dereferences to `SymbolEnv` and contains per-node semantic side tables.

#### Backend — `src/backend/`

**Rix IR (`rix_ir/`)**
- SSA-compliant intermediate representation.
- `RixModule`, `RixProcedure`, and `RixBasicBlock`.
- Explicit phi nodes.
- AST-to-IR lowering through `RixModuleBuilder`.

**Code Generation (`codegen/`)**
- QBE IL emission through `emit_qbe`.
- Generates struct and interface descriptor data in `.rodata`.
- Emits QBE-compatible procedures and control flow.

---

## Compilation Pipeline

```text
                 Source (.rix)
                      |
                      v
             parse_source(src, ...)
                      |
                      v
                ParsedUnit
             /             \
         AstRepo          Program
                      |
                      v
             semantic::analyze()
                      |
             +--------+--------+
             |                 |
             v                 v
         Collector          Checker
             |                 |
             v                 v
          SymbolEnv       CheckedModule
             |                 |
             +--------+--------+
                      |
                      v
              RixModuleBuilder
                      |
                      v
                   Rix IR
                 (Core SSA)
                      |
                      v
                  emit_qbe()
                      |
                      v
                  QBE IL (.ssa)
                      |
                      v
                  QBE Compiler
                      |
                      v
                 Assembly (.s)
                      |
                      v
               Native Linker (cc)
                      |
                      v
             Executable + librix_rt.a
                      |
                      v
                 Native Binary
```

## Core Architectural Decisions

### 1. Uniform 64-bit Tagged Value Representation

**Location:** `rix-abi/src/tag.rs`

Every Rix value occupies one 64-bit `Tagged` word, regardless of whether its type is statically known or represented by `TypeId::UNKNOWN`.

The current representation uses the following tagging scheme:

| Tag / Condition | Representation |
|---|---|
| `bit 0 == 1` | 63-bit signed integer: `(n << 1) \| 1` |
| `0b010` | `false` |
| `0b110` | `true` |
| `0b100` | `unit` |
| `0b000` with non-zero value | 8-byte-aligned GC heap pointer |

Integer arithmetic can use tag-preserving addition and subtraction or explicit untag/retag operations.

The uniform representation:
- Eliminates boxing and unboxing boundaries between statically typed and gradual code.
- Simplifies runtime interoperability.
- Allows generic containers such as `List[T]`, `Option[T]`, and `Result[T, E]` without requiring IR monomorphization.

### 2. 64-bit Heap Object Header

**Location:** `rix-abi/src/heap.rs`

Heap allocations use a common 64-bit header:

```text
+----------------+----------------+----------------+
|   kind: 8 bits | variant: 24 bits | aux: 32 bits |
+----------------+----------------+----------------+
```

The header fields have the following meanings:

| Heap Kind | Kind ID | Variant | Auxiliary |
|---|---:|---|---|
| `Str` | 1 | Unused | UTF-8 byte length |
| `Struct` | 2 | Concrete `type_id` | Field count |
| `Enum` | 3 | Variant index | `(enum_id << 16) \| slot_count` |
| `List` | 4 | Unused | Managed through `RixList` metadata |

Object layouts:

- **String:** Header followed by UTF-8 bytes. Allocated using `GC_malloc_atomic`.
- **Struct:** Header followed by inline `Tagged` field slots.
- **Enum:** Header followed by inline `Tagged` payload slots.
- **List:** `RixList` containing its header, length, capacity, and pointer to a growable `Tagged` buffer.

### 3. Gradual Typing and Method Dispatch

**Locations:** `semantic/check/call.rs`, `rix-rt/src/objects/itables.rs`

Rix supports optional type annotations. `TypeId::UNKNOWN` represents a gradual or dynamically typed value.

Method resolution follows a deterministic priority order:

1. **Unknown receiver:** Resolve through `Callee::DuckMethod`, using `__rix_rt_duck_lookup` at runtime.
2. **List receiver:** Resolve built-in list operations through `Callee::Method(IntrinsicMethod::*)`.
3. **Interface receiver:** Resolve through `Callee::InterfaceMethod`, using runtime itable lookup.
4. **Concrete struct or enum receiver:** Resolve through `Callee::StaticMethod`.

For concrete types, inherent methods take precedence over interface methods. If multiple interfaces provide a matching method and no inherent method exists, semantic analysis reports `SemaError::AmbiguousMethod`.

Interface dispatch uses the following lookup information:

```text
(heap_kind, concrete_type_id, interface_id, slot_idx)
```

### 4. Arena-Allocated AST and Dense Semantic Side Tables

The AST uses compact indexed identifiers rather than individually allocated nodes or pointer-heavy structures.

- AST nodes are stored in `AstRepo`.
- Node references use `u32`-based typed identifiers.
- Identifier strings are interned using `lasso`.
- Semantic information is stored in parallel `TiVec` side tables on `CheckedModule`.

This separates syntax representation from semantic metadata and avoids mutating AST nodes during semantic analysis.

### 5. Explicit Diagnostic Context

The compiler does not rely on global or thread-local diagnostic state.

Instead:
- `&mut DiagBag` is explicitly passed through compiler stages.
- `ParseError` and `SemaError` provide structured error variants.
- `thiserror` supplies human-readable error descriptions.
- Errors convert into `Diagnostic` for rendering through `ariadne`.
- Unit tests can match structured error variants and verify source spans directly.

This keeps diagnostics deterministic, testable, and independent of global state.

---

## Design Principles

The compiler follows several architectural principles:

1. **Explicit stage boundaries:** Parsing, collection, checking, lowering, and code generation remain separate stages.
2. **Shared ABI contracts:** Compiler and runtime agree on value representation, object layout, and symbol naming through `rix-abi`.
3. **Uniform runtime representation:** Static and gradual values share the same underlying representation.
4. **Static resolution where possible:** Known types and calls should be resolved during semantic analysis.
5. **Runtime dispatch where necessary:** Unknown receivers and interface calls use runtime dispatch mechanisms.
6. **Minimal runtime dependencies:** The runtime remains `no_std` outside testing, relying on the C ABI and Boehm GC for native execution.