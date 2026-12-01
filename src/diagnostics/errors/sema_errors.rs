use thiserror::Error;

use crate::diagnostics::Diagnostic;
use crate::parser::frontend::ast::Span;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SemaError {
	// --- Top-Level Declarations & Entry Point ---
	#[error("missing entry point `fn main()`")]
	MissingEntryPoint,

	#[error("`main` must take 0 arguments, found {found}")]
	InvalidMainArity { found: usize, span: Span },

	#[error("duplicate type `{name}`")]
	DuplicateType {
		name: String,
		span: Span,
		first_defined: Span,
	},

	#[error("duplicate function `{name}`")]
	DuplicateFunction {
		name: String,
		span: Span,
		first_defined: Span,
	},

	#[error("cannot redefine built-in function `{name}`")]
	RedefineBuiltin { name: String, span: Span },

	#[error("duplicate field `{field}` in struct `{struct_name}`")]
	DuplicateStructField {
		field: String,
		struct_name: String,
		span: Span,
		first_defined: Span,
	},

	#[error("duplicate variant `{variant}` in enum `{enum_name}`")]
	DuplicateEnumVariant {
		variant: String,
		enum_name: String,
		span: Span,
		first_defined: Span,
	},

	#[error("duplicate field `{field}` in variant `{enum_name}::{variant}`")]
	DuplicateVariantField {
		field: String,
		enum_name: String,
		variant: String,
		span: Span,
		first_defined: Span,
	},

	// --- Interfaces & Impls ---
	#[error("duplicate method `{method}` in interface `{interface}`")]
	DuplicateInterfaceMethod {
		method: String,
		interface: String,
		span: Span,
		first_defined: Span,
	},

	#[error("method `{method}` in interface `{interface}` must take `self` as its first parameter")]
	InterfaceMethodMissingSelf {
		method: String,
		interface: String,
		span: Span,
	},

	#[error("`self` must be the first parameter of a method")]
	SelfNotFirstParam { span: Span },

	#[error("`self` parameter is only valid inside `impl` blocks")]
	SelfOutsideImpl { span: Span },

	#[error("cannot write `impl` block for interface `{interface}`")]
	ImplForInterface { interface: String, span: Span },

	#[error("undefined target type `{target}` in `impl` block")]
	UndefinedImplTarget { target: String, span: Span },

	#[error("duplicate inherent item `{method}` on `{target}`")]
	DuplicateInherentItem {
		method: String,
		target: String,
		span: Span,
		first_defined: Span,
	},

	#[error("undefined interface `{interface}`")]
	UndefinedInterface { interface: String, span: Span },

	#[error("conflicting implementations of interface `{interface}` for `{target}`")]
	ConflictingInterfaceImpl {
		interface: String,
		target: String,
		span: Span,
		first_impl: Span,
	},

	#[error("duplicate method `{method}` in `impl {interface} for {target}`")]
	DuplicateImplMethod {
		method: String,
		interface: String,
		target: String,
		span: Span,
		first_defined: Span,
	},

	#[error("method `{method}` is not a member of interface `{interface}`")]
	MethodNotInInterface {
		method: String,
		interface: String,
		span: Span,
	},

	#[error("method `{method}` has mismatched `self` receiver")]
	InterfaceReceiverMismatch {
		method: String,
		span: Span,
		declared_at: Span,
	},

	#[error("method `{method}` expects {expected} parameter(s), found {found}")]
	InterfaceParamCountMismatch {
		method: String,
		expected: usize,
		found: usize,
		span: Span,
		declared_at: Span,
	},

	#[error("parameter {index} of `{method}` has type `{actual}`, expected `{expected}`")]
	InterfaceParamTypeMismatch {
		index: usize,
		method: String,
		actual: String,
		expected: String,
		span: Span,
		declared_at: Span,
	},

	#[error(
		"method `{method}` return type `{actual}` does not match interface return type `{expected}`"
	)]
	InterfaceReturnTypeMismatch {
		method: String,
		actual: String,
		expected: String,
		span: Span,
		declared_at: Span,
	},

	#[error("not all `{interface}` methods implemented for `{target}`; missing: {missing}")]
	MissingInterfaceMethods {
		interface: String,
		target: String,
		missing: String,
		span: Span,
	},

	// --- Type Resolution ---
	#[error("`List` expects 1 type argument, found {found}")]
	ListTypeArgArity { found: usize, span: Span },

	#[error("unknown type `{name}`")]
	UnknownType { name: String, span: Span },

	#[error("type `{name}` does not take type arguments")]
	UnexpectedTypeArgs { name: String, span: Span },

	// --- Statements, Bindings & Control Flow ---
	#[error("duplicate parameter `{name}`")]
	DuplicateParam {
		name: String,
		span: Span,
		first_defined: Span,
	},

	#[error("`{name}` is already declared in this scope")]
	DuplicateLocal {
		name: String,
		span: Span,
		first_defined: Span,
	},

	#[error("mismatched types: expected `{expected}`, found `{found}`")]
	TypeMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	#[error("cannot infer the type of `{constructor}` without an expected Option or Result type")]
	CannotInferFallibleConstructor { constructor: String, span: Span },

	#[error("cannot assign `{found}` to variable `{name}` of type `{expected}`")]
	AssignVarTypeMismatch {
		name: String,
		expected: String,
		found: String,
		span: Span,
	},

	#[error("cannot assign to `final` variable `{name}`")]
	AssignToFinal {
		name: String,
		span: Span,
		declared_at: Span,
	},

	#[error("cannot assign `{found}` to field of type `{expected}`")]
	AssignFieldTypeMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	#[error("cannot assign `{found}` to list element of type `{expected}`")]
	AssignIndexTypeMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	#[error("`break` used outside of a loop")]
	BreakOutsideLoop { span: Span },

	#[error("`continue` used outside of a loop")]
	ContinueOutsideLoop { span: Span },

	#[error("`while` condition must be `Bool`, found `{found}`")]
	WhileCondNotBool { found: String, span: Span },

	#[error("`if` condition must be `Bool`, found `{found}`")]
	IfCondNotBool { found: String, span: Span },

	#[error("cannot iterate over value of type `{found}`")]
	NotIterable { found: String, span: Span },

	// --- Expressions & Operators ---
	#[error("undefined variable `{name}`")]
	UndefinedVariable { name: String, span: Span },

	#[error("cannot apply unary `{op}` to `{found}`")]
	InvalidUnaryOperand {
		op: &'static str,
		found: String,
		span: Span,
	},

	#[error("logical operator expects `Bool`, found `{found}`")]
	LogicalOperandNotBool { found: String, span: Span },

	#[error("list index must be `Int`, found `{found}`")]
	IndexNotInt { found: String, span: Span },

	#[error("cannot index into value of type `{found}`")]
	CannotIndexType { found: String, span: Span },

	#[error("no field `{field}` on struct")]
	NoSuchField { field: String, span: Span },

	#[error("undefined struct `{name}`")]
	UndefinedStruct { name: String, span: Span },

	#[error("struct `{struct_name}` has no field `{field}`")]
	UnknownStructField {
		struct_name: String,
		field: String,
		span: Span,
	},

	#[error("field `{field}` specified more than once")]
	DuplicateFieldInit { field: String, span: Span },

	#[error("mismatched type for field `{field}`: expected `{expected}`, found `{found}`")]
	FieldInitTypeMismatch {
		field: String,
		expected: String,
		found: String,
		span: Span,
	},

	#[error("missing field(s) in `{struct_name}` initializer: {missing}")]
	MissingStructFields {
		struct_name: String,
		missing: String,
		span: Span,
	},

	#[error("cannot apply `?` operator to `{found}`; expected `T?` or `T throws E`")]
	TryOnNonFallible { found: String, span: Span },

	#[error("cannot use `?` on `{found}` in a function returning `{ret}`")]
	TryInIncompatibleReturn {
		found: String,
		ret: String,
		span: Span,
	},

	#[error("`?` cannot convert error type `{found}` to `{expected}`")]
	TryErrorMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	// --- Calls & Method Dispatch ---
	#[error("indirect function calls are not supported")]
	IndirectCallUnsupported { span: Span },

	#[error("built-in `{name}` expects {expected} argument(s), found {found}")]
	BuiltinArityMismatch {
		name: String,
		expected: usize,
		found: usize,
		span: Span,
	},

	#[error("undefined function `{name}`")]
	UndefinedFunction { name: String, span: Span },

	#[error("`{callee}` expects {expected} argument(s), found {found}")]
	CallArityMismatch {
		callee: String,
		expected: usize,
		found: usize,
		span: Span,
		defined_at: Span,
	},

	#[error("mismatched argument type: expected `{expected}`, found `{found}`")]
	CallArgTypeMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	#[error("undefined type or enum `{name}`")]
	UndefinedQualifier { name: String, span: Span },

	#[error("`{qualifier}::{method}` takes `self` and must be called as a method")]
	InstanceMethodCalledAsAssoc {
		qualifier: String,
		method: String,
		span: Span,
	},

	#[error("no associated function `{method}` found for `{qualifier}`")]
	NoSuchAssocFn {
		qualifier: String,
		method: String,
		span: Span,
	},

	#[error("no method `{method}` found for `List`")]
	NoSuchListMethod { method: String, span: Span },

	#[error("method `List.{method}` expects {expected} argument(s), found {found}")]
	ListMethodArityMismatch {
		method: String,
		expected: usize,
		found: usize,
		span: Span,
	},

	#[error("mismatched argument for `List.push`: expected `{expected}`, found `{found}`")]
	ListPushTypeMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	#[error("no method `{method}` found on interface `{interface}`")]
	NoSuchInterfaceMethod {
		method: String,
		interface: String,
		span: Span,
	},

	#[error("no method `{method}` found for type `{ty}`")]
	NoSuchMethod {
		method: String,
		ty: String,
		span: Span,
	},

	#[error("ambiguous method `{method}` on `{ty}`: implemented by {interfaces}")]
	AmbiguousMethod {
		method: String,
		ty: String,
		interfaces: String,
		span: Span,
	},

	#[error("cannot call method `{method}` on value of type `{ty}`")]
	CannotCallMethodOnType {
		method: String,
		ty: String,
		span: Span,
	},

	// --- Enums & Pattern Matching ---
	#[error("undefined enum `{name}`")]
	UndefinedEnum { name: String, span: Span },

	#[error("enum `{enum_name}` has no variant `{variant}`")]
	UndefinedEnumVariant {
		enum_name: String,
		variant: String,
		span: Span,
	},

	#[error("variant `{enum_name}::{variant}` expects {expected} item(s), found {found}")]
	EnumTupleArityMismatch {
		enum_name: String,
		variant: String,
		expected: usize,
		found: usize,
		span: Span,
	},

	#[error("mismatched variant payload: expected `{expected}`, found `{found}`")]
	EnumTuplePayloadTypeMismatch {
		expected: String,
		found: String,
		span: Span,
	},

	#[error("mismatched payload kind for `{enum_name}::{variant}`")]
	EnumPayloadKindMismatch {
		enum_name: String,
		variant: String,
		span: Span,
	},

	#[error("variant `{enum_name}::{variant}` has no field `{field}`")]
	UnknownVariantField {
		enum_name: String,
		variant: String,
		field: String,
		span: Span,
	},

	#[error("duplicate field `{field}` in initializer")]
	DuplicateVariantFieldInit { field: String, span: Span },

	#[error("missing field(s) in `{enum_name}::{variant}` initializer: {missing}")]
	MissingVariantFields {
		enum_name: String,
		variant: String,
		missing: String,
		span: Span,
	},

	#[error("`match` must have at least one arm")]
	EmptyMatch { span: Span },

	#[error("duplicate binding `{name}` in pattern")]
	DuplicatePatternBinding { name: String, span: Span },

	#[error("mismatched pattern: expected `{expected}`, found `{found}`")]
	PatternTypeMismatch {
		expected: String,
		found: &'static str,
		span: Span,
	},

	#[error("undefined struct `{name}` in pattern")]
	UndefinedStructInPattern { name: String, span: Span },

	#[error("mismatched struct pattern `{name}`")]
	StructPatternTypeMismatch { name: String, span: Span },

	#[error("undefined enum `{name}` in pattern")]
	UndefinedEnumInPattern { name: String, span: Span },

	#[error("mismatched enum pattern `{name}`")]
	EnumPatternTypeMismatch { name: String, span: Span },

	#[error("mismatched pattern kind for `{enum_name}::{variant}`")]
	EnumPatternKindMismatch {
		enum_name: String,
		variant: String,
		span: Span,
	},

	#[error("float and string literal patterns are not yet supported")]
	UnsupportedLiteralPattern { span: Span },

	// --- Modules, Imports & Visibility ---
	#[error("cannot find `{name}` in module `{module}`")]
	UnresolvedImportItem {
		name: String,
		module: String,
		span: Span,
	},

	#[error("`{name}` in module `{module}` is private")]
	PrivateImportItem {
		name: String,
		module: String,
		span: Span,
		defined_at: Span,
	},

	#[error("duplicate imported binding `{name}`")]
	DuplicateImportBinding { name: String, span: Span },

	#[error("method `{method}` on `{ty}` is private")]
	PrivateMethod {
		method: String,
		ty: String,
		span: Span,
		defined_at: Span,
	},

	#[error("cannot call `{item}` on module `{module}`")]
	NotCallableInModule {
		item: String,
		module: String,
		span: Span,
	},

	#[error("missing return value: expected `{expected}`")]
	MissingReturn { expected: String, span: Span },

	#[error("unreachable code")]
	UnreachableCode { span: Span },

	#[error("cannot redefine built-in type `{name}`")]
	ReservedBuiltinType { name: String, span: Span },

	#[error("non-exhaustive patterns: {missing}")]
	NonExhaustiveMatch { missing: String, span: Span },
}

