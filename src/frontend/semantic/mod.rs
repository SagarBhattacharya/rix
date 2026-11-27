pub mod check;
pub mod collect;

#[cfg(test)]
mod tests;

use crate::errors::DiagBag;
use crate::frontend::ParsedUnit;
use check::types::CheckedModule;

pub fn analyze(parsed_unit: &ParsedUnit, diag: &mut DiagBag) -> CheckedModule {
	let (env, mut errors) = collect::collect_program(
		&parsed_unit.ast, 
		&parsed_unit.program
	);
	
	let (checked, check_errors) = check::check_program(
		&parsed_unit.ast, 
		&parsed_unit.program, 
		env
	);
	
	errors.extend(check_errors);
	for err in errors {
		diag.emit(err);
	}

	checked
}