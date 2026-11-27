# Rix Implementation Roadmap

This document tracks the implementation progress and planned development slices of the Rix programming language.

The roadmap is organized around incremental language features, compiler infrastructure, and runtime capabilities.

## Completed Milestones

### Slice 1 — Core Language and Control Flow

**Examples:** `examples/01`–`05`

- Lexer implementation using `logos`.
- Recursive-descent declaration and statement parser.
- Pratt expression parser.
- Lexical scoping.
- Mutable `var` bindings using stack slots.
- Immutable `final` bindings using SSA values.
- Conditional expressions and statements: `if` / `else`.
- `while` loops.
- Short-circuit evaluation for `&&` and `||`.
- Early `return` statements.
- QBE-based native compilation.

### Slice 2 — Strings, Interpolation, and Built-ins

**Examples:** `examples/06`

- String literals and runtime representation.
- Offset-preserving string interpolation:
  - `$ident`
  - `${expr}`
- Atomic GC-backed string allocations through `RixStr`.
- Dynamic string concatenation using `+`.
- Built-in `print` and `panic` functions.

### Slice 3 — Nominal Structs

**Examples:** `examples/07`

- Struct declarations.
- Struct initialization.
- Field reads and writes.
- Runtime field access through `__rix_rt_field_get` and `__rix_rt_field_set`.
- Struct reflection descriptors emitted into `.rodata`.

### Slice 4 — Algebraic Enums and Pattern Matching

**Examples:** `examples/08`

- Algebraic enum declarations.
- Unit, tuple, and struct enum variants.
- Runtime enum representation through `RixEnum`.
- `match` expressions and lowering.
- Nested pattern destructuring.
- Compile-time exhaustiveness checking.
- Runtime trap fallback for gradual scrutinees.

### Slice 5 — Growable Lists and `for` Loops

**Examples:** `examples/09`

- Generic `List[T]` literals.
- List indexing and indexed assignment.
- Compound indexed assignment: `xs[i] += v`.
- Built-in `.len()`, `.push()`, and `.pop()` methods.
- `for x in xs` iteration.
- `break` and `continue`.

### Slice 6 — Interfaces and Dynamic Dispatch

**Examples:** `examples/10`

- Interface declarations.
- `impl Interface for Type` conformance checking.
- Interface method signatures.
- Runtime interface descriptor tables (`ItableDesc`).
- Vtable-style method dispatch.
- Runtime interface lookup through `__rix_rt_itable_lookup`.

### Slice 7 — Inherent Methods, Associated Functions, and Duck Dispatch

**Examples:** `examples/11`

- Inherent `impl Type` blocks.
- Associated functions through `Type::func(...)`.
- Inherent method shadowing over interface methods.
- Runtime duck-typed method dispatch.
- Dynamic method resolution for `Unknown` receivers through `__rix_rt_duck_lookup`.

### Architecture and Compiler Hygiene Refactor

- Arena-allocated AST through `AstRepo`.
- String interning using `lasso`.
- Typed indexed collections through `typed-index-collections` (`TiVec`).
- `rustc-hash` collections:
  - `FxHashMap`
  - `FxHashSet`
  - `FxIndexMap`
  - `FxIndexSet`
- Parser recovery masks using `enumset`.
- Staged semantic pipeline:
  - `ParsedUnit`
  - `Collector`
  - `SymbolEnv`
  - `Checker`
  - `CheckedModule`
- Centralized diagnostic infrastructure under `src/errors/`.
- Structured `ParseError` and `SemaError` enums using `thiserror`.
- Span-verified semantic analysis tests.

---

## Upcoming Slices

### Slice 8 — Option, Result, and the Try Operator

**Priority:** Next

Introduce built-in generic sum types and ergonomic error propagation.

#### Type System

- Reserve built-in generic nominal types:
  - `Option[T]`
    - `Some(T)`
    - `None`
  - `Result[T, E]`
    - `Ok(T)`
    - `Err(E)`
- Add `TypeKind::Option` and `TypeKind::Result` to `TypePool`.
- Support gradual and covariant unification:
  - `Option[Unknown]` ↔ `Option[T]`
  - `Result[T, Unknown]` ↔ `Result[T, E]`
- Support type inference when binding enum patterns.

#### Try Operator

- Introduce postfix `?` syntax.
- Represent the operator using `ExprKind::Try`.
- Validate that the operand is an `Option` or `Result`.
- Validate compatibility with the enclosing function's return type.
- Lower the operator into SSA control flow:
  - Extract the success value.
  - Continue execution on success.
  - Return the failure variant on failure.
- Generate early-return control-flow diamonds in `RixProcedureBuilder`.

#### Tests and Examples

- Add `examples/12_result_option.rix`.
- Add semantic tests for valid and invalid `?` usage.
- Test propagation across compatible return types.
- Test nested `Option` and `Result` expressions.

### Slice 9 — Well-Known Type Method Rewriting and Immutability

Introduce a post-semantic optimization and refinement pass.

#### Well-Known Type Method Rewriting (WKTMR)

- Add a pass over `CheckedModule::call_targets`.
- Rewrite `Callee::DuckMethod` into static or intrinsic calls when receiver types are known or refined.
- Preserve runtime duck dispatch when static resolution is not possible.
- Ensure rewriting does not alter program semantics.

#### Immutability

- Introduce module-level `const` bindings.
- Tighten immutability rules.
- Enforce immutable `self` receiver semantics inside `impl` blocks.
- Validate mutation restrictions during semantic analysis.

### Slice 10 — Modules, Visibility, and Multi-File Compilation

Introduce multi-file program organization.

- Add `import` declarations.
- Implement module path resolution across `.rix` files.
- Introduce visibility modifiers:
  - `pub`
  - Module-private declarations.
- Support multi-unit compilation.
- Implement `SymbolEnv` merging across compilation units.
- Validate visibility and import resolution.

### Slice 11 — Standard Library and Runtime Expansion

Expand the standard library and runtime capabilities.

#### Strings

- `.len()`
- `.contains()`
- `.split()`
- String slicing.

#### Collections

- Introduce generic `Map[K, V]`.
- Implement hash-table storage in `rix-rt`.
- Provide basic map operations.

#### System Interfaces

- Basic file I/O.
- Basic process I/O.
- Additional runtime built-ins where necessary.

---

## Future Considerations

The following areas are candidates for future development and are not yet assigned to a specific implementation slice:

- Generic type constraints and bounds.
- More advanced type inference.
- Compile-time constant evaluation.
- Improved optimization passes.
- Module-level compilation caching.
- Better runtime reflection.
- Standard library organization and packaging.
- Foreign Function Interface (FFI) support.
- Debug information and source-level debugging.
- Cross-platform native compilation.

These features will be prioritized as the language and compiler architecture mature.