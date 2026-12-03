use core::{
	fmt::{Debug, Display},
	hash::{BuildHasher, Hash},
	ops::{Deref, DerefMut, Index, IndexMut},
};

use alloc_crate::{borrow::Cow, boxed::Box, prelude::v1::vec, string::String, vec::Vec};
use compact_str::CompactString;

use crate::{
	decl::{
		items::{FieldId, TypeId, VariantTag},
		rich::Metadata,
	},
	utils::Hasher,
};

macro_rules! from_impl {
	($(@[$($arg:tt)*])? $from:ty => $to:ty as $var:ident $(where { $($where:tt)* })?) => {
		from_impl!($(@[$($arg)*])? $from => $to as $var $(where { $($where)* })?, |value| value);
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty as $var:ident $(where { $($where:tt)* })?,
		|$value:ident| $($expr:tt)*
	) => {
		impl$(<$($arg)*>)? From<$from> for $to $(where $($where)*)? {
			fn from($value: $from) -> Self {
				<$to>::$var($($expr)*)
			}
		}
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty $(where { $($where:tt)* })?) => {
		from_impl!($(@[$($arg)*])? $from => $to, |value| value);
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty $(where { $($where:tt)* })?,
		|$value:ident| $($expr:tt)*
	) => {
		impl$(<$($arg)*>)? From<$from> for $to $(where $($where)*)? {
			fn from($value: $from) -> Self {
				$($expr)*
			}
		}
	};
}
macro_rules! try_from_impl {
	($(@[$($arg:tt)*])? $from:ident as $var:ident => $to:ty) => {
		try_from_impl!($(@[$($arg)*])? $from as $var => $to, |value| value);
	};
	($(@[$($arg:tt)*])? $from:ident as $var:ident => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl$(<$($arg)*>)? TryFrom<$from> for $to {
			type Error = ();
			fn try_from($value: $from) -> Result<$to, ()> {
				match $value {
					$from::$var($value) => Ok($($expr)*),
					_ => Err(()),
				}
			}
		}
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl$(<$($arg)*>)? TryFrom<$from> for $to {
			type Error = ();
			fn try_from($value: $from) -> Result<$to, ()> {
				$($expr)*
			}
		}
	};
}
macro_rules! partial_eq_impl {
	($a:ident as $var:ident == $b:ty, |$a_v:ident, $b_v:ident| $($expr:tt)*) => {
		impl PartialEq<$b> for $a {
			fn eq(&self, $b_v: &$b) -> bool {
				match self {
					$a::$var($a_v) => $($expr)*,
					_ => false
				}
			}
		}
	};
	($a:ident as $var:ident == $b:ty) => {
		partial_eq_impl!($a as $var == $b, |a, b| a == b);
	};
	(
		$(@[$($arg:tt)*])? $a:ident == $b:ty $(where { $($where:tt)* })?,
		|$a_v:ident, $b_v:ident| $($expr:tt)*
	) => {
		impl$(<$($arg)*>)? PartialEq<$b> for $a $(where $($where)*)? {
			fn eq(&self, $b_v: &$b) -> bool {
				let $a_v = self;
				$($expr)*
			}
		}
	};
}

