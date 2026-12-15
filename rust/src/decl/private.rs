use core::sync::atomic::{AtomicPtr, Ordering};

use alloc_crate::sync::Arc;

use crate::decl::{DeclFile, file::DeclFileBuilder};
#[cfg(feature = "rich-unitfield")]
use crate::decl::{
	DeclNs,
	body::{Body, Field, Fields},
	id::ItemId,
	item::Item,
	items::TypeId,
};

const INST_RAW_ID: u16 = 0xf000;
const DEC_RAW_ID: u16 = 0xf001;
const COLOR_RAW_ID: u16 = 0xf002;
const UNITDEF_ID: u16 = 0xf010;

#[cfg(feature = "rich-unitfield")]
pub fn unit_def_typeid(unit_type: TypeId) -> TypeId {
	TypeId::with_params_unchecked(DeclNs::BUILT_INS, ItemId(UNITDEF_ID), [unit_type])
}

pub const INST_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(INST_RAW_ID));
pub const DEC_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(DEC_RAW_ID));
pub const COLOR_RAW_TYPEID: TypeId =
	TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId(COLOR_RAW_ID));

pub static PRIVATE_FILE: AtomicPtr<DeclFile> = AtomicPtr::new(core::ptr::null_mut());
pub fn init_private_file() -> &'static DeclFile {
	let mut file = DeclFileBuilder::new("@structom/private");

	{
		let mut fields = Fields::new(true);
		fields.add_field(Field::new("secs", TypeId::I64)).unwrap();
		fields.add_field(Field::new("nanos", TypeId::U32)).unwrap();
		let item = Item::struct_("InstRaw", Body::Fields(fields)).unwrap();
		file.add_item_at(item, INST_RAW_ID).unwrap();
	}

	{
		let mut fields = Fields::new(true);
		fields.add_field(Field::new("exp", TypeId::I32)).unwrap();
		fields.add_field(Field::new("mant", TypeId::BINT)).unwrap();
		let item = Item::struct_("DecRaw", Body::Fields(fields)).unwrap();
		file.add_item_at(item, DEC_RAW_ID).unwrap();
	}

	{
		let mut fields = Fields::new(true);
		fields.add_field(Field::new("r", TypeId::U8)).unwrap();
		fields.add_field(Field::new("g", TypeId::U8)).unwrap();
		fields.add_field(Field::new("b", TypeId::U8)).unwrap();
		fields.add_field(Field::new("a", TypeId::U8)).unwrap();
		let item = Item::struct_("ColorRaw", Body::Fields(fields)).unwrap();
		file.add_item_at(item, COLOR_RAW_ID).unwrap();
	}

	#[cfg(feature = "rich-unitfield")]
	{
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
	};

	let new = Arc::into_raw(file.finalize().unwrap().0) as *mut DeclFile;
	let ptr = match PRIVATE_FILE.compare_exchange(
		core::ptr::null_mut(),
		new,
		Ordering::AcqRel,
		Ordering::Acquire,
	) {
		Ok(_) => new,
		Err(existing) => {
			drop(unsafe { Arc::from_raw(new) });
			existing
		}
	};
	unsafe { &*ptr }
}
pub fn private_file() -> &'static DeclFile {
	match unsafe { PRIVATE_FILE.load(Ordering::Acquire).as_ref() } {
		Some(f) => f,
		None => init_private_file(),
	}
}
