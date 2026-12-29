use alloc_crate::sync::Arc;

use crate::decl::{DeclFile, file::DeclFileBuilder};
use crate::decl::{
	DeclNs,
	body::{Body, Field, Fields},
	id::ItemId,
	item::Item,
	items::TypeId,
};
use crate::utils::OnceBox;

const INST_RAW_ID: u16 = 0xf000;
const DUR_RAW_ID: u16 = 0xf001;
const DEC_RAW_ID: u16 = 0xf002;
const COLOR_RAW_ID: u16 = 0xf003;
const UNITDEF_ID: u16 = 0xf010;

#[cfg(feature = "rich-unitfield")]
pub(crate) fn unit_def_typeid(unit_type: TypeId) -> TypeId {
	TypeId::with_params_unchecked(DeclNs::BUILT_INS, ItemId(UNITDEF_ID), [unit_type])
}

pub(crate) const INST_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(INST_RAW_ID));
pub(crate) const DUR_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(DUR_RAW_ID));
pub(crate) const DEC_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(DEC_RAW_ID));
pub(crate) const COLOR_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(COLOR_RAW_ID));

static PRIVATE_FILE: OnceBox<DeclFile> = OnceBox::new();

pub(crate) fn build_private_file() -> DeclFile {
	let mut file = DeclFileBuilder::new("@structom/private");

	fn inst_raw(file: &mut DeclFileBuilder) {
		let mut fields = Fields::new(true);
		fields.add_field(Field::new("secs", TypeId::I64)).unwrap();
		fields.add_field(Field::new("nanos", TypeId::U32)).unwrap();
		let item = Item::struct_("InstRaw", Body::Fields(fields)).unwrap();
		file.add_item_at(item, INST_RAW_ID).unwrap();
	}
	inst_raw(&mut file);

	#[cfg(feature = "rich-dur")]
	fn dur_raw(file: &mut DeclFileBuilder) {
		use crate::{decl::rich::Unit, value::Value};

		let mut item = Item::struct_("DurRaw", Body::Tagged(TypeId::I64)).unwrap();
		let unitfield = item.rich_notation_mut().add_unitfield().unwrap();
		for (names, mult, max) in [
			(&["y", "yr", "year"][..], 31_536_000_000_000i64, 292471),
			(&["d", "day"], 86_400_000_000, 364),
			(&["h", "hr", "hour"], 3_600_000_000, 23),
			(&["m", "min", "minute"], 60_000_000, 59),
			(&["s", "sec", "second"], 1_000_000, 59),
			(&["ms", "milli", "millisecond"], 1_000, 999),
			(&["us", "micro", "microsecond"], 1, 999),
		] {
			let unit = Unit::with_bounds(
				names.iter().copied(),
				Value::from(mult as i64),
				None,
				Some(Value::from(max as i64)),
			);
			unitfield.add(unit).unwrap();
		}
		file.add_item_at(item, DUR_RAW_ID).unwrap();
	}
	#[cfg(feature = "rich-dur")]
	dur_raw(&mut file);

	fn dec_raw(file: &mut DeclFileBuilder) {
		let mut fields = Fields::new(true);
		fields.add_field(Field::new("exp", TypeId::I32)).unwrap();
		fields.add_field(Field::new("mant", TypeId::BINT)).unwrap();
		let item = Item::struct_("DecRaw", Body::Fields(fields)).unwrap();
		file.add_item_at(item, DEC_RAW_ID).unwrap();
	}
	dec_raw(&mut file);

	fn color_raw(file: &mut DeclFileBuilder) {
		let mut fields = Fields::new(true);
		fields.add_field(Field::new("r", TypeId::U8)).unwrap();
		fields.add_field(Field::new("g", TypeId::U8)).unwrap();
		fields.add_field(Field::new("b", TypeId::U8)).unwrap();
		fields.add_field(Field::new("a", TypeId::U8)).unwrap();
		let item = Item::struct_("ColorRaw", Body::Fields(fields)).unwrap();
		file.add_item_at(item, COLOR_RAW_ID).unwrap();
	}
	color_raw(&mut file);

	#[cfg(feature = "rich-unitfield")]
	fn unit_def(file: &mut DeclFileBuilder) {
		let unit_type = TypeId::new_unchecked(DeclNs::GENERIC_PARAMS, ItemId(0));
		let mut fields = Fields::new(false);
		fields.add_field(Field::new("name", TypeId::list(TypeId::STR))).unwrap();
		fields.add_field(Field::new("mult", unit_type.clone())).unwrap();
		let mut field = Field::new("min", unit_type.clone());
		field.set_optional(None);
		fields.add_field(field).unwrap();
		let mut field = Field::new("max", unit_type);
		field.set_optional(None);
		fields.add_field(field).unwrap();

		let mut item = Item::struct_("UnitDef", Body::Fields(fields)).unwrap();
		item.generic_params_mut().add("UnitType").unwrap();
		file.add_item_at(item, UNITDEF_ID).unwrap();
	}
	#[cfg(feature = "rich-unitfield")]
	unit_def(&mut file);

	Arc::into_inner(file.finalize().unwrap().0).unwrap()
}
pub(crate) fn private_file() -> &'static DeclFile {
	PRIVATE_FILE.get_or_init(build_private_file)
}
