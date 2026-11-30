# Rix Architecture

The compiler and runtime are split across three workspace crates:

- `rix` loads module graphs, parses and type-checks programs, lowers them to core SSA IR, emits QBE IL, and invokes QBE and `cc`.
- `rix-abi` defines the shared value representation, heap metadata, and runtime symbols.
- `rix-rt` provides allocation, built-ins, object operations, and dynamic dispatch; it uses Boehm GC.

## Compilation

```text
entry .rix -> load_graph -> ModuleGraph (ParsedUnits + shared Rodeo)
           -> collect_graph -> DefRegistry + ModuleScopes
           -> check_graph -> CheckedGraph (per-module side tables)
           -> RixModuleBuilder::lower_graph -> RixModule (SSA IR)
           -> emit_qbe -> QBE IL -> native executable
```

1. **Module Loading (`src/sema/loader/`)**: `load_graph` discovers local, `std/`, and `package/` imports through `FileProvider`, detects import cycles, topologically orders dependencies, and parses all files into `ParsedUnit`s sharing one frozen `Arc<Rodeo>` symbol table. Each `ModuleUnit` receives a deterministic `canonical_path` (such as `main`, `std$math`, `pkg$shared$format`, or `users$db`).
2. **Global Collection (`src/sema/collect/`)**: `collect_graph` registers all structs, enums, interfaces, functions, and `impl` blocks in a program-wide `DefRegistry` (with a shared `TypePool`), enforces `pub` visibility on imports, and populates per-module `ModuleScope` symbol tables.
3. **Type Checking (`src/sema/check/`)**: `check_graph` type-checks each module against `DefRegistry` and its `ModuleScope`, resolving direct calls, `module::fn()` calls, method dispatch, and contextual `Option`/`Result` wrapping into per-module `CheckedModule` side tables.
4. **SSA Lowering & Codegen (`src/backend/`)**: `RixModuleBuilder::lower_graph` lowers all modules in topological order into a single `RixModule` using canonical mangled symbols (`rix_main`, `rix_fn_users$db$find_user`), then `emit_qbe` generates QBE IL and links against `librix_rt.a`.

## Runtime representation

Every value is a 64-bit `Tagged` word (`rix-abi/src/tag.rs`):

| Value | Representation |
|---|---|
| Integer | `(n << 1) \| 1`, a signed 63-bit value |
| `false`, `true`, `Unit` | `0b010`, `0b110`, `0b100` |
| Heap object | Non-zero, 8-byte-aligned pointer |

Heap objects start with a 64-bit header containing an 8-bit kind, 24-bit variant/type field, and 32-bit auxiliary field (`rix-abi/src/heap.rs`). Strings, structs, enums, and lists use this layout; enum and struct payloads use tagged slots.

## Dispatch and diagnostics

Known calls are resolved during checking. Top-level module functions use `module::fn(...)`, concrete `self`-receiver methods use static dispatch, interface-typed calls use runtime itable lookup, and calls on `Unknown` use name-based duck dispatch. Inherent methods take priority over interface methods.

Loading, parsing, and semantic analysis report multi-file diagnostics (`FileId` + byte `Span`) through an explicitly passed `DiagBag`. The CLI renders diagnostics with `ariadne` and drives QBE, native linking, and execution.