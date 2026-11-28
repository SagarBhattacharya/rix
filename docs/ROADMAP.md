# Rix Roadmap

## Implemented

Examples `01`–`12` cover:

- Core expressions, variables, control flow, strings, and built-ins.
- Structs, enums, pattern matching, lists, and iteration.
- Interfaces, inherent and associated methods, and duck dispatch.
- Optional (`T?`) and fallible (`T throws E`) returns, contextual `Some`/`Ok` wrapping, and postfix `?` propagation.

The compiler also has an arena AST, staged collection and type checking, typed semantic side tables, structured diagnostics, a shared compiler/runtime ABI, SSA lowering, and QBE code generation.

## Possible future work

There is no committed next slice. Candidate areas include modules and imports, richer type inference, optimization, standard-library expansion, FFI, and debugging support.