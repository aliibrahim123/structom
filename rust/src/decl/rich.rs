use alloc_crate::{boxed::Box, string::String};
use compact_str::CompactString;
use thin_vec::ThinVec;

use crate::{
	decl::{
		AssignError,
		body::Body,
		id::{ItemId, check_ident},
		union::Union,
	},
	value::Value,
};

#[cfg(feature = "rich-bitfield")]
mod bitfield;
#[cfg(feature = "rich-unitfield")]
mod unitfield;

#[cfg(feature = "rich-bitfield")]
pub use bitfield::{BitField, BitFieldField, BitFieldType};
#[cfg(feature = "rich-unitfield")]
pub use unitfield::{Unit, UnitField, UnitNames, UnitNamesIter};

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
	pub fn merge(&mut self, other: Metadata) {
		self.0.extend(other.0);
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
	U8,
	U16,
	U32,
	U64,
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
		if !bitfield.fields().is_empty()
			&& self.caps.bitfield_target == BitFieldTarget::Union
		{
			return Err((bitfield, NotationError::Invalid));
		}
		if match self.caps.bitfield_target {
			BitFieldTarget::Union => bitfield.size < self.caps.bitfield_size,
			_ => bitfield.size > self.caps.bitfield_size,
		} {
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

pub(crate) fn caps_of(target: RichTarget) -> RichCapabilities {
	let mut caps = RichCapabilities::default();
	#[cfg(feature = "rich-bitfield")]
	bitfield::set_bitfield_caps(target, &mut caps);
	#[cfg(feature = "rich-unitfield")]
	unitfield::set_unitfield_caps(target, &mut caps);
	caps
}

#[derive(Debug, Clone)]
#[non_exhaustive]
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
