use core::ops::Index;

use alloc_crate::vec::Vec;
use compact_str::CompactString;

use crate::{
	decl::{
		AssignError, DeclNs,
		body::Body,
		id::ItemId,
		items::TypeId,
		rich::{RichCapabilities, RichTarget},
	},
	utils::HashMap,
	value::Value,
};

#[derive(Debug, Clone)]
pub struct Unit {
	names: Vec<CompactString>,
	mult: Value,
	min: Option<Value>,
	max: Option<Value>,
}
#[derive(Debug, Clone)]
pub struct UnitNames<'a>(&'a [CompactString]);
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

impl Index<usize> for UnitNames<'_> {
	type Output = str;
	fn index(&self, index: usize) -> &Self::Output {
		&self.0[index].as_str()
	}
}

impl<'a> IntoIterator for UnitNames<'a> {
	type Item = &'a str;
	type IntoIter = UnitNamesIter<'a>;
	fn into_iter(self) -> Self::IntoIter {
		UnitNamesIter(self.0.iter().map(|s| s.as_str()))
	}
}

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

#[derive(Debug, Clone)]
pub struct UnitField {
	pub(crate) unit_type: ItemId,
	units: Vec<Unit>,
	pub(crate) allow_zero: bool,
}
impl UnitField {
	pub(super) fn new(unit_type: ItemId) -> Self {
		Self { unit_type, allow_zero: true, units: Vec::new() }
	}
	pub fn add(&mut self, unit: Unit) -> Result<(), AssignError> {
		check_unit_value(&unit.mult, self.unit_type)?;
		if let Some(min) = &unit.min {
			check_unit_value(min, self.unit_type)?;
		}
		if let Some(max) = &unit.max {
			check_unit_value(max, self.unit_type)?;
		}

		if unit.names.iter().any(|name| self.unit_by_name(name).is_some()) {
			return Err(AssignError::DuplicateName);
		}
		self.allow_zero &= unit.min().is_none_or(|min| {
			return min.as_u64() == Some(0) || min.as_f64() == Some(0f64);
		});
		self.units.push(unit);
		Ok(())
	}
	pub fn unit_by_name(&self, name: &str) -> Option<&Unit> {
		self.units.iter().find(|unit| unit.names.iter().any(|n| n == name))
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

pub(super) fn set_unitfield_caps(target: RichTarget, caps: &mut RichCapabilities) {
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
