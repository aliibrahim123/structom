use core::{
	fmt::Display,
	hash::Hash,
	ops::{Deref, DerefMut},
};

use alloc_crate::{boxed::Box, vec::Vec};
use compact_str::CompactString;

use crate::{
	decl::items::FieldId,
	utils::{HashMap, Hasher},
};

macro_rules! from_impl {
	($from:ty => $to:ty as $var:ident) => {
		from_impl!($from => $to as $var, |value| value);
	};
	($from:ty => $to:ty as $var:ident, |$value:ident| $($expr:tt)*) => {
		impl From<$from> for $to {
			fn from($value: $from) -> Self {
				<$to>::$var($($expr)*)
			}
		}
	};
	($from:ty => $to:ty) => {
		$from_impl($from => $to, |value| value);
	};
	($from:ty => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl From<$from> for $to {
			fn from($value: $from) -> Self {
				$($expr)*
			}
		}
	};
}
macro_rules! try_from_impl {
	($from:ident as $var:ident => $to:ty) => {
		try_from_impl!($from as $var => $to, |value| value);
	};
	($from:ident as $var:ident => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl TryFrom<$from> for $to {
			type Error = ();
			fn try_from($value: $from) -> Result<$to, ()> {
				match self {
					$from::$var($value) => Ok($($expr)*),
					_ => Err(()),
				}
			}
		}
	};
	($from:ident => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl TryFrom<$from> for $to {
			type Error = ();
			fn try_from($value: $from) -> Result<$to, ()> {
				$($expr)*
			}
		}
	};
}
macro_rules! partial_eq_impl {
	($a:ty as $var:ident == $b:ty, |$a_v:ident, $b_v:ident| $($expr:tt)*) => {
		impl PartialEq<$b> for $a {
			fn eq(&self, $b_v: &$b) -> bool {
				match self {
					$a::$var($a_v) => $($expr)*,
					_ => false
				}
			}
		}
	};
	($a:ident == $b:ty, |$a_v:ident, $b_v:ident| $($expr:tt)*) => {
		impl PartialEq<$b> for $a {
			fn eq(&self, $b_v: &$b) -> bool {
				let $a_v = self;
				$($expr)*
			}
		}
	};
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
	#[default]
	None,
	Bool(bool),
	Uint(Uint),
	Int(Int),
	Float(Float),
	Arr(Box<[Value]>),
	Bytes(Vec<u8>),
	List(Vec<Value>),
	Str(CompactString),
	Map(Map),
	Inst(Inst),
	Dur(Dur),
	Bint(Bint),
	Dec(Dec),
	Uuid(Uuid),
	Color(Color),
	Struct(Struct),
	Var(Var),
	Any(Any),
}
impl Value {
	pub fn into_map(self) -> Option<Map> {
		match self {
			Value::Map(map) => Some(map),
			_ => None,
		}
	}
	pub fn as_list(&self) -> Option<&[Value]> {
		match self {
			Value::List(list) => Some(list),
			_ => None,
		}
	}
	pub fn as_str(&self) -> Option<&str> {
		match self {
			Value::Str(str) => Some(str),
			_ => None,
		}
	}
	pub fn as_struct_mut(&mut self) -> Option<&mut Struct> {
		match self {
			Value::Struct(struct_) => Some(struct_),
			_ => None,
		}
	}
}

impl Eq for Value {}
impl Hash for Value {
	fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
		todo!()
	}
}
impl PartialOrd for Value {
	fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
		todo!()
	}
}

#[derive(Debug, Clone, PartialEq, Default, Eq, Hash, PartialOrd)]
pub struct Key(Value);
impl Deref for Key {
	type Target = Value;
	fn deref(&self) -> &Self::Target {
		&self.0
	}
}
impl DerefMut for Key {
	fn deref_mut(&mut self) -> &mut Self::Target {
		&mut self.0
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Uint {
	U8(u8),
	U16(u16),
	U32(u32),
	U64(u64),
}
impl Uint {
	pub fn as_u8(self) -> Option<u8> {
		self.as_u64().try_into().ok()
	}
	pub fn as_u16(self) -> Option<u16> {
		self.as_u64().try_into().ok()
	}
	pub fn as_u32(self) -> Option<u32> {
		self.as_u64().try_into().ok()
	}
	pub fn as_u64(self) -> u64 {
		match self {
			Uint::U8(val) => val as u64,
			Uint::U16(val) => val as u64,
			Uint::U32(val) => val as u64,
			Uint::U64(val) => val,
		}
	}
	pub fn bytes(self) -> usize {
		match self {
			Uint::U8(_) => 1,
			Uint::U16(_) => 2,
			Uint::U32(_) => 4,
			Uint::U64(_) => 8,
		}
	}
}
impl Default for Uint {
	fn default() -> Self {
		Uint::U8(0)
	}
}
impl Display for Uint {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		self.as_u64().fmt(f)
	}
}

from_impl!(u8 => Uint as U8);
from_impl!(u16 => Uint as U16);
from_impl!(u32 => Uint as U32);
from_impl!(u64 => Uint as U64);
try_from_impl!(Uint => u8, |value| value.as_u8().ok_or(()));
try_from_impl!(Uint => u16, |value| value.as_u16().ok_or(()));
try_from_impl!(Uint => u32, |value| value.as_u32().ok_or(()));
from_impl!(Uint => u64, |value| value.as_u64());
partial_eq_impl!(Uint == u8, |a, b| a.as_u64() == *b as u64);
partial_eq_impl!(Uint == u16, |a, b| a.as_u64() == *b as u64);
partial_eq_impl!(Uint == u32, |a, b| a.as_u64() == *b as u64);
partial_eq_impl!(Uint == u64, |a, b| a.as_u64() == *b);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Int {
	I8(i8),
	I16(i16),
	I32(i32),
	I64(i64),
}
impl Int {
	pub fn as_i8(self) -> Option<i8> {
		self.as_i64().try_into().ok()
	}
	pub fn as_i16(self) -> Option<i16> {
		self.as_i64().try_into().ok()
	}
	pub fn as_i32(self) -> Option<i32> {
		self.as_i64().try_into().ok()
	}
	pub fn as_i64(self) -> i64 {
		match self {
			Int::I8(val) => val as i64,
			Int::I16(val) => val as i64,
			Int::I32(val) => val as i64,
			Int::I64(val) => val,
		}
	}
	pub fn bytes(self) -> usize {
		match self {
			Int::I8(_) => 1,
			Int::I16(_) => 2,
			Int::I32(_) => 4,
			Int::I64(_) => 8,
		}
	}
}
impl Default for Int {
	fn default() -> Self {
		Int::I8(0)
	}
}
impl Display for Int {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		self.as_i64().fmt(f)
	}
}