#[derive(Debug, Clone, PartialEq, Hash, Eq, Default)]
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
	Dec(Box<Dec>),
	Uuid(Uuid),
	Color(Color),

	Struct(Struct),
	Variant(Variant),
	Any(Any),
}
impl Value {
	pub fn bytes(bytes: impl IntoIterator<Item = u8>) -> Self {
		Self::Bytes(bytes.into_iter().collect())
	}
	pub fn list<T: Into<Value>>(list: impl IntoIterator<Item = T>) -> Self {
		Self::List(list.into_iter().map(T::into).collect())
	}
	pub fn arr<T: Into<Value>>(arr: impl IntoIterator<Item = T>) -> Self {
		Self::Arr(arr.into_iter().map(T::into).collect())
	}
	pub fn map<K: Into<Value>, V: Into<Value>>(
		iter: impl IntoIterator<Item = (K, V)>,
	) -> Self {
		Self::Map(iter.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
	}
	pub fn take(&mut self) -> Self {
		core::mem::take(self)
	}
	pub fn typeid(&self) -> Option<TypeId> {
		Some(match self {
			Self::None => TypeId::NONE,
			Self::Bool(_) => TypeId::BOOL,
			Self::Uint(uint) => match uint {
				Uint::U8(_) => TypeId::U8,
				Uint::U16(_) => TypeId::U16,
				Uint::U32(_) => TypeId::U32,
				Uint::U64(_) => TypeId::U64,
			},
			Self::Int(int) => match int {
				Int::I8(_) => TypeId::I8,
				Int::I16(_) => TypeId::I16,
				Int::I32(_) => TypeId::I32,
				Int::I64(_) => TypeId::I64,
			},
			Self::Float(float) => match float {
				#[cfg(feature = "f16")]
				Float::F16(_) => TypeId::F16,
				Float::F32(_) => TypeId::F32,
				Float::F64(_) => TypeId::F64,
			},

			Self::Arr(arr) => {
				let len = u16::try_from(arr.len()).ok()?;
				TypeId::arr(common_typeid(arr.iter()), len)
			}
			Self::Bytes(_) => TypeId::list(TypeId::U8),
			Self::List(list) => TypeId::list(common_typeid(list.iter())),
			Self::Str(_) => TypeId::STR,
			Self::Map(map) => {
				TypeId::map(common_typeid(map.keys()), common_typeid(map.values()))
			}

			Self::Inst(_) => TypeId::INST,
			Self::Dur(_) => TypeId::DUR,
			Self::Bint(_) => TypeId::BINT,
			Self::Dec(_) => TypeId::DEC,
			Self::Uuid(_) => TypeId::UUID,
			Self::Color(_) => TypeId::COLOR,

			Self::Struct(_) | Self::Variant(_) => return None,
			Self::Any(_) => TypeId::ANY,
		})
	}
	pub fn unwrap(self) -> Self {
		match self {
			Value::Any(any) => any.into_value(),
			_ => self,
		}
	}
	pub fn unwrap_ref(&self) -> &Self {
		match self {
			Value::Any(any) => any.value(),
			_ => self,
		}
	}
	pub fn unwrap_mut(&mut self) -> &mut Self {
		match self {
			Value::Any(any) => any.value_mut(),
			_ => self,
		}
	}
	pub fn into_type<T: TryFrom<Value>>(self) -> Option<T> {
		self.try_into().ok()
	}
	pub fn into_option<T: TryFrom<Value>>(self) -> Option<Option<T>> {
		if self == Value::None { Some(None) } else { T::try_from(self).ok().map(Some) }
	}
}
fn common_typeid<'a>(mut iter: impl Iterator<Item = &'a Value>) -> TypeId {
	let Some(first) = iter.next().and_then(Value::typeid) else { return TypeId::ANY };
	if iter.all(|val| val.typeid().as_ref() == Some(&first)) {
		first
	} else {
		TypeId::ANY
	}
}
macro_rules! value_is {
	[$($(#[$($attr:tt)*])? $name:ident($var:ident $($rest:tt)*)),* $(,)?] => {
		impl Value {
			$($(#[$($attr)*])? pub fn $name(&self) -> bool {
				matches!(self, Value::$var $($rest)*)
			})*
		}
	};
}
value_is![
	is_none(None),
	is_uint(Uint(_)),
	is_int(Uint(_)),
	is_float(Uint(_)),

	is_u8(Uint(uint) if uint.is_u8()),
	is_u16(Uint(uint) if uint.is_u16()),
	is_u32(Uint(uint) if uint.is_u32()),
	is_u64(Uint(uint) if uint.is_u64()),
	is_i8(Int(int) if int.is_i8()),
	is_i16(Int(int) if int.is_i16()),
	is_i32(Int(int) if int.is_i32()),
	is_i64(Int(int) if int.is_i64()),
	#[cfg(feature = "f16")]
	is_f16(Float(float) if float.is_f16()),
	is_f32(Float(float) if float.is_f32()),
	is_f64(Float(float) if float.is_f64()),

	is_str(Str(_)),
	is_list(List(_)),
	is_arr(Arr(_)),
	is_bytes(Bytes(_)),
	is_map(Map(_)),

	is_inst(Inst(_)),
	is_dur(Dur(_)),
	is_bint(Bint(_)),
	is_dec(Dec(_)),
	is_uuid(Uuid(_)),
	is_color(Color(_)),

	is_struct(Struct(_)),
	is_variant(Variant(_)),
	is_any(Any(_)),
];
macro_rules! value_as {
	(@one $v:ident, $(#[$($attr:tt)*])? $name:ident($(&$m:tt)? $($var:ident)|+ => $to:ty)) => {
		value_as!(@one $v, $name($(&$m)? $($var)|+ => $to, $v));
	};
	(@one $v:ident, $(#[$($attr:tt)*])? $name:ident($(&$m:tt)? $($var:ident)|+ => $to:ty, $into:expr)) => {
		$(#[$($attr)*])? pub fn $name(&$($m)? self) -> Option<$to> {
			match self {
				$(Self::$var($v) => Some($into),)+
				_ => None,
			}
		}
	};
	($v:ident, [$($(#[$($attr:tt)*])? $name:ident($($args:tt)*)),* $(,)?]) => {
		impl Value {
			$(value_as!(@one $v, $(#[$($attr)*])? $name($($args)*));)*
		}
	};
}
macro_rules! value_as_int {
	[$($name:ident ($ty:ty)),* $(,)?] => {
		impl Value {
			$(pub fn $name(&self) -> Option<$ty> {
				match self {
					Self::Uint(value) => value.as_u64().try_into().ok(),
					Self::Int(value) => value.as_i64().try_into().ok(),
					_ => None,
				}
			})*
		}
	};
}
value_as_int![
	as_u8(u8),
	as_u16(u16),
	as_u32(u32),
	as_u64(u64),
	as_i8(i8),
	as_i16(i16),
	as_i32(i32),
	as_i64(i64),
];
value_as!(value, [
	as_bool(Bool => bool, *value),
	as_uint(Uint => Uint, *value),
	as_int(Int => Int, *value),
	as_float(Float => Float, *value),

	#[cfg(feature = "f16")]
	as_f16(Float => half::f16, value.as_f16()),
	as_f32(Float => f32, value.as_f32()),
	as_f64(Float => f64, value.as_f64()),

	as_slice(List | Arr => &[Value]),
	as_slice_mut(&mut List | Arr => &mut [Value]),
	as_list_mut(&mut List => &mut Vec<Value>),
	as_bytes(Bytes => &[u8]),
	as_bytes_mut(&mut Bytes => &mut [u8]),
	as_str(Str => &str),
	as_compact_str(Str => &CompactString),
	as_str_mut(&mut Str => &mut CompactString),
	as_map(Map => &Map),
	as_map_mut(&mut Map => &mut Map),

	as_inst(Inst => Inst, *value),
	as_dur(Dur => Dur, *value),
	as_bint(Bint => &Bint),
	as_dec(Dec => &Dec),
	as_uuid(Uuid => Uuid, *value),
	as_color(Color => Color, *value),

	as_struct(Struct => &Struct),
	as_struct_mut(&mut Struct => &mut Struct),
	as_variant(Variant => &Variant),
	as_variant_mut(&mut Variant => &mut Variant),
	as_any(Any => &Any),
	as_any_mut(&mut Any => &mut Any),
]);

macro_rules! value_into {
	($v:ident, [$($name:ident($var:ident => $to:ty $(, $into:expr)?)),* $(,)?]) => {
		impl Value {
			$(pub fn $name(self) -> Option<$to> {
				match self {
					Self::$var($v) => Some(value_into!(@expr $v $(, $into)?)),
					_ => None,
				}
			})*
		}
	};
	(@expr $v:ident) => { $v };
	(@expr $v:ident, $into:expr) => { $into };
}

value_into!(value, [
	into_arr(Arr => Box<[Value]>),
	into_bytes(Bytes => Vec<u8>),
	into_list(List => Vec<Value>),
	into_str(Str => CompactString),
	into_string(Str => String, value.into()),
	into_map(Map => Map),
	into_bint(Bint => Bint),
	into_dec(Dec => Dec, *value),
	into_struct(Struct => Struct),
	into_variant(Variant => Variant),
	into_any(Any => Any),
]);

from_impl!(bool => Value as Bool);
from_impl!(Uint => Value as Uint);
from_impl!(Int => Value as Int);
from_impl!(Float => Value as Float);

try_from_impl!(Value as Bool => bool);
try_from_impl!(Value as Uint => Uint);
try_from_impl!(Value as Int => Int);
try_from_impl!(Value as Float => Float);

from_impl!(u8 => Value as Uint, |value| Uint::U8(value));
from_impl!(u16 => Value as Uint, |value| Uint::U16(value));
from_impl!(u32 => Value as Uint, |value| Uint::U32(value));
from_impl!(u64 => Value as Uint, |value| Uint::U64(value));
from_impl!(i8 => Value as Int, |value| Int::I8(value));
from_impl!(i16 => Value as Int, |value| Int::I16(value));
from_impl!(i32 => Value as Int, |value| Int::I32(value));
from_impl!(i64 => Value as Int, |value| Int::I64(value));
#[cfg(feature = "f16")]
from_impl!(half::f16 => Value as Float, |value| Float::f16(value));
from_impl!(f32 => Value as Float, |value| Float::f32(value));
from_impl!(f64 => Value as Float, |value| Float::f64(value));

try_from_impl!(Value as Uint => u8, |value| value.as_u8().ok_or(())?);
try_from_impl!(Value as Uint => u16, |value| value.as_u16().ok_or(())?);
try_from_impl!(Value as Uint => u32, |value| value.as_u32().ok_or(())?);
try_from_impl!(Value as Uint => u64, |value| value.as_u64());
try_from_impl!(Value as Int => i8, |value| value.as_i8().ok_or(())?);
try_from_impl!(Value as Int => i16, |value| value.as_i16().ok_or(())?);
try_from_impl!(Value as Int => i32, |value| value.as_i32().ok_or(())?);
try_from_impl!(Value as Int => i64, |value| value.as_i64());
#[cfg(feature = "f16")]
try_from_impl!(Value as Float => half::f16, |value| value.as_f16());
try_from_impl!(Value as Float => f32, |value| value.as_f32());
try_from_impl!(Value as Float => f64, |value| value.as_f64());

from_impl!(
	@[T: Into<Value>] Vec<T> => Value as List,
	|value| value.into_iter().map(T::into).collect()
);
from_impl!(
	@[T: Into<Value>, const N: usize] [T; N] => Value as Arr,
	|value| value.into_iter().map(T::into).collect()
);
from_impl!(
	@[T] Box<[T]> => Value as Arr where { Value: From<T> },
	|value| value.into_vec().into_iter().map(Value::from).collect()
);
from_impl!(&str => Value as Str, |value| value.into());
from_impl!(String => Value as Str, |value| value.into());
from_impl!(Box<str> => Value as Str, |value| value.into());
from_impl!(Cow<'_, str> => Value as Str, |value| value.into());
from_impl!(CompactString => Value as Str);

impl<T: TryFrom<Value>> TryFrom<Value> for Vec<T> {
	type Error = ();
	fn try_from(value: Value) -> Result<Self, Self::Error> {
		match value {
			Value::Arr(arr) => {
				arr.into_iter().map(T::try_from).collect::<Result<_, _>>().map_err(|_| ())
			}
			Value::List(l) => {
				l.into_iter().map(T::try_from).collect::<Result<_, _>>().map_err(|_| ())
			}
			_ => Err(()),
		}
	}
}
impl<T: TryFrom<Value>, const N: usize> TryFrom<Value> for [T; N] {
	type Error = ();
	fn try_from(value: Value) -> Result<Self, ()> {
		let v: Vec<T> = value.try_into()?;
		v.try_into().map_err(|_| ())
	}
}
try_from_impl!(Value as Str => String, |value| value.into());
try_from_impl!(Value as Str => Box<str>, |value| value.into());
try_from_impl!(Value as Str => CompactString, |value| value.into());

from_impl!(Inst => Value as Inst);
from_impl!(Dur => Value as Dur);
from_impl!(Uuid => Value as Uuid);
from_impl!(Color => Value as Color);
from_impl!(Bint => Value as Bint);
from_impl!(Dec => Value as Dec, |value| Box::new(value));

try_from_impl!(Value as Inst => Inst);
try_from_impl!(Value as Dur => Dur);
try_from_impl!(Value as Uuid => Uuid);
try_from_impl!(Value as Color => Color);
try_from_impl!(Value as Bint => Bint);
try_from_impl!(Value as Dec => Dec, |value| *value);

from_impl!(Map => Value as Map);
from_impl!(Struct => Value as Struct);
from_impl!(Variant => Value as Variant);
from_impl!(Any => Value as Any);

try_from_impl!(Value as Map => Map);
try_from_impl!(Value as Struct => Struct);
try_from_impl!(Value as Variant => Variant);
try_from_impl!(Value as Any => Any);

from_impl!(
	@[T] Option<T> => Value where { Value: From<T> },
	|value| value.map_or(Value::None, Value::from)
);

from_impl!(() => Value, |_value| Value::None);
from_impl!(Box<Value> => Value, |value| *value);

impl PartialEq<()> for Value {
	fn eq(&self, _other: &()) -> bool {
		matches!(self, Self::None)
	}
}

partial_eq_impl!(Value as Bool == bool);
partial_eq_impl!(Value as Uint == Uint);
partial_eq_impl!(Value as Int == Int);
partial_eq_impl!(Value as Float == Float);

partial_eq_impl!(Value == u8, |a, b| a.as_u8() == Some(*b));
partial_eq_impl!(Value == u16, |a, b| a.as_u16() == Some(*b));
partial_eq_impl!(Value == u32, |a, b| a.as_u32() == Some(*b));
partial_eq_impl!(Value == u64, |a, b| a.as_u64() == Some(*b));
partial_eq_impl!(Value == i8, |a, b| a.as_i8() == Some(*b));
partial_eq_impl!(Value == i16, |a, b| a.as_i16() == Some(*b));
partial_eq_impl!(Value == i32, |a, b| a.as_i32() == Some(*b));
partial_eq_impl!(Value == i64, |a, b| a.as_i64() == Some(*b));

#[cfg(feature = "f16")]
partial_eq_impl!(Value as Float == half::f16);
partial_eq_impl!(Value as Float == f32);
partial_eq_impl!(Value as Float == f64);

partial_eq_impl!(Value as Str == str);
partial_eq_impl!(Value as Str == &str);
partial_eq_impl!(Value as Str == String);
partial_eq_impl!(Value as Str == Box<str>);
partial_eq_impl!(Value as Str == Cow<'_, str>);
partial_eq_impl!(Value as Str == CompactString);

impl<T> PartialEq<[T]> for Value
where
	Value: PartialEq<T>,
{
	fn eq(&self, other: &[T]) -> bool {
		match self {
			Self::Arr(arr) => {
				arr.len() == other.len() && arr.iter().zip(other).all(|(a, b)| a == b)
			}
			Self::List(list) => {
				list.len() == other.len() && list.iter().zip(other).all(|(a, b)| a == b)
			}
			Self::Bytes(bytes) => {
				bytes.len() == other.len()
					&& bytes.iter().zip(other).all(|(a, b)| Self::from(*a) == *b)
			}
			_ => false,
		}
	}
}

partial_eq_impl!(@[T] Value == Vec<T> where { Value: PartialEq<T> }, |a, b| a == b.as_slice());
partial_eq_impl!(@[T] Value == Box<[T]> where { Value: PartialEq<T> }, |a, b| a == &b[..]);
partial_eq_impl!(
	@[T, const N: usize] Value == [T; N] where { Value: PartialEq<T> },
	|a, b| a == &b[..]
);

partial_eq_impl!(Value as Map == Map);
partial_eq_impl!(Value as Inst == Inst);
partial_eq_impl!(Value as Dur == Dur);
partial_eq_impl!(Value as Bint == Bint);
partial_eq_impl!(Value as Dec == Dec, |a, b| **a == *b);
partial_eq_impl!(Value as Uuid == Uuid);
partial_eq_impl!(Value as Color == Color);

partial_eq_impl!(Value as Struct == Struct);
partial_eq_impl!(Value as Variant == Variant);
partial_eq_impl!(Value as Any == Any);

partial_eq_impl!(@[T] Value == Option<T> where { Value: PartialEq<T> }, |a, b| {
	match b {
		None => matches!(a, Self::None),
		Some(val) => a == val,
	}
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Uint {
	U8(u8),
	U16(u16),
	U32(u32),
	U64(u64),
}
impl Uint {
	pub fn is_u8(self) -> bool {
		matches!(self, Uint::U8(_))
	}
	pub fn is_u16(self) -> bool {
		matches!(self, Uint::U16(_))
	}
	pub fn is_u32(self) -> bool {
		matches!(self, Uint::U32(_))
	}
	pub fn is_u64(self) -> bool {
		matches!(self, Uint::U64(_))
	}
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
		Uint::U64(0)
	}
}
impl Display for Uint {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		Display::fmt(&self.as_u64(), f)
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
partial_eq_impl!(Uint == usize, |a, b| a.as_u64() == *b as u64);
partial_eq_impl!(Uint == i8, |a, b| *b >= 0 && a.as_u64() == *b as u64);
partial_eq_impl!(Uint == i16, |a, b| *b >= 0 && a.as_u64() == *b as u64);
partial_eq_impl!(Uint == i32, |a, b| *b >= 0 && a.as_u64() == *b as u64);
partial_eq_impl!(Uint == i64, |a, b| *b >= 0 && a.as_u64() == *b as u64);
partial_eq_impl!(Uint == isize, |a, b| *b >= 0 && a.as_u64() == *b as u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Int {
	I8(i8),
	I16(i16),
	I32(i32),
	I64(i64),
}
impl Int {
	pub fn is_i8(self) -> bool {
		matches!(self, Int::I8(_))
	}
	pub fn is_i16(self) -> bool {
		matches!(self, Int::I16(_))
	}
	pub fn is_i32(self) -> bool {
		matches!(self, Int::I32(_))
	}
	pub fn is_i64(self) -> bool {
		matches!(self, Int::I64(_))
	}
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
		Int::I64(0)
	}
}
impl Display for Int {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		Display::fmt(&self.as_i64(), f)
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
partial_eq_impl!(Int == isize, |a, b| a.as_i64() == *b as i64);
partial_eq_impl!(Int == u8, |a, b| {
	let v = a.as_i64();
	v >= 0 && v as u64 == *b as u64
});
partial_eq_impl!(Int == u16, |a, b| {
	let v = a.as_i64();
	v >= 0 && v as u64 == *b as u64
});
partial_eq_impl!(Int == u32, |a, b| {
	let v = a.as_i64();
	v >= 0 && v as u64 == *b as u64
});
partial_eq_impl!(Int == u64, |a, b| {
	let v = a.as_i64();
	v >= 0 && v as u64 == *b
});
partial_eq_impl!(Int == usize, |a, b| {
	let v = a.as_i64();
	v >= 0 && v as u64 == *b as u64
});

#[derive(Debug, Clone, Copy)]
pub enum Float {
	#[cfg(feature = "f16")]
	F16(half::f16),
	F32(f32),
	F64(f64),
}
impl Default for Float {
	fn default() -> Self {
		Float::F64(0.)
	}
}
impl Float {
	#[cfg(feature = "f16")]
	pub const F16_NAN_VALUE: half::f16 = half::f16::from_bits(0x7e00);
	pub const F32_NAN_VALUE: f32 = f32::from_bits(0x7fc0_0000);
	pub const F64_NAN_VALUE: f64 = f64::from_bits(0x7ff8_0000_0000_0000);
	#[cfg(feature = "f16")]
	pub const F16_NAN: Float = Float::F16(Float::F16_NAN_VALUE);
	pub const F32_NAN: Float = Float::F32(Float::F32_NAN_VALUE);
	pub const F64_NAN: Float = Float::F64(Float::F64_NAN_VALUE);
	#[cfg(feature = "f16")]
	pub fn f16(value: half::f16) -> Self {
		Float::F16(if value.is_nan() { Float::F16_NAN_VALUE } else { value })
	}
	pub fn f32(value: f32) -> Self {
		Float::F32(if value.is_nan() { Float::F32_NAN_VALUE } else { value })
	}
	pub fn f64(value: f64) -> Self {
		Float::F64(if value.is_nan() { Float::F64_NAN_VALUE } else { value })
	}

	#[cfg(feature = "f16")]
	pub fn is_f16(self) -> bool {
		matches!(self, Float::F16(_))
	}
	pub fn is_f32(self) -> bool {
		matches!(self, Float::F32(_))
	}
	pub fn is_f64(self) -> bool {
		matches!(self, Float::F64(_))
	}
	#[cfg(feature = "f16")]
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
impl PartialEq for Float {
	fn eq(&self, other: &Self) -> bool {
		match (self, other) {
			#[cfg(feature = "f16")]
			(Float::F16(a), Float::F16(b)) => a.to_bits() == b.to_bits(),
			(Float::F32(a), Float::F32(b)) => a.to_bits() == b.to_bits(),
			(Float::F64(a), Float::F64(b)) => a.to_bits() == b.to_bits(),
			_ => false,
		}
	}
}
impl Eq for Float {}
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
impl Display for Float {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		Display::fmt(&self.as_f64(), f)
	}
}

#[cfg(feature = "f16")]
from_impl!(half::f16 => Float, |value| Float::f16(value));
from_impl!(f32 => Float, |value| Float::f32(value));
from_impl!(f64 => Float, |value| Float::f64(value));
#[cfg(feature = "f16")]
from_impl!(Float => half::f16, |value| value.as_f16());
from_impl!(Float => f32, |value| value.as_f32());
from_impl!(Float => f64, |value| value.as_f64());
#[cfg(feature = "f16")]
partial_eq_impl!(Float == half::f16, |a, b| a.as_f64() == f64::from(*b));
partial_eq_impl!(Float == f32, |a, b| a.as_f64() == *b as f64);
partial_eq_impl!(Float == f64, |a, b| a.as_f64() == *b);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Map(Box<MapRep>);
#[cfg(not(feature = "indexmap"))]
type MapRep = HashMap<Value, Value>;
#[cfg(feature = "indexmap")]
type MapRep = indexmap::IndexMap<Value, Value, Hasher>;
impl Map {
	pub fn new() -> Self {
		Self(Box::new(MapRep::default()))
	}
	pub fn with_capacity(capacity: usize) -> Self {
		Self(Box::new(MapRep::with_capacity_and_hasher(capacity, Hasher::default())))
	}
	pub fn len(&self) -> usize {
		self.0.len()
	}
	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
	pub fn get(&self, key: &Value) -> Option<&Value> {
		self.0.get(key)
	}
	pub fn get_mut(&mut self, key: &Value) -> Option<&mut Value> {
		self.0.get_mut(key)
	}
	pub fn contains_key(&self, key: &Value) -> bool {
		self.0.contains_key(key)
	}
	pub fn insert(&mut self, key: Value, value: Value) -> Option<Value> {
		self.0.insert(key, value)
	}
	pub fn remove(&mut self, key: &Value) -> Option<Value> {
		#[cfg(not(feature = "indexmap"))]
		return self.0.remove(key);
		#[cfg(feature = "indexmap")]
		return self.0.swap_remove(key);
	}
	#[cfg(feature = "indexmap")]
	pub fn remove_preserve_order(&mut self, key: &Value) -> Option<Value> {
		self.0.shift_remove(key)
	}
	pub fn clear(&mut self) {
		self.0.clear()
	}
	pub fn keys(&self) -> MapKeys<'_> {
		MapKeys(self.0.keys())
	}
	pub fn values(&self) -> MapValues<'_> {
		MapValues(self.0.values())
	}
	pub fn values_mut(&mut self) -> MapValuesMut<'_> {
		MapValuesMut(self.0.values_mut())
	}
	pub fn iter(&self) -> MapIter<'_> {
		MapIter(self.0.iter())
	}
	pub fn iter_mut(&mut self) -> MapIterMut<'_> {
		MapIterMut(self.0.iter_mut())
	}
	pub fn into_iter(self) -> MapIntoIter {
		MapIntoIter(self.0.into_iter())
	}
}
impl Index<&Value> for Map {
	type Output = Value;
	fn index(&self, index: &Value) -> &Self::Output {
		self.0.index(index)
	}
}
impl IndexMut<&Value> for Map {
	fn index_mut(&mut self, index: &Value) -> &mut Self::Output {
		self.0.index_mut(index)
	}
}
impl Hash for Map {
	fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
		#[cfg(all(feature = "hardened", feature = "std"))]
		let build = {
			static S: alloc_crate::sync::OnceLock<
				foldhash::quality::SeedableRandomState,
			> = alloc_crate::sync::OnceLock::new();
			S.get_or_init(foldhash::quality::SeedableRandomState::random)
		};
		#[cfg(not(all(feature = "hardened", feature = "std")))]
		let build = foldhash::quality::FixedState::with_seed(0);

		let mut combined: u64 = 0;
		for (key, value) in self.iter() {
			combined = combined.wrapping_add(build.hash_one((key, value)));
		}
		state.write_usize(self.len());
		state.write_u64(combined);
	}
}
macro_rules! map_iters {
	 [$($name:ident $(<$life:lifetime>)? ($iter:ident, $item:ty)),*] => {
		$(#[cfg(not(feature = "indexmap"))]
		#[derive(Debug)]
		pub struct $name$(<$life>)?(hashbrown::hash_map::$iter<$($life,)? Value, Value>);
		#[cfg(feature = "indexmap")]
		#[derive(Debug)]
		pub struct $name$(<$life>)?(indexmap::map::$iter<$($life,)? Value, Value>);
		impl$(<$life>)? Iterator for $name $(<$life>)? {
			type Item = $item;
			fn next(&mut self) -> Option<Self::Item> {
				self.0.next()
			}
			fn size_hint(&self) -> (usize, Option<usize>) {
				self.0.size_hint()
			}
		}
		impl$(<$life>)? ExactSizeIterator for $name $(<$life>)? {
			fn len(&self) -> usize {
				self.0.len()
			}
		})*
	}
}
map_iters![
	MapKeys<'a>(Keys, &'a Value),
	MapValues<'a>(Values, &'a Value),
	MapValuesMut<'a>(ValuesMut, &'a mut Value),
	MapIter<'a>(Iter, (&'a Value, &'a Value)),
	MapIterMut<'a>(IterMut, (&'a Value, &'a mut Value)),
	MapIntoIter(IntoIter, (Value, Value))
];
impl FromIterator<(Value, Value)> for Map {
	fn from_iter<I: IntoIterator<Item = (Value, Value)>>(iter: I) -> Self {
		Self(Box::new(MapRep::from_iter(iter)))
	}
}
impl Extend<(Value, Value)> for Map {
	fn extend<I: IntoIterator<Item = (Value, Value)>>(&mut self, iter: I) {
		self.0.extend(iter);
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Inst {
	pub secs: i64,
	pub nanos: u32,
}
impl Inst {
	pub fn new(secs: i64, nanos: u32) -> Option<Self> {
		if nanos >= 1_000_000_000 {
			return None;
		}
		Some(Self { secs, nanos })
	}
}
#[cfg(feature = "std")]
from_impl!(alloc_crate::time::SystemTime => Inst, |value| {
	let (secs, nanos) = match value.duration_since(alloc_crate::time::UNIX_EPOCH) {
		Ok(dur) => (dur.as_secs() as i64, dur.subsec_nanos()),
		Err(err) => {
			let dur = err.duration();
			let (secs, nanos) = (dur.as_secs() as i64, dur.subsec_nanos());
			if nanos == 0 { (-secs, 0) } else { (-secs - 1, 1_000_000_000 - nanos) }
		}
	};
	Inst { secs, nanos }
});
#[cfg(feature = "chrono")]
from_impl!(@[TZ: chrono::TimeZone] chrono::DateTime<TZ> => Inst, |value| {
	let value = value.to_utc();
	Inst { secs: value.timestamp(), nanos: value.timestamp_subsec_nanos() }
});
#[cfg(feature = "chrono")]
from_impl!(Inst => chrono::DateTime<chrono::Utc>, |value| {
	chrono::DateTime::from_timestamp(value.secs, value.nanos).unwrap()
});
#[cfg(feature = "jiff")]
from_impl!(jiff::Timestamp => Inst, |value| {
	let (secs, nanos) = (value.as_second(), value.subsec_nanosecond());
	if nanos < 0 {
		Inst{ secs: secs - 1, nanos: (nanos + 1_000_000_000) as u32 }
	} else {
		Inst { secs, nanos: nanos as u32 }
	}
});
#[cfg(feature = "jiff")]
from_impl!(jiff::ZonedDateTime => Inst, |value| value.timestamp().into());
#[cfg(feature = "jiff")]
from_impl!(Inst => jiff::Timestamp, |value| {
	jiff::Timestamp::new(value.secs, value.nanos as i32).unwrap()
});
#[cfg(feature = "jiff")]
from_impl!(Inst => jiff::ZonedDateTime, |value| {
	jiff::Timestamp::from(value).to_zoned_datetime(jiff::tz::TimeZone::UTC)
});

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dur {
	pub secs: i64,
	pub nanos: u32,
}
impl Dur {
	pub fn new(secs: i64, nanos: u32) -> Option<Self> {
		if nanos >= 1_000_000_000 {
			return None;
		}
		Some(Self { secs, nanos })
	}
}
try_from_impl!(core::time::Duration => Dur, |value| {
	let secs = i64::try_from(value.as_secs()).map_err(|_| ())?;
	Ok(Dur { secs, nanos: value.subsec_nanos() })
});
try_from_impl!(Dur => core::time::Duration, |value| {
	let secs = u64::try_from(value.secs).map_err(|_| ())?;
	Ok(core::time::Duration::new(secs, value.nanos))
});
#[cfg(feature = "chrono")]
from_impl!(chrono::TimeDelta => Dur, |value| {
	let (secs, nanos) = (value.num_seconds(), value.subsec_nanos());
	if nanos < 0 {
		Dur { secs: secs - 1, nanos: (nanos + 1_000_000_000) as u32 }
	} else {
		Dur { secs, nanos: nanos as u32 }
	}
});
#[cfg(feature = "chrono")]
try_from_impl!(Dur => chrono::TimeDelta, |value| {
	chrono::TimeDelta::new(value.secs, value.nanos).ok_or(())
});
#[cfg(feature = "jiff")]
from_impl!(jiff::SignedDuration => Dur, |value| {
	let (secs, nanos) = (value.as_secs(), value.subsec_nanos());
	if nanos < 0 {
		Dur { secs: secs - 1, nanos: (nanos + 1_000_000_000) as u32 }
	} else {
		Dur { secs, nanos: nanos as u32 }
	}
});
#[cfg(feature = "jiff")]
from_impl!(Dur => jiff::SignedDuration, |value| {
	jiff::SignedDuration::new(value.secs, value.nanos as i32)
});

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bint(pub Vec<u8>);
impl Default for Bint {
	fn default() -> Self {
		Bint(vec![0])
	}
}
from_impl!(Vec<u8> => Bint, |value| Bint(value));
from_impl!(Bint => Vec<u8>, |value| value.0);
#[cfg(feature = "num-bigint")]
from_impl!(num_bigint::BigInt => Bint, |value| Bint(value.to_signed_bytes_le()));
#[cfg(feature = "num-bigint")]
from_impl!(Bint => num_bigint::BigInt, |value| {
	num_bigint::BigInt::from_signed_bytes_le(&value.0)
});

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Dec {
	pub exp: i32,
	pub mant: Bint,
}
impl Default for Dec {
	fn default() -> Self {
		Self { exp: 0, mant: Bint::default() }
	}
}
#[cfg(feature = "bigdecimal")]
try_from_impl!(bigdecimal::BigDecimal => Dec, |value| {
	let (int, scale) = value.into_bigint_and_exponent();
	let exp = scale.checked_neg().and_then(|e| i32::try_from(e).ok()).ok_or(())?;
	Ok(Dec { exp, mant: Bint(int.to_signed_bytes_le()) })
});
#[cfg(feature = "bigdecimal")]
from_impl!(Dec => bigdecimal::BigDecimal, |value| {
	bigdecimal::BigDecimal::new(
		bigdecimal::num_bigint::BigInt::from_signed_bytes_le(&value.mant.0),
		-(value.exp as i64)
	)
});

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(pub [u8; 16]);
from_impl!([u8; 16] => Uuid, |value| Uuid(value));
from_impl!(Uuid => [u8; 16], |value| value.0);
from_impl!(u128 => Uuid, |value| Uuid(value.to_be_bytes()));
from_impl!(Uuid => u128, |value| u128::from_be_bytes(value.0));
#[cfg(feature = "uuid")]
from_impl!(uuid::Uuid => Uuid, |value| Uuid(value.into_bytes()));
#[cfg(feature = "uuid")]
from_impl!(Uuid => uuid::Uuid, |value| uuid::Uuid::from_bytes(value.0));

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Color {
	pub r: u8,
	pub g: u8,
	pub b: u8,
	pub a: u8,
}
impl Color {
	pub fn rgb(r: u8, g: u8, b: u8) -> Self {
		Self { r, g, b, a: 255 }
	}
	pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
		Self { r, g, b, a }
	}
	pub fn from_rgba_u32(value: u32) -> Self {
		Self {
			r: (value >> 24) as u8,
			g: ((value >> 16) & 0xff) as u8,
			b: ((value >> 8) & 0xff) as u8,
			a: (value & 0xff) as u8,
		}
	}
	pub fn as_rgba_u32(self) -> u32 {
		(self.r as u32) << 24
			| (self.g as u32) << 16
			| (self.b as u32) << 8
			| self.a as u32
	}
}

#[derive(Debug, Clone, Copy)]
pub struct NotFound;

#[derive(Debug, Clone, PartialEq, Default, Eq, Hash)]
pub struct Struct(Box<[Value]>);
impl Struct {
	pub fn new(field_count: u16) -> Self {
		Self(alloc_crate::vec![Value::None; field_count as usize].into_boxed_slice())
	}
	pub fn len(&self) -> u16 {
		self.0.len() as u16
	}
	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
	pub fn field(&self, id: FieldId) -> Option<&Value> {
		self.0.get(id.value() as usize)
	}
	pub fn field_mut(&mut self, id: FieldId) -> Option<&mut Value> {
		self.0.get_mut(id.value() as usize)
	}
	pub fn set_field(&mut self, id: FieldId, value: Value) -> Result<Value, NotFound> {
		self.field_mut(id).map(|orig| core::mem::replace(orig, value)).ok_or(NotFound)
	}
	pub fn take_field(&mut self, id: FieldId) -> Option<Value> {
		self.0.get_mut(id.value() as usize).map(core::mem::take)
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
pub struct Any(Box<AnyInner>);
#[derive(Debug, Clone)]
struct AnyInner {
	typeid: TypeId,
	metadata: Metadata,
	value: Value,
}
partial_eq_impl!(AnyInner == AnyInner, |a, b| a.typeid == b.typeid && a.value == b.value);

impl Eq for AnyInner {}
impl Hash for AnyInner {
	fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
		self.typeid.hash(state);
		self.value.hash(state);
	}
}
impl Deref for Any {
	type Target = Value;
	fn deref(&self) -> &Self::Target {
		&self.0.value
	}
}
impl DerefMut for Any {
	fn deref_mut(&mut self) -> &mut Self::Target {
		&mut self.0.value
	}
}
impl Any {
	pub fn new(typeid: TypeId, value: impl Into<Value>) -> Self {
		Self(Box::new(AnyInner {
			typeid,
			metadata: Metadata::new(),
			value: value.into(),
		}))
	}
	pub fn wrap(value: Value) -> Option<Any> {
		match value {
			Value::Any(any) => Some(any),
			_ => Some(Any::new(value.typeid()?, value)),
		}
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
impl Display for Any {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		self.0.value.fmt(f)
	}
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Value>() == 32);
