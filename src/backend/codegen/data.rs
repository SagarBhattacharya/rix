use qbe::{DataDef, DataItem, Linkage, Module, Type};
use rix_abi::Mangler;

use crate::backend::rix_ir::{ItableLayout, StructLayout};

pub(super) fn emit_struct_tables(qbe_mod: &mut Module, structs: &[StructLayout]) {
	if structs.is_empty() {
		qbe_mod.add_data(DataDef::new(
			Linkage::public(),
			Mangler::STRUCT_TABLE,
			Some(8),
			vec![(Type::Long, DataItem::Const(0))],
		));
		qbe_mod.add_data(DataDef::new(
			Linkage::public(),
			Mangler::STRUCT_COUNT,
			Some(8),
			vec![(Type::Long, DataItem::Const(0))],
		));
		return;
	}

	let mut desc_items = Vec::with_capacity(structs.len() * 2);

	for (type_id, layout) in structs.iter().enumerate() {
		let mut field_desc_items = Vec::with_capacity(layout.fields.len() * 2);

		for (field_idx, field_name) in layout.fields.iter().enumerate() {
			let sym = Mangler::struct_field_name(type_id, field_idx).to_string();
			qbe_mod.add_data(emit_bytes_data(&sym, field_name.as_bytes()));

			field_desc_items.push((Type::Long, DataItem::Symbol(sym, None)));
			field_desc_items.push((Type::Long, DataItem::Const(field_name.len() as u64)));
		}

		let fields_sym = Mangler::struct_fields_table(type_id).to_string();
		let fields_data = if field_desc_items.is_empty() {
			vec![(Type::Long, DataItem::Const(0))]
		} else {
			field_desc_items
		};
		qbe_mod.add_data(DataDef::new(
			Linkage::private(),
			&fields_sym,
			Some(8),
			fields_data,
		));

		desc_items.push((Type::Long, DataItem::Const(layout.fields.len() as u64)));
		desc_items.push((Type::Long, DataItem::Symbol(fields_sym, None)));
	}

	qbe_mod.add_data(DataDef::new(
		Linkage::private(),
		Mangler::STRUCT_DESCS,
		Some(8),
		desc_items,
	));
	qbe_mod.add_data(DataDef::new(
		Linkage::public(),
		Mangler::STRUCT_TABLE,
		Some(8),
		vec![(
			Type::Long,
			DataItem::Symbol(Mangler::STRUCT_DESCS.into(), None),
		)],
	));
	qbe_mod.add_data(DataDef::new(
		Linkage::public(),
		Mangler::STRUCT_COUNT,
		Some(8),
		vec![(Type::Long, DataItem::Const(structs.len() as u64))],
	));
}

pub(super) fn emit_itable_tables(qbe_mod: &mut Module, itables: &[ItableLayout]) {
	if itables.is_empty() {
		qbe_mod.add_data(DataDef::new(
			Linkage::public(),
			Mangler::ITABLE_TABLE,
			Some(8),
			vec![(Type::Long, DataItem::Const(0))],
		));
		qbe_mod.add_data(DataDef::new(
			Linkage::public(),
			Mangler::ITABLE_COUNT,
			Some(8),
			vec![(Type::Long, DataItem::Const(0))],
		));
		return;
	}

	let mut desc_items = Vec::with_capacity(itables.len() * 6);

	for (itable_idx, it) in itables.iter().enumerate() {
		let methods_sym = Mangler::itable_methods(&it.target_type, &it.interface_name).to_string();
		let names_sym = Mangler::itable_method_names(&it.target_type, &it.interface_name).to_string();

		let mut method_items = Vec::with_capacity(it.methods.len());
		let mut name_items = Vec::with_capacity(it.method_names.len() * 2);

		for (slot_idx, (m_sym, m_name)) in it.methods.iter().zip(&it.method_names).enumerate() {
			method_items.push((
				Type::Long,
				DataItem::Symbol(Mangler::free_fn(m_sym).to_string(), None),
			));

			let str_sym = Mangler::itable_method_name_str(itable_idx, slot_idx).to_string();
			qbe_mod.add_data(emit_bytes_data(&str_sym, m_name.as_bytes()));
			name_items.push((Type::Long, DataItem::Symbol(str_sym, None)));
			name_items.push((Type::Long, DataItem::Const(m_name.len() as u64)));
		}

		if method_items.is_empty() {
			method_items.push((Type::Long, DataItem::Const(0)));
			name_items.push((Type::Long, DataItem::Const(0)));
		}

		qbe_mod.add_data(DataDef::new(
			Linkage::private(),
			&methods_sym,
			Some(8),
			method_items,
		));
		qbe_mod.add_data(DataDef::new(
			Linkage::private(),
			&names_sym,
			Some(8),
			name_items,
		));

		desc_items.push((Type::Long, DataItem::Const(u64::from(it.heap_kind))));
		desc_items.push((Type::Long, DataItem::Const(u64::from(it.concrete_type_id))));
		desc_items.push((Type::Long, DataItem::Const(u64::from(it.interface_id))));
		desc_items.push((Type::Long, DataItem::Const(it.methods.len() as u64)));
		desc_items.push((Type::Long, DataItem::Symbol(methods_sym, None)));
		desc_items.push((Type::Long, DataItem::Symbol(names_sym, None)));
	}

	qbe_mod.add_data(DataDef::new(
		Linkage::private(),
		Mangler::ITABLE_DESCS,
		Some(8),
		desc_items,
	));
	qbe_mod.add_data(DataDef::new(
		Linkage::public(),
		Mangler::ITABLE_TABLE,
		Some(8),
		vec![(
			Type::Long,
			DataItem::Symbol(Mangler::ITABLE_DESCS.into(), None),
		)],
	));
	qbe_mod.add_data(DataDef::new(
		Linkage::public(),
		Mangler::ITABLE_COUNT,
		Some(8),
		vec![(Type::Long, DataItem::Const(itables.len() as u64))],
	));
}

pub(super) fn emit_string_data(idx: usize, lit: &str) -> DataDef {
	emit_bytes_data(&Mangler::string_lit(idx).to_string(), lit.as_bytes())
}

pub(super) fn emit_bytes_data(symbol: &str, bytes: &[u8]) -> DataDef {
	let mut items: Vec<(Type, DataItem)> = bytes
		.iter()
		.map(|&b| (Type::Byte, DataItem::Const(u64::from(b))))
		.collect();
	items.push((Type::Byte, DataItem::Const(0)));
	DataDef::new(Linkage::private(), symbol, None, items)
}
