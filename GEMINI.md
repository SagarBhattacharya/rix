# GEMINI.md — Rix Language Compiler Context & Collaboration Guide

## 1. Collaboration & Workflow Rules
- **Strictly Read-Only**: Never attempt to call file-editing tools (`write_file`, `replace`), shell commands (`run_shell_command`), or `exit_plan_mode`. Present all code changes as clean, copy-pasteable Rust snippets in chat so I can review and apply them myself.
- **Discuss Design First**: Before writing code for a new slice or module, discuss architectural trade-offs, ABI/memory layout, and edge cases first.
- **Incremental Execution**: Execute changes in small, atomic steps with a brief explanation before each code block.
- **Atomic Commits**: End each completed step with a concise, conventional Git commit message.
- **Canonical Docs**: Read `ARCHITECTURE.md` and `ROADMAP.md` in the repository root whenever checking existing invariants or upcoming slice requirements.
- **Code Style**: Prefer explicit, type-safe, low-magic Rust; keep modules focused (~200–400 LOC per file); use 2-space/tab-consistent formatting matching existing files; never introduce unnecessary boilerplate or over-engineered abstractions.

---

## 2. Project Overview & Tech Stack
Rix is a statically-and-gradually typed, native-compiled programming language implemented in Rust (Edition 2024). It lowers source programs through a typed SSA core IR into QBE intermediate language (`qbe` 4.0.0) and links against a `no_std` C-ABI static runtime (`rix-rt` / `librix_rt.a`) backed by Boehm GC (`-lgc`).

### Workspace Crates & Dependencies
- **`rix-abi` (`#![no_std]`)**: Shared ABI definitions between compiler and runtime—64-bit `Tagged` word layout, `HeapHeader` bit packing, `BuiltinFn` / `IntrinsicMethod` / `InternalFn` symbols and arities, and `Mangler` symbol naming.
- **`rix-rt` (`#![cfg_attr(not(test), no_std)]`)**: Static runtime library providing process `main` (GC initialization + `rix_main` invocation), GC allocators (`GC_malloc` / `GC_malloc_atomic`), strings, structs, enums, growable `List`s, and dynamic `itable` / duck-typed dispatch.
- **`rix` (root crate)**:
  - `logos = "0.16.1"` (lexing)
  - `lasso = "0.7.3"` (`Rodeo` string interning, 4-byte `Copy` `Symbol` = `Spur`)
  - `typed-index-collections = "3.5.0"` (`TiVec` arena storage & side-tables)
  - `rustc-hash = "2.1.3"` (`FxHashMap`, `FxHashSet`, `FxIndexMap`, `FxIndexSet`)
  - `enumset = "1.1.15"` (bit-masked `TokenSet` parser recovery)
  - `thiserror = "2.0.21"` (typed `ParseError` and `SemaError` enums)
  - `ariadne = "0.6.0"` (rich terminal diagnostics)
  - `qbe = "4.0.0"` (QBE IL generation)
  - `clap = "4.6.10"` (`rix run <file.rix> [--emit-ir] [--emit-ssa]`)

---

## 3. Core Architectural Invariants & Design Philosophy

1. **Staged Compilation Pipeline**:
   `ParsedUnit` (`AstRepo` + `Program`) $\rightarrow$ `Collector::collect_program` $\rightarrow$ `SymbolEnv` $\rightarrow$ `Checker::check_program` $\rightarrow$ `CheckedModule` (`Deref<Target SymbolEnv>` + per-node `TiVec` side-tables) $\rightarrow$ `RixModuleBuilder::lower` $\rightarrow$ `RixModule` $\rightarrow$ `emit_qbe`.
2. **Uniform 64-bit `Tagged` Representation (`rix-abi/src/tag.rs`)**:
   - Bit `0 == 1`: 63-bit signed integer `(n << 1) | 1`.
   - `0b010`: `false`; `0b110`: `true`; `0b100`: `unit`.
   - `0b000` (non-zero): 8-byte aligned GC heap pointer.
   - Zero boxing boundary between static types and `TypeId::UNKNOWN`, enabling generic containers (`List[T]`, `Option[T]`, `Result[T, E]`) without IR monomorphization.
