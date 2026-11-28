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

	fix_indirect_call_syntax(qbe_mod.to_string())
}

fn fix_indirect_call_syntax(qbe: String) -> String {
	let mut output = String::with_capacity(qbe.len());

	for line in qbe.split_inclusive('\n') {
		let trimmed = line.trim_start();
		if trimmed.starts_with('%') && trimmed.contains("=l call $%") {
			output.push_str(&line.replacen("call $%", "call %", 1));
		} else {
			output.push_str(line);
		}
	}

	output
}

#[cfg(test)]
mod tests {
	use super::fix_indirect_call_syntax;

	#[test]
	fn only_fixes_indirect_call_instructions() {
		let qbe = concat!(
			"data $message = { b \"call $%literal\" }\n",
			"function $f() {\n",
			"@entry\n",
			"\t%v0 =l call $%v1(l %v2)\n",
			"\t%v3 =l call $named(l %v2)\n",
			"}\n",
		);

		assert_eq!(
			fix_indirect_call_syntax(qbe.to_string()),
			concat!(
				"data $message = { b \"call $%literal\" }\n",
				"function $f() {\n",
				"@entry\n",
				"\t%v0 =l call %v1(l %v2)\n",
				"\t%v3 =l call $named(l %v2)\n",
				"}\n",
			)
		);
	}
}
