mod data;
mod func;

use qbe::Module;

use crate::backend::rix_ir::RixModule;
use data::{emit_itable_tables, emit_string_data, emit_struct_tables};
use func::QbeFnEmitter;

#[must_use]
pub fn emit_qbe(module: &RixModule) -> String {
	let mut qbe_mod = Module::new();

	emit_struct_tables(&mut qbe_mod, &module.structs);
	emit_itable_tables(&mut qbe_mod, &module.itables);

	for (idx, lit) in module.string_literals.iter().enumerate() {
		qbe_mod.add_data(emit_string_data(idx, lit));
	}

	for proc in &module.functions {
		qbe_mod.add_function(QbeFnEmitter::emit_procedure(proc, &module.string_literals));
	}

	// `qbe::Instr::Call` unconditionally prefixes `$` to the callee string;
	// rewrite indirect register calls (`call $%vN`) to valid QBE syntax (`call %vN`).
	qbe_mod.to_string().replace("call $%", "call %")
}