3. **64-bit `HeapHeader` Layout (`rix-abi/src/heap.rs`)**:
   `[ kind: 8 bits | variant: 24 bits | aux: 32 bits ]`
   - `HeapKind::Str (1)`: `aux` = byte length (allocated with `GC_malloc_atomic`).
   - `HeapKind::Struct (2)`: `variant` = `type_id`, `aux` = field count; inline `Tagged` slots follow header.
   - `HeapKind::Enum (3)`: `variant` = `variant_idx`, `aux` = `(enum_id << 16) | slot_count`; inline `Tagged` payload slots follow header.
   - `HeapKind::List (4)`: `RixList { header, len, cap, data }`.
4. **Method Dispatch Priority (`semantic/check/call.rs`)**:
   1. `TypeId::UNKNOWN` receiver $\rightarrow$ `Callee::DuckMethod` (`__rix_rt_duck_lookup`).
   2. `List[T]` receiver $\rightarrow$ `Callee::Method(IntrinsicMethod::*)`.
   3. `Interface` receiver $\rightarrow$ `Callee::InterfaceMethod` (`__rix_rt_itable_lookup`).
   4. Concrete `Struct` / `Enum` receiver $\rightarrow$ `Callee::StaticMethod` (inherent `impl Type` methods shadow `impl Interface for Type`; multiple matching interfaces without an inherent method emit `SemaError::AmbiguousMethod`).
5. **Context-Injected Typed Diagnostics (`src/errors/`)**:
   - No global or thread-local diagnostic tables; `&mut DiagBag` is passed explicitly.
   - All parser and semantic errors are `thiserror::Error` enum variants (`ParseError`, `SemaError`) converted via `Into<Diagnostic>` and emitted via `DiagBag::emit`.

---

## 4. Completed History & Immediate Next Step (Slice 8)

### Completed Milestones
- **Slices 1–7**: Core control flow & SSA/QBE backend (`01`–`05`), offset-preserving string interpolation (`06`), nominal structs (`07`), algebraic enums & exhaustive pattern matching (`08`), growable `List[T]` & `for` loops (`09`), interfaces & vtable dispatch (`10`), inherent methods, associated functions & duck dispatch (`11`).
- **Architecture Refactor & Docs**: Arena AST + `TiVec` side-tables, `FxHashMap`/`FxIndexMap`, staged `Collector` $\rightarrow$ `Checker`, centralized `src/errors/` with `thiserror`, span-verified semantic unit tests, `ARCHITECTURE.md`, `ROADMAP.md`, `README.md`, and GitHub Actions CI.

### Immediate Next Task: Slice 8 — `Option[T]`, `Result[T, E]`, and `?` Try Operator
1. **Built-in Generic Nominal Enums**:
   - Pre-register `Option[T]` (`enum_id = 0`: `Some(T)` at variant 0, `None` at variant 1) and `Result[T, E]` (`enum_id = 1`: `Ok(T)` at variant 0, `Err(E)` at variant 1) in `TypePool` (`TypeKind::Option(TypeId)`, `TypeKind::Result { ok: TypeId, err: TypeId }`), shifting user-defined `enum_id_seq` to start at `2`.
   - Support gradual/covariant assignability (`Option[Unknown]` $\leftrightarrow$ `Option[T]`, `Result[T, Unknown]` / `Result[Unknown, E]` $\leftrightarrow$ `Result[T, E]`) and pattern binding inference in `match`.
2. **Postfix `?` (`ExprKind::Try(inner)`)**:
   - Type-check `inner?` against enclosing `Result[_, F]` (requiring `E` assignable to `F`) or `Option[_]` return types (or `TypeId::UNKNOWN` in gradual functions), recording `TryKind` in a `TiVec<ExprId, Option<TryKind>>` side-table on `CheckedModule`.
   - Lower `ExprKind::Try` in `RixProcedureBuilder` into a 3-block SSA diamond using existing `InternalFn::EnumTag` and `InternalFn::EnumSlotGet`: on `variant_idx != 0` (`Err`/`None`), early-return the already-allocated enum value directly (`RixTerm::Return`); on `variant_idx == 0` (`Ok`/`Some`), extract slot `0`.
3. **Verification**:
   - Add `examples/12_result_option.rix` and semantic unit tests for valid and invalid `?` propagation.