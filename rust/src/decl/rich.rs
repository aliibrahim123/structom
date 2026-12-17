#[cfg(feature = "rich-bitfield")]
use core::num::NonZeroU16;
#[cfg(feature = "rich-unitfield")]
use core::ops::Index;

#[cfg(feature = "rich-bitfield")]
use crate::decl::{DeclProv, id::FieldId, resolve_item};
#[cfg(feature = "rich-unitfield")]
use crate::{decl::DeclNs, utils::HashMap};

use alloc_crate::{boxed::Box, string::String, vec::Vec};
use compact_str::CompactString;
use thin_vec::ThinVec;

use crate::{
	decl::{
		AssignError,
		body::Body,
		id::{ItemId, check_ident},
		items::TypeId,
		union::Union,
	},
	value::Value,
};

#[derive(Debug, Clone)]
pub struct MetadataItem {
	name: CompactString,
	params: ThinVec<Value>,
}
impl MetadataItem {
	pub fn name(&self) -> &str {
		self.name.as_str()
	}
	pub fn params_count(&self) -> usize {
		self.params.len()
	}
	pub fn params(&self) -> &[Value] {
		&self.params
	}
}

#[derive(Debug, Clone, Default)]
pub struct Metadata(ThinVec<MetadataItem>);
impl Metadata {
	pub fn new() -> Self {
		Self::new_const()
	}
	pub(crate) const fn new_const() -> Self {
		Self(ThinVec::new())
	}
}
impl Metadata {
	pub fn len(&self) -> usize {
		self.0.len()
	}
	pub fn add(
		&mut self, name: &str, params: impl IntoIterator<Item = Value>,
	) -> Result<(), AssignError> {
		self.add_compact(CompactString::from(name), params.into_iter().collect())
	}
	pub(crate) fn add_compact(
		&mut self, name: CompactString, params: ThinVec<Value>,
	) -> Result<(), AssignError> {
		check_ident(&name)?;
		self.0.push(MetadataItem { name, params });
		Ok(())
	}
	pub fn get(&self, name: &str) -> Option<&MetadataItem> {
		self.0.iter().find(|item| item.name == name)
	}
	pub fn get_multiple(&self, name: &str) -> impl Iterator<Item = &MetadataItem> {
		self.0.iter().filter(move |item| item.name == name)
	}
	pub fn remove(&mut self, name: &str) {
		self.0.retain(|item| item.name != name);
	}
	pub fn as_slice(&self) -> &[MetadataItem] {
		&self.0
	}
	pub fn iter(&self) -> MetadataIter<'_> {
		MetadataIter(self.0.iter().map(|item| (item.name(), item.params())))
	}
}
#[derive(Debug, Clone)]
pub struct MetadataIter<'a>(
	core::iter::Map<
		core::slice::Iter<'a, MetadataItem>,
		for<'b> fn(&'b MetadataItem) -> (&'b str, &'b [Value]),
	>,
);
impl<'a> Iterator for MetadataIter<'a> {
	type Item = (&'a str, &'a [Value]);
	fn next(&mut self) -> Option<Self::Item> {
		self.0.next()
	}
	fn size_hint(&self) -> (usize, Option<usize>) {
		self.0.size_hint()
	}
}
impl<'a> DoubleEndedIterator for MetadataIter<'a> {
	fn next_back(&mut self) -> Option<Self::Item> {
		self.0.next_back()
	}
}
impl<'a> ExactSizeIterator for MetadataIter<'a> {
	fn len(&self) -> usize {
		self.0.len()
	}
}

