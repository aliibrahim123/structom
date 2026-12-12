use core::{assert_matches, ops::Deref};

use crate::{
	decl::{
		body::{Body, Field, FieldType, Fields},
		id::{FieldId, VariantTag},
		item::{Item, ItemKind},
		items::{TypeId, Union, Variant},
		rich::{Metadata, RichNotation},
	},
	value::Value,
};

#[derive(Debug)]
pub struct SoftMut<'a, T>(pub(crate) &'a mut T);
impl<T> SoftMut<'_, T> {
	pub fn reborrow(&mut self) -> SoftMut<'_, T> {
		SoftMut(&mut *self.0)
	}
}
impl<'src, T> Deref for SoftMut<'src, T> {
	type Target = T;
	fn deref(&self) -> &Self::Target {
		&self.0
	}
}

impl<'a> SoftMut<'a, Item> {
	pub fn set_default_value(&mut self, value: Value) {
		self.0.default_value = Some(value);
	}
	pub fn default_value_mut(self) -> &'a mut Option<Value> {
		&mut self.0.default_value
	}
	pub fn as_struct(self) -> Option<SoftMut<'a, Body>> {
		match &mut self.0.kind {
			ItemKind::Struct(body) => Some(SoftMut(body)),
			_ => None,
		}
	}
	pub fn as_union(self) -> Option<SoftMut<'a, Union>> {
		match &mut self.0.kind {
			ItemKind::Union(union) => Some(SoftMut(union)),
			_ => None,
		}
	}
	pub fn rich_notation_mut(self) -> &'a mut RichNotation {
		&mut self.0.rich_notation
	}
	pub fn metadata_mut(self) -> &'a mut Metadata {
		&mut self.0.metadata
	}
}

impl<'a> SoftMut<'a, Union> {
	pub fn variant_mut(self, tag: VariantTag) -> Option<SoftMut<'a, Variant>> {
		self.0.variants.get_by_id_mut(tag.0).map(SoftMut)
	}
}

impl<'a> SoftMut<'a, Variant> {
	pub fn body(self) -> Option<SoftMut<'a, Body>> {
		self.0.body.as_mut().map(SoftMut)
	}
	pub fn rich_notation_mut(self) -> &'a mut RichNotation {
		&mut self.0.rich_notation
	}
	pub fn metadata_mut(self) -> &'a mut Metadata {
		&mut self.0.metadata
	}
}

impl<'a> SoftMut<'a, Body> {
	pub fn as_fields(self) -> Option<SoftMut<'a, Fields>> {
		match self.0 {
			Body::Fields(fields) => Some(SoftMut(fields)),
			_ => None,
		}
	}
	pub fn as_tagged(self) -> Option<SoftMut<'a, TypeId>> {
		match self.0 {
			Body::Tagged(fields) => Some(SoftMut(fields)),
			_ => None,
		}
	}
}

impl<'a> SoftMut<'a, Fields> {
	pub fn field_mut(self, id: FieldId) -> Option<SoftMut<'a, Field>> {
		self.0.fields.get_by_id_mut(id.0 as u32).map(SoftMut)
	}
}

impl<'a> SoftMut<'a, Field> {
	pub fn typeid_mut(self) -> SoftMut<'a, TypeId> {
		SoftMut(&mut self.0.typeid)
	}
	pub fn set_default_value(&mut self, value: Value) {
		assert_matches!(self.0.type_, FieldType::Optional { .. });
		self.0.type_ = FieldType::Optional { default_value: Some(value) };
	}
	pub fn default_value_mut(self) -> Option<&'a mut Value> {
		match &mut self.0.type_ {
			FieldType::Optional { default_value } => default_value.as_mut(),
			_ => None,
		}
	}
	pub fn metadata_mut(self) -> &'a mut Metadata {
		&mut self.0.metadata
	}
}

impl<'a> SoftMut<'a, TypeId> {
	pub fn param_mut(self, ind: usize) -> Option<SoftMut<'a, TypeId>> {
		self.0.params.get_mut(ind).map(SoftMut)
	}
	pub fn metadata_mut(self) -> &'a mut Metadata {
		&mut self.0.metadata
	}
}
