# Rix Roadmap

## Implemented

Examples `01`–`14` cover:

- Core expressions, variables, control flow, strings, and built-ins.
- Structs, enums, pattern matching, lists, and iteration.
- Interfaces, inherent and associated methods, and duck dispatch.
- Optional (`T?`) and fallible (`T throws E`) returns, contextual `Some`/`Ok` wrapping, and postfix `?` propagation.
- Multi-file modules (`import`, `as` aliases, named imports), `pub` visibility, `std/` (`math`, `list`, `assert`), and `package/` resolution.

The compiler also has an arena AST with shared symbol interning, topological module loading, a program-wide `DefRegistry`, typed semantic side tables, multi-file diagnostics, a shared compiler/runtime ABI, SSA lowering, and QBE code generation.

## Possible future work

- Compile-time `const` bindings and immutable `self` enforcement.
- Static library (`.a`) emission and separate compilation units.
- Foreign function interface (`extern "C"`) and expanded standard library modules.
- Richer type inference, SSA optimizations, and debug symbol generation.