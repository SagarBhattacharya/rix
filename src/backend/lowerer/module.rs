use crate::ast::Program;
use crate::backend::ir::IrModule;
use crate::backend::lowerer::LowerError;

/// Manages module-wide state (functions, interned string literals, top-level symbols).
pub struct ModuleLowerer {
	module: IrModule,
}

impl ModuleLowerer {
	pub fn new() -> Self {
		Self {
			module: IrModule {
				functions: Vec::new(),
				string_literals: Vec::new(),
			},
		}
	}

	/// Iterates over `program.items`, lowers functions via `FnLowerer`, and returns `self.module`.
	pub fn lower(mut self, program: &Program) -> Result<IrModule, LowerError> {
		todo!("iterate program items, reject unsupported Slice 1 items, and collect IrFunctions")
	}

	/// Interns a string literal into `self.module.string_literals` and returns its index.
	#[allow(dead_code)]
	fn intern_string(&mut self, value: String) -> usize {
		if let Some(idx) = self
			.module
			.string_literals
			.iter()
			.position(|s| s == &value) 
		{
			return idx;
		}
		
		let idx = self.module.string_literals.len();
		self.module.string_literals.push(value);
		idx
	}
}