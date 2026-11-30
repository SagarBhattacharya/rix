pub mod backend;
pub mod diagnostics;
pub mod parser;
pub mod semantic;
pub mod sema;

pub type FxIndexMap<K, V> = indexmap::IndexMap<K, V, rustc_hash::FxBuildHasher>;
pub type FxIndexSet<T> = indexmap::IndexSet<T, rustc_hash::FxBuildHasher>;