impl<'a, G: IntoIterator<Item = Value>> FromIterator<(&'a str, G)> for Metadata {
	fn from_iter<T: IntoIterator<Item = (&'a str, G)>>(iter: T) -> Self {
		Self(ThinVec::from_iter(iter.into_iter().map(|(name, params)| MetadataItem {
			name: name.into(),
			params: ThinVec::from_iter(params),
		})))
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotationError {
	Existing,
	Disallowed,
	Invalid,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BitFieldTarget {
	#[default]
	None,
	Uint,
	Arr,
	Union,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct RichCapabilities {
	#[cfg(feature = "rich-bitfield")]
	pub(crate) bitfield_target: BitFieldTarget,
	#[cfg(feature = "rich-bitfield")]
	pub(crate) bitfield_size: u16,
	#[cfg(feature = "rich-unitfield")]
	allow_unitfield: bool,
	#[cfg(feature = "rich-unitfield")]
	unitfield_type: u16,
}

#[derive(Debug, Clone)]
pub struct RichNotation {
	pub(crate) caps: RichCapabilities,
	rich_marker: bool,
	form: Option<Box<Form>>,
}
impl RichNotation {
	pub(crate) fn new(caps: RichCapabilities) -> Self {
		Self { caps, rich_marker: false, form: None }
	}

	pub fn mark_rich(&mut self) {
		self.rich_marker = true;
	}
	pub fn is_rich(&self) -> bool {
		self.rich_marker || self.form.is_some()
	}

	pub fn add_reader(&mut self, fun: ReaderFn) -> Result<(), NotationError> {
		if matches!(self.form.as_deref(), Some(Form::Reader(_))) {
			return Err(NotationError::Existing);
		}
		self.form = Some(Box::new(Form::Reader(Reader { fun })));
		Ok(())
	}
	#[cfg(feature = "rich-bitfield")]
	pub fn add_bitfield(
		&mut self, mut bitfield: BitField, fit_container: bool,
	) -> Result<(), (BitField, NotationError)> {
		if self.caps.bitfield_target == BitFieldTarget::None {
			return Err((bitfield, NotationError::Disallowed));
		}
		if bitfield.size > self.caps.bitfield_size
			|| !bitfield.fields().is_empty()
				&& self.caps.bitfield_target == BitFieldTarget::Union
		{
			return Err((bitfield, NotationError::Invalid));
		}
		if matches!(self.form.as_deref(), Some(Form::BitField(_))) {
			return Err((bitfield, NotationError::Existing));
		}
		if fit_container {
			bitfield.size = self.caps.bitfield_size;
		}
		bitfield.target = self.caps.bitfield_target;
		self.form = Some(Box::new(Form::BitField(bitfield)));
		Ok(())
	}
	#[cfg(feature = "rich-unitfield")]
	pub fn add_unitfield(&mut self) -> Result<&mut UnitField, NotationError> {
		if !self.caps.allow_unitfield {
			return Err(NotationError::Disallowed);
		}
		if matches!(self.form.as_deref(), Some(Form::UnitField(_))) {
			return Err(NotationError::Existing);
		}
		self.form = Some(Box::new(Form::UnitField(UnitField::new(ItemId(
			self.caps.unitfield_type,
		)))));
		let Some(Form::UnitField(unitfield)) = self.form.as_deref_mut() else {
			unreachable!()
		};
		Ok(unitfield)
	}

	pub fn as_reader(&self) -> Option<&Reader> {
		self.form.as_deref().and_then(|form| match form {
			Form::Reader(reader) => Some(reader),
			_ => None,
		})
	}
	#[cfg(feature = "rich-bitfield")]
	pub fn as_bitfield(&self) -> Option<&BitField> {
		self.form.as_deref().and_then(|form| match form {
			Form::BitField(bf) => Some(bf),
			_ => None,
		})
	}
	#[cfg(feature = "rich-unitfield")]
	pub fn as_unitfield(&self) -> Option<&UnitField> {
		self.form.as_deref().and_then(|form| match form {
			Form::UnitField(uf) => Some(uf),
			_ => None,
		})
	}

	pub fn form(&self) -> Option<&Form> {
		self.form.as_deref()
	}
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum RichTarget<'a> {
	Body(&'a Body),
	Union(&'a Union),
	Other,
}

#[cfg(feature = "rich-bitfield")]
fn set_bitfield_caps(target: RichTarget, caps: &mut RichCapabilities) {
	match target {
		RichTarget::Body(Body::Tagged(typeid)) if typeid.is_builtin() => {
			(caps.bitfield_target, caps.bitfield_size) = match typeid.item() {
				ItemId::U8 => (BitFieldTarget::Uint, 8),
				ItemId::U16 => (BitFieldTarget::Uint, 16),
				ItemId::U32 => (BitFieldTarget::Uint, 32),
				ItemId::U64 => (BitFieldTarget::Uint, 64),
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
			caps.bitfield_size = union.tag_type().bits() as u16;
		}
		_ => {}
	}
}
#[cfg(feature = "rich-unitfield")]
fn set_unitfield_caps(target: RichTarget, caps: &mut RichCapabilities) {
	if let RichTarget::Body(Body::Tagged(typeid)) = target
		&& typeid.is_builtin()
	{
		#[rustfmt::skip]
		if matches!(typeid.item(),
			ItemId::U8 | ItemId::U16 | ItemId::U32 | ItemId::U64 |
			ItemId::I8 | ItemId::I16 | ItemId::I32 | ItemId::I64 |
			ItemId::F16 | ItemId::F32 | ItemId::F64 |
			ItemId::BINT | ItemId::DEC
		) {
			caps.allow_unitfield = true;
			caps.unitfield_type = typeid.item().value();
		};
	}
}
pub(crate) fn caps_of(target: RichTarget) -> RichCapabilities {
	let mut caps = RichCapabilities::default();
	#[cfg(feature = "rich-bitfield")]
	set_bitfield_caps(target, &mut caps);
	#[cfg(feature = "rich-unitfield")]
	set_unitfield_caps(target, &mut caps);
	caps
}

#[derive(Debug, Clone)]
pub enum Form {
	Reader(Reader),
	#[cfg(feature = "rich-bitfield")]
	BitField(BitField),
	#[cfg(feature = "rich-unitfield")]
	UnitField(UnitField),
}

pub type ReaderFn = fn(Value) -> Result<Value, String>;

#[derive(Debug, Clone)]
pub struct Reader {
	fun: ReaderFn,
}
impl Reader {
	pub fn fun(&self) -> ReaderFn {
		self.fun
	}
	pub fn call(&self, value: Value) -> Result<Value, String> {
		(self.fun)(value)
	}
}

#[cfg(feature = "rich-bitfield")]
#[derive(Debug, Clone)]
pub enum BitFieldType {
	Atomic(NonZeroU16),
	Typed(TypeId),
}

#[cfg(feature = "rich-bitfield")]
#[derive(Debug, Clone)]
pub struct BitFieldField {
	name: CompactString,
	id: FieldId,
	offset: u16,
	size: u16,
	type_: BitFieldType,
}
#[cfg(feature = "rich-bitfield")]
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

#[cfg(feature = "rich-bitfield")]
#[derive(Debug, Clone)]
pub struct BitField {
	size: u16,
	pub(crate) target: BitFieldTarget,
	top: u16,
	fields: Vec<BitFieldField>,
}

#[cfg(feature = "rich-bitfield")]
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
		if self.fields.iter().any(|field| field.name == name) {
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

#[cfg(feature = "rich-unitfield")]
#[derive(Debug, Clone)]
pub struct Unit {
	names: Vec<CompactString>,
	mult: Value,
	min: Option<Value>,
	max: Option<Value>,
}
#[cfg(feature = "rich-unitfield")]
#[derive(Debug, Clone)]
pub struct UnitNames<'a>(&'a [CompactString]);
#[cfg(feature = "rich-unitfield")]
impl UnitNames<'_> {
	pub fn len(&self) -> usize {
		self.0.len()
	}
	pub fn get(&self, index: usize) -> Option<&str> {
		self.0.get(index).map(|s| s.as_str())
	}
	pub fn iter(&self) -> UnitNamesIter<'_> {
		UnitNamesIter(self.0.iter().map(|s| s.as_str()))
	}
	pub fn contains(&self, name: &str) -> bool {
		self.iter().any(|n| n == name)
	}
}
#[derive(Debug, Clone)]
pub struct UnitNamesIter<'a>(
	core::iter::Map<
		core::slice::Iter<'a, CompactString>,
		for<'b> fn(&'b CompactString) -> &'b str,
	>,
);
impl<'a> Iterator for UnitNamesIter<'a> {
	type Item = &'a str;
	fn next(&mut self) -> Option<Self::Item> {
		self.0.next()
	}
	fn size_hint(&self) -> (usize, Option<usize>) {
		self.0.size_hint()
	}
}
impl<'a> DoubleEndedIterator for UnitNamesIter<'a> {
	fn next_back(&mut self) -> Option<Self::Item> {
		self.0.next_back()
	}
}
impl<'a> ExactSizeIterator for UnitNamesIter<'a> {
	fn len(&self) -> usize {
		self.0.len()
	}
}

#[cfg(feature = "rich-unitfield")]
impl Index<usize> for UnitNames<'_> {
	type Output = str;
	fn index(&self, index: usize) -> &Self::Output {
		&self.0[index].as_str()
	}
}

#[cfg(feature = "rich-unitfield")]
impl<'a> IntoIterator for UnitNames<'a> {
	type Item = &'a str;
	type IntoIter = UnitNamesIter<'a>;
	fn into_iter(self) -> Self::IntoIter {
		UnitNamesIter(self.0.iter().map(|s| s.as_str()))
	}
}

#[cfg(feature = "rich-unitfield")]
fn check_unit_value(value: &Value, unit_type: ItemId) -> Result<(), AssignError> {
	match unit_type {
		ItemId::U8 if value.as_u8().is_some() => Ok(()),
		ItemId::U16 if value.as_u16().is_some() => Ok(()),
		ItemId::U32 if value.as_u32().is_some() => Ok(()),
		ItemId::U64 if value.as_u64().is_some() => Ok(()),
		ItemId::I8 if value.as_i8().is_some() => Ok(()),
		ItemId::I16 if value.as_i16().is_some() => Ok(()),
		ItemId::I32 if value.as_i32().is_some() => Ok(()),
		ItemId::I64 if value.as_i64().is_some() => Ok(()),
		#[cfg(feature = "f16")]
		ItemId::F16 if value.is_f16() => Ok(()),
		ItemId::F32 if value.is_f32() => Ok(()),
		ItemId::F64 if value.is_f64() => Ok(()),
		ItemId::BINT if value.is_bint() => Ok(()),
		ItemId::DEC if value.is_dec() => Ok(()),
		_ => Err(AssignError::InvalidType),
	}
}

#[cfg(feature = "rich-unitfield")]
impl Unit {
	pub fn new<'a>(names: impl IntoIterator<Item = &'a str>, mult: Value) -> Self {
		let names = names.into_iter().map(CompactString::from).collect();
		Self { names, mult, min: None, max: None }
	}
	pub fn with_bounds<'a>(
		names: impl IntoIterator<Item = &'a str>, mult: Value, min: Option<Value>,
		max: Option<Value>,
	) -> Self {
		Self {
			names: names.into_iter().map(CompactString::from).collect(),
			mult,
			min,
			max,
		}
	}
	pub fn names(&self) -> UnitNames<'_> {
		UnitNames(&self.names)
	}
	pub fn mult(&self) -> &Value {
		&self.mult
	}
	pub fn min(&self) -> Option<&Value> {
		self.min.as_ref()
	}
	pub fn max(&self) -> Option<&Value> {
		self.max.as_ref()
	}
}