from_impl!(i8 => Int as I8);
from_impl!(i16 => Int as I16);
from_impl!(i32 => Int as I32);
from_impl!(i64 => Int as I64);
try_from_impl!(Int => i8, |value| value.as_i8().ok_or(()));
try_from_impl!(Int => i16, |value| value.as_i16().ok_or(()));
try_from_impl!(Int => i32, |value| value.as_i32().ok_or(()));
from_impl!(Int => i64, |value| value.as_i64());
partial_eq_impl!(Int == i8, |a, b| a.as_i64() == *b as i64);
partial_eq_impl!(Int == i16, |a, b| a.as_i64() == *b as i64);
partial_eq_impl!(Int == i32, |a, b| a.as_i64() == *b as i64);
partial_eq_impl!(Int == i64, |a, b| a.as_i64() == *b);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Float {
	#[cfg(feature = "f16")]
	F16(half::f16),
	F32(f32),
	F64(f64),
}
impl Default for Float {
	fn default() -> Self {
		Float::F32(0.)
	}
}
impl Float {
	pub fn as_f16(self) -> half::f16 {
		match self {
			#[cfg(feature = "f16")]
			Float::F16(value) => value,
			Float::F32(value) => half::f16::from_f32(value),
			Float::F64(value) => half::f16::from_f64(value),
		}
	}
	pub fn as_f32(self) -> f32 {
		match self {
			#[cfg(feature = "f16")]
			Float::F16(value) => value.into(),
			Float::F32(value) => value,
			Float::F64(value) => value as f32,
		}
	}
	pub fn as_f64(self) -> f64 {
		match self {
			#[cfg(feature = "f16")]
			Float::F16(value) => value.into(),
			Float::F32(value) => value as f64,
			Float::F64(value) => value,
		}
	}
	pub fn bytes(self) -> usize {
		match self {
			#[cfg(feature = "f16")]
			Float::F16(_) => 2,
			Float::F32(_) => 4,
			Float::F64(_) => 8,
		}
	}
}
impl Hash for Float {
	fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
		core::mem::discriminant(self).hash(state);
		match self {
			#[cfg(feature = "f16")]
			Float::F16(value) => state.write_u16(value.to_bits()),
			Float::F32(value) => state.write_u32(value.to_bits()),
			Float::F64(value) => state.write_u64(value.to_bits()),
		}
	}
}

#[cfg(feature = "f16")]
from_impl!(half::f16 => Float as F16);
from_impl!(f32 => Float as F32);
from_impl!(f64 => Float as F64);
#[cfg(feature = "f16")]
from_impl!(Float => half::f16, |value| value.as_f16());
from_impl!(Float => f32, |value| value.as_f32());
from_impl!(Float => f64, |value| value.as_f64());
#[cfg(feature = "f16")]
partial_eq_impl!(Float == half::f16, |a, b| a.as_f16() == *b);
partial_eq_impl!(Float == f32, |a, b| a.as_f32() == *b);
partial_eq_impl!(Float == f64, |a, b| a.as_f64() == *b);

/* todo
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 *
 */

#[derive(Debug, Clone, PartialEq, Default, Eq, Hash, PartialOrd)]
pub struct Struct(Vec<Value>);
impl Struct {
	pub fn get_field(&self, id: FieldId) -> Option<&Value> {
		self.0.get(id.value() as usize)
	}

	pub fn take_field(&mut self, id: FieldId) -> Option<Value> {
		self.0.get_mut(id.value() as usize).map(core::mem::take)
	}
}

#[derive(Debug, Clone, PartialEq)]
pub struct Map(Box<MapRep>);
#[cfg(not(feature = "indexmap"))]
type MapRep = HashMap<Key, Value>;
#[cfg(feature = "indexmap")]
type MapRep = indexmap::IndexMap<Key, Value, Hasher>;
impl Map {
	pub fn into_iter(self) -> impl Iterator<Item = (Key, Value)> {
		self.0.into_iter()
	}
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Inst;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Dur;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Bint;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Dec;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Uuid;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Color;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Var;
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct Any;