impl From<SemaError> for Diagnostic {
	fn from(err: SemaError) -> Self {
		let msg = err.to_string();
		match err {
			SemaError::MissingEntryPoint => Diagnostic::error(msg, Span::default()),

			SemaError::DuplicateType {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateFunction {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateStructField {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateEnumVariant {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateVariantField {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateInterfaceMethod {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateInherentItem {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateImplMethod {
				span,
				first_defined,
				..
			}
			| SemaError::DuplicateParam {
				span,
				first_defined,
				..
			} => Diagnostic::error(msg, span).with_label(first_defined, "first defined here"),

			SemaError::DuplicateLocal {
				span,
				first_defined,
				..
			} => Diagnostic::error(msg, span).with_label(first_defined, "previously declared here"),

			SemaError::ConflictingInterfaceImpl {
				span, first_impl, ..
			} => Diagnostic::error(msg, span).with_label(first_impl, "first implemented here"),

			SemaError::InterfaceReceiverMismatch {
				span, declared_at, ..
			}
			| SemaError::InterfaceParamCountMismatch {
				span, declared_at, ..
			}
			| SemaError::InterfaceParamTypeMismatch {
				span, declared_at, ..
			}
			| SemaError::InterfaceReturnTypeMismatch {
				span, declared_at, ..
			} => Diagnostic::error(msg, span).with_label(declared_at, "declared in interface here"),

			SemaError::AssignToFinal {
				span, declared_at, ..
			} => Diagnostic::error(msg, span).with_label(declared_at, "declared as `final` here"),

			SemaError::CallArityMismatch {
				span, defined_at, ..
			} => Diagnostic::error(msg, span).with_label(defined_at, "defined here"),

			SemaError::InvalidMainArity { span, .. }
			| SemaError::RedefineBuiltin { span, .. }
			| SemaError::InterfaceMethodMissingSelf { span, .. }
			| SemaError::ReservedBuiltinType { span, .. }
			| SemaError::SelfNotFirstParam { span }
			| SemaError::SelfOutsideImpl { span }
			| SemaError::ImplForInterface { span, .. }
			| SemaError::UndefinedImplTarget { span, .. }
			| SemaError::UndefinedInterface { span, .. }
			| SemaError::MethodNotInInterface { span, .. }
			| SemaError::MissingInterfaceMethods { span, .. }
			| SemaError::ListTypeArgArity { span, .. }
			| SemaError::UnknownType { span, .. }
			| SemaError::UnexpectedTypeArgs { span, .. }
			| SemaError::TypeMismatch { span, .. }
			| SemaError::CannotInferFallibleConstructor { span, .. }
			| SemaError::AssignVarTypeMismatch { span, .. }
			| SemaError::AssignFieldTypeMismatch { span, .. }
			| SemaError::AssignIndexTypeMismatch { span, .. }
			| SemaError::BreakOutsideLoop { span }
			| SemaError::ContinueOutsideLoop { span }
			| SemaError::WhileCondNotBool { span, .. }
			| SemaError::IfCondNotBool { span, .. }
			| SemaError::NotIterable { span, .. }
			| SemaError::UndefinedVariable { span, .. }
			| SemaError::InvalidUnaryOperand { span, .. }
			| SemaError::LogicalOperandNotBool { span, .. }
			| SemaError::IndexNotInt { span, .. }
			| SemaError::CannotIndexType { span, .. }
			| SemaError::NoSuchField { span, .. }
			| SemaError::UndefinedStruct { span, .. }
			| SemaError::UnknownStructField { span, .. }
			| SemaError::DuplicateFieldInit { span, .. }
			| SemaError::FieldInitTypeMismatch { span, .. }
			| SemaError::MissingStructFields { span, .. }
			| SemaError::TryOnNonFallible { span, .. }
			| SemaError::TryInIncompatibleReturn { span, .. }
			| SemaError::TryErrorMismatch { span, .. }
			| SemaError::IndirectCallUnsupported { span }
			| SemaError::BuiltinArityMismatch { span, .. }
			| SemaError::UndefinedFunction { span, .. }
			| SemaError::CallArgTypeMismatch { span, .. }
			| SemaError::UndefinedQualifier { span, .. }
			| SemaError::InstanceMethodCalledAsAssoc { span, .. }
			| SemaError::NoSuchAssocFn { span, .. }
			| SemaError::NoSuchListMethod { span, .. }
			| SemaError::ListMethodArityMismatch { span, .. }
			| SemaError::ListPushTypeMismatch { span, .. }
			| SemaError::NoSuchInterfaceMethod { span, .. }
			| SemaError::NoSuchMethod { span, .. }
			| SemaError::AmbiguousMethod { span, .. }
			| SemaError::CannotCallMethodOnType { span, .. }
			| SemaError::UndefinedEnum { span, .. }
			| SemaError::UndefinedEnumVariant { span, .. }
			| SemaError::EnumTupleArityMismatch { span, .. }
			| SemaError::EnumTuplePayloadTypeMismatch { span, .. }
			| SemaError::EnumPayloadKindMismatch { span, .. }
			| SemaError::UnknownVariantField { span, .. }
			| SemaError::DuplicateVariantFieldInit { span, .. }
			| SemaError::MissingVariantFields { span, .. }
			| SemaError::EmptyMatch { span }
			| SemaError::DuplicatePatternBinding { span, .. }
			| SemaError::PatternTypeMismatch { span, .. }
			| SemaError::UndefinedStructInPattern { span, .. }
			| SemaError::StructPatternTypeMismatch { span, .. }
			| SemaError::UndefinedEnumInPattern { span, .. }
			| SemaError::EnumPatternTypeMismatch { span, .. }
			| SemaError::EnumPatternKindMismatch { span, .. }
			| SemaError::UnsupportedLiteralPattern { span }
			| SemaError::UnresolvedImportItem { span, .. }
			| SemaError::PrivateImportItem { span, .. }
			| SemaError::DuplicateImportBinding { span, .. }
			| SemaError::PrivateMethod { span, .. }
			| SemaError::MissingReturn { span, .. }
			| SemaError::NotCallableInModule { span, .. }
			| SemaError::NonExhaustiveMatch { span, .. } => Diagnostic::error(msg, span),

			SemaError::UnreachableCode { span } => Diagnostic::warning(msg, span),
		}
	}
}
