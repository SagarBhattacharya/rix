#![cfg_attr(not(test), no_std)]

mod objects;
mod utils;

/// Process entry point initializing Boehm GC and invoking compiled `rix_main`.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn main() -> i32 {
	use crate::utils::panic::writeln_stdout_fmt;
	use rix_abi::Tagged;

	unsafe extern "C" {
		fn rix_main() -> Tagged;
	}

	utils::gc::init();
	let result = unsafe { rix_main() };
	if result.is_int() {
		let mut buf = itoa::Buffer::new();
		writeln_stdout_fmt(format_args!(
			"rix_main => {}",
			buf.format(result.untag_int())
		));
	}
	0
}

#[cfg(test)]
mod abi_contract_tests {
	use crate::objects::enums::{
		__rix_rt_enum_new, __rix_rt_enum_slot_get, __rix_rt_enum_slot_set, __rix_rt_enum_tag,
	};
	use crate::objects::lists::{
		__rix_rt_list_get, __rix_rt_list_new, __rix_rt_list_set, rix_m_list_len, rix_m_list_pop,
		rix_m_list_push,
	};
	use crate::objects::strings::{__rix_rt_add, __rix_rt_str_new};
	use crate::objects::structs::{__rix_rt_field_get, __rix_rt_field_set, __rix_rt_struct_new};
	use crate::utils::builtins::{__rix_rt_trap, rix_bi_panic, rix_bi_print};
	use rix_abi::{BuiltinFn, InternalFn, IntrinsicMethod, RuntimeSymbol, Tagged};

	/// Type-checks an `extern "C"` function pointer against its declared ABI arity.
	fn assert_arity<F>(sym: impl Into<RuntimeSymbol>, arity: usize, _fn_ptr: F) {
		assert_eq!(sym.into().arity(), arity);
	}

	#[test]
	fn verify_all_runtime_abi_signatures_and_symbols() {
		for &b in BuiltinFn::ALL {
			match b {
				BuiltinFn::Print => {
					let f: extern "C" fn(Tagged) -> Tagged = rix_bi_print;
					assert_arity(b, 1, f);
					assert_eq!(b.symbol(), "rix_bi_print");
				}
				BuiltinFn::Panic => {
					let f: extern "C" fn(Tagged) -> ! = rix_bi_panic;
					assert_arity(b, 1, f);
					assert_eq!(b.symbol(), "rix_bi_panic");
				}
			}
		}

		for &m in IntrinsicMethod::ALL {
			match m {
				IntrinsicMethod::ListLen => {
					let f: extern "C" fn(Tagged) -> Tagged = rix_m_list_len;
					assert_arity(m, 1, f);
					assert_eq!(m.symbol(), "rix_m_list_len");
				}
				IntrinsicMethod::ListPush => {
					let f: extern "C" fn(Tagged, Tagged) -> Tagged = rix_m_list_push;
					assert_arity(m, 2, f);
					assert_eq!(m.symbol(), "rix_m_list_push");
				}
				IntrinsicMethod::ListPop => {
					let f: extern "C" fn(Tagged) -> Tagged = rix_m_list_pop;
					assert_arity(m, 1, f);
					assert_eq!(m.symbol(), "rix_m_list_pop");
				}
			}
		}

		for &i in InternalFn::ALL {
			match i {
				InternalFn::StrNew => {
					let f: extern "C" fn(*const u8, i64) -> Tagged = __rix_rt_str_new;
					assert_arity(i, 2, f);
					assert_eq!(i.symbol(), "__rix_rt_str_new");
				}
				InternalFn::Add => {
					let f: extern "C" fn(Tagged, Tagged) -> Tagged = __rix_rt_add;
					assert_arity(i, 2, f);
					assert_eq!(i.symbol(), "__rix_rt_add");
				}
				InternalFn::StructNew => {
					let f: extern "C" fn(i64, i64) -> Tagged = __rix_rt_struct_new;
					assert_arity(i, 2, f);
					assert_eq!(i.symbol(), "__rix_rt_struct_new");
				}
				InternalFn::FieldGet => {
					let f: extern "C" fn(Tagged, *const u8, i64) -> Tagged = __rix_rt_field_get;
					assert_arity(i, 3, f);
					assert_eq!(i.symbol(), "__rix_rt_field_get");
				}
				InternalFn::FieldSet => {
					let f: extern "C" fn(Tagged, *const u8, i64, Tagged) -> Tagged = __rix_rt_field_set;
					assert_arity(i, 4, f);
					assert_eq!(i.symbol(), "__rix_rt_field_set");
				}
				InternalFn::EnumNew => {
					let f: extern "C" fn(i64, i64, i64) -> Tagged = __rix_rt_enum_new;
					assert_arity(i, 3, f);
					assert_eq!(i.symbol(), "__rix_rt_enum_new");
				}
				InternalFn::EnumSlotGet => {
					let f: extern "C" fn(Tagged, i64) -> Tagged = __rix_rt_enum_slot_get;
					assert_arity(i, 2, f);
					assert_eq!(i.symbol(), "__rix_rt_enum_slot_get");
				}
				InternalFn::EnumSlotSet => {
					let f: extern "C" fn(Tagged, i64, Tagged) -> Tagged = __rix_rt_enum_slot_set;
					assert_arity(i, 3, f);
					assert_eq!(i.symbol(), "__rix_rt_enum_slot_set");
				}
				InternalFn::EnumTag => {
					let f: extern "C" fn(Tagged, i64) -> Tagged = __rix_rt_enum_tag;
					assert_arity(i, 2, f);
					assert_eq!(i.symbol(), "__rix_rt_enum_tag");
				}
				InternalFn::ListNew => {
					let f: extern "C" fn(i64) -> Tagged = __rix_rt_list_new;
					assert_arity(i, 1, f);
					assert_eq!(i.symbol(), "__rix_rt_list_new");
				}
				InternalFn::ListGet => {
					let f: extern "C" fn(Tagged, Tagged) -> Tagged = __rix_rt_list_get;
					assert_arity(i, 2, f);
					assert_eq!(i.symbol(), "__rix_rt_list_get");
				}
				InternalFn::ListSet => {
					let f: extern "C" fn(Tagged, Tagged, Tagged) -> Tagged = __rix_rt_list_set;
					assert_arity(i, 3, f);
					assert_eq!(i.symbol(), "__rix_rt_list_set");
				}
				InternalFn::Trap => {
					let f: extern "C" fn() -> ! = __rix_rt_trap;
					assert_arity(i, 0, f);
					assert_eq!(i.symbol(), "__rix_rt_trap");
				}
				InternalFn::ItableLookup => {
					let f: extern "C" fn(Tagged, i64, i64) -> usize =
						crate::objects::itables::__rix_rt_itable_lookup;
					assert_arity(i, 3, f);
					assert_eq!(i.symbol(), "__rix_rt_itable_lookup");
				}
				InternalFn::DuckLookup => {
					let f: extern "C" fn(Tagged, *const u8, i64) -> usize =
						crate::objects::itables::__rix_rt_duck_lookup;
					assert_arity(i, 3, f);
					assert_eq!(i.symbol(), "__rix_rt_duck_lookup");
				}
			}
		}
	}
}
