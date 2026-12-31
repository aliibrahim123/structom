use core::{
	fmt::Display,
	hash::Hash,
	ops::{Deref, DerefMut},
};

use alloc_crate::{boxed::Box, vec::Vec};

#[cfg(feature = "parse")]
use crate::parse::Span;
use crate::{
	decl::{
		items::{FieldId, Fields, TypeId, VariantTag},
		rich::Metadata,
	},
	value::{Value, macro_dump::partial_eq_impl},
};

#[derive(Debug, Clone, Copy)]
pub struct UndefinedField;

#[derive(Debug, Clone, PartialEq, Default, Eq, Hash)]
pub struct Struct(Box<[Value]>);
impl Struct {
	pub fn new(field_count: usize) -> Self {
		Self(alloc_crate::vec![Value::Error; field_count].into_boxed_slice())
	}
	pub fn for_(fields: &Fields) -> Self {
		Self(
			(fields.iter())
				.map(|field| if field.is_optional() { Value::None } else { Value::Error })
				.collect(),
		)
	}
	pub fn len(&self) -> usize {
		self.0.len()
	}
	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
	pub fn has_field(&self, id: FieldId) -> bool {
		self.0.get(id.value() as usize).is_some_and(|val| !val.is_error())
	}
	pub fn field(&self, id: FieldId) -> Option<&Value> {
		self.0.get(id.value() as usize).filter(|val| !val.is_error())
	}
	pub fn field_mut(&mut self, id: FieldId) -> Option<&mut Value> {
		self.0.get_mut(id.value() as usize).filter(|val| !val.is_error())
	}
	pub fn set_field(
		&mut self, id: FieldId, value: Value,
	) -> Result<Value, UndefinedField> {
		self.0
			.get_mut(id.0 as usize)
			.map(|orig| core::mem::replace(orig, value))
			.ok_or(UndefinedField)
	}
	pub fn take_field(&mut self, id: FieldId) -> Option<Value> {
		self.field_mut(id).map(|val| core::mem::replace(val, Value::Error))
	}
	pub fn fields(&self) -> &[Value] {
		&self.0
	}
	pub fn fields_mut(&mut self) -> &mut [Value] {
		&mut self.0
	}
	pub fn into_fields(self) -> Box<[Value]> {
		self.0
	}
	pub fn iter(&self) -> core::slice::Iter<'_, Value> {
		self.0.iter()
	}
	pub fn iter_mut(&mut self) -> core::slice::IterMut<'_, Value> {
		self.0.iter_mut()
	}
	pub fn into_iter(self) -> alloc_crate::vec::IntoIter<Value> {
		self.0.into_iter()
	}
}
impl FromIterator<Value> for Struct {
	fn from_iter<I: IntoIterator<Item = Value>>(iter: I) -> Self {
		Self(iter.into_iter().collect())
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Variant {
	tag: VariantTag,
	body: Option<Box<Value>>,
}
impl Variant {
	pub fn unit(tag: VariantTag) -> Self {
		Self { tag, body: None }
	}
	pub fn tagged(tag: VariantTag, body: impl Into<Value>) -> Self {
		Self { tag, body: Some(Box::new(body.into())) }
	}
	pub fn tag(&self) -> VariantTag {
		self.tag
	}
	pub fn is_unit(&self) -> bool {
		self.body.is_none()
	}
	pub fn body(&self) -> Option<&Value> {
		self.body.as_deref()
	}
	pub fn body_mut(&mut self) -> Option<&mut Value> {
		self.body.as_deref_mut()
	}
	pub fn into_body(self) -> Option<Value> {
		self.body.map(|value| *value)
	}
	pub fn take_body(&mut self) -> Option<Value> {
		self.body_mut().map(core::mem::take)
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Annotated(Box<AnnotatedInner>);
#[derive(Debug, Clone)]
struct AnnotatedInner {
	typeid: TypeId,
	metadata: Metadata,
	#[cfg(feature = "parse")]
	span: Span,
	value: Value,
}
partial_eq_impl!(AnnotatedInner == AnnotatedInner, |a, b| a.typeid == b.typeid
	&& a.value == b.value);

impl Eq for AnnotatedInner {}
impl Hash for AnnotatedInner {
	fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
		self.typeid.hash(state);
		self.value.hash(state);
	}
}
impl Deref for Annotated {
	type Target = Value;
	fn deref(&self) -> &Self::Target {
		&self.0.value
	}
}
impl DerefMut for Annotated {
	fn deref_mut(&mut self) -> &mut Self::Target {
		&mut self.0.value
	}
}
impl Annotated {
	pub fn new(typeid: TypeId, value: impl Into<Value>) -> Self {
		Self(Box::new(AnnotatedInner {
			typeid,
			metadata: Metadata::new(),
			#[cfg(feature = "parse")]
			span: Span::EMPTY,
			value: value.into(),
		}))
	}
	pub fn wrap(value: impl Into<Value>) -> Self {
		let value = value.into();
		let typeid = value.typeid().unwrap_or(TypeId::ANY);
		Self::new(typeid, value)
	}
	pub fn with_metadata(mut self, metadata: Metadata) -> Self {
		self.0.metadata = metadata;
		self
	}
	#[cfg(feature = "parse")]
	pub fn with_span(mut self, span: Span) -> Self {
		self.0.span = span;
		self
	}
	pub fn typeid(&self) -> &TypeId {
		&self.0.typeid
	}
	pub fn metadata(&self) -> &Metadata {
		&self.0.metadata
	}
	pub fn metadata_mut(&mut self) -> &mut Metadata {
		&mut self.0.metadata
	}
	#[cfg(feature = "parse")]
	pub fn span(&self) -> Span {
		self.0.span
	}
	#[cfg(feature = "parse")]
	pub fn set_span(&mut self, span: Span) {
		self.0.span = span
	}
	pub fn value(&self) -> &Value {
		&self.0.value
	}
	pub fn value_mut(&mut self) -> &mut Value {
		&mut self.0.value
	}
	pub fn into_value(self) -> Value {
		self.0.value
	}
	pub fn take_value(&mut self) -> Value {
		self.0.typeid = TypeId::NONE;
		core::mem::take(&mut self.0.value)
	}
}
impl Display for Annotated {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		Display::fmt(&self.0.value, f)
	}
}