#[cfg(feature = "rich-unitfield")]
#[derive(Debug, Clone)]
pub struct UnitField {
	pub(crate) unit_type: ItemId,
	units: Vec<Unit>,
	pub(crate) allow_zero: bool,
	name_index: HashMap<CompactString, u32>,
}
#[cfg(feature = "rich-unitfield")]
impl UnitField {
	fn new(unit_type: ItemId) -> Self {
		Self {
			unit_type,
			allow_zero: true,
			units: Vec::new(),
			name_index: HashMap::default(),
		}
	}
	pub fn add(&mut self, unit: Unit) -> Result<(), AssignError> {
		check_unit_value(&unit.mult, self.unit_type)?;
		if let Some(min) = &unit.min {
			check_unit_value(min, self.unit_type)?;
		}
		if let Some(max) = &unit.max {
			check_unit_value(max, self.unit_type)?;
		}

		if unit.names.iter().any(|name| self.name_index.contains_key(name)) {
			return Err(AssignError::DuplicateName);
		}
		for name in unit.names.iter() {
			self.name_index.insert(name.clone(), self.units.len() as u32);
		}
		self.allow_zero &= unit.min().is_none_or(|min| {
			return min.as_u64() == Some(0) || min.as_f64() == Some(0f64);
		});
		self.units.push(unit);
		Ok(())
	}
	pub fn unit_by_name(&self, name: &str) -> Option<&Unit> {
		self.name_index.get(name).map(|&i| &self.units[i as usize])
	}
	pub fn unit_count(&self) -> usize {
		self.units.len()
	}
	pub fn unit_type(&self) -> TypeId {
		TypeId::new_unchecked(DeclNs::BUILT_INS, self.unit_type)
	}
	pub fn units(&self) -> &[Unit] {
		&self.units
	}
	pub fn units_iter(&self) -> core::slice::Iter<'_, Unit> {
		self.units.iter()
	}
}
