use core::num::NonZeroU16;

use alloc_crate::vec::Vec;
use compact_str::CompactString;

use crate::decl::{
	AssignError, DeclProv,
	body::Body,
	id::{FieldId, ItemId, check_ident},
	items::TypeId,
	resolve_item,
	rich::{BitFieldTarget, RichCapabilities, RichTarget},
};

#[derive(Debug, Clone)]
pub enum BitFieldType {
	Atomic(NonZeroU16),
	Typed(TypeId),
}

#[derive(Debug, Clone)]
pub struct BitFieldField {
	name: CompactString,
	id: FieldId,
	offset: u16,
	size: u16,
	type_: BitFieldType,
}
impl BitFieldField {
	pub fn name(&self) -> &str {
		&self.name
	}
	pub fn id(&self) -> FieldId {
		self.id
	}
	pub fn type_(&self) -> &BitFieldType {
		&self.type_
	}
	pub fn size(&self) -> u16 {
		self.size
	}
	pub fn offset(&self) -> u16 {
		self.offset
	}
}

#[derive(Debug, Clone)]
pub struct BitField {
	pub(crate) size: u16,
	pub(crate) target: BitFieldTarget,
	top: u16,
	fields: Vec<BitFieldField>,
}

impl BitField {
	pub fn new(size: u16) -> Self {
		Self { size, top: 0, target: BitFieldTarget::None, fields: Vec::new() }
	}
	pub fn add(
		&mut self, name: &str, type_: BitFieldType, prov: &dyn DeclProv,
	) -> Result<FieldId, AssignError> {
		self.add_compact(CompactString::from(name), type_, prov)
	}
	pub(crate) fn add_compact(
		&mut self, name: CompactString, type_: BitFieldType, prov: &dyn DeclProv,
	) -> Result<FieldId, AssignError> {
		check_ident(&name).map_err(|_| AssignError::InvalidName)?;
		if name != "_" && self.fields.iter().any(|field| field.name == name) {
			return Err(AssignError::DuplicateName);
		}

		let size = match &type_ {
			BitFieldType::Atomic(size) => (*size).into(),
			BitFieldType::Typed(typeid) if *typeid == TypeId::BOOL => 1,
			BitFieldType::Typed(typeid) => {
				let item = resolve_item(typeid, prov)
					.map_err(|_| AssignError::UnresolvedType)?;
				if let Some(bitfield) = item.rich_notation().as_bitfield() {
					bitfield.size()
				} else {
					return Err(AssignError::InvalidType);
				}
			}
		};

		if self.top as u32 + size as u32 > self.size as u32 {
			return Err(AssignError::FullCapacity);
		}

		let offset = self.top;
		self.top += size;
		let id = FieldId(self.fields.len() as u16);
		self.fields.push(BitFieldField { name, id, type_, offset, size });
		Ok(id)
	}
	pub fn size(&self) -> u16 {
		self.size
	}
	pub fn field_by_name(&self, name: &str) -> Option<&BitFieldField> {
		self.fields.iter().find_map(|field| (field.name == name).then_some(field))
	}
	pub fn field_by_id(&self, id: FieldId) -> Option<&BitFieldField> {
		self.fields.get(id.0 as usize)
	}
	pub fn field_count(&self) -> usize {
		self.fields.len()
	}
	pub fn fields(&self) -> &[BitFieldField] {
		&self.fields
	}
	pub fn fields_iter(&self) -> core::slice::Iter<'_, BitFieldField> {
		self.fields.iter()
	}
}

pub(super) fn set_bitfield_caps(target: RichTarget, caps: &mut RichCapabilities) {
	match target {
		RichTarget::Body(Body::Tagged(typeid)) if typeid.is_builtin() => {
			(caps.bitfield_target, caps.bitfield_size) = match typeid.item() {
				ItemId::U8 => (BitFieldTarget::U8, 8),
				ItemId::U16 => (BitFieldTarget::U16, 16),
				ItemId::U32 => (BitFieldTarget::U32, 32),
				ItemId::U64 => (BitFieldTarget::U64, 64),
				ItemId::ARR if typeid.params()[0] == TypeId::U8 => {
					let len = typeid.params()[1].item().value();
					if len <= 256 {
						(BitFieldTarget::Arr, len * 8)
					} else {
						(BitFieldTarget::None, 0)
					}
				}
				_ => (BitFieldTarget::None, 0),
			}
		}
		RichTarget::Union(union)
			if union.variants().iter().all(|var| var.body().is_none()) =>
		{
			caps.bitfield_target = BitFieldTarget::Union;
			caps.bitfield_size = if union.variants().len() == 0 {
				0
			} else {
				(union.largest_variant.bit_width() as u16).min(1)
			};
		}
		_ => {}
	}
}
