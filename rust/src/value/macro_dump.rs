use core::any::TypeId;

use alloc_crate::{borrow::Cow, boxed::Box, string::String, vec::Vec};
use compact_str::CompactString;

use crate::value::{
	Annotated, Bint, Color, ConvError, Dec, Dur, Float, Inst, Int, Map, Struct, Uint,
	Uuid, Value, Variant,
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
			type Error = ConvError;
			fn try_from($value: $from) -> Result<$to, ConvError> {
				match $value {
					$from::$var($value) => Ok($($expr)*),
					_ => Err(ConvError::OtherVariant),
				}
			}
		}
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl$(<$($arg)*>)? TryFrom<$from> for $to {
			type Error = ConvError;
			fn try_from($value: $from) -> Result<$to, ConvError> {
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
macro_rules! value_is {
	[$($(#[$($attr:tt)*])? $name:ident($var:ident $($rest:tt)*)),* $(,)?] => {
		impl Value {
			$($(#[$($attr)*])? pub fn $name(&self) -> bool {
				matches!(self, Value::$var $($rest)*)
			})*
		}
	};
}
pub(crate) use {
	from_impl, partial_eq_impl, try_from_impl, value_as, value_as_int, value_into,
	value_is,
};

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

try_from_impl!(Value as Uint => u8, |value| value.as_u8().ok_or(ConvError::OutOfRange)?);
try_from_impl!(Value as Uint => u16, |value| value.as_u16().ok_or(ConvError::OutOfRange)?);
try_from_impl!(Value as Uint => u32, |value| value.as_u32().ok_or(ConvError::OutOfRange)?);
try_from_impl!(Value as Uint => u64, |value| value.as_u64());
try_from_impl!(Value as Int => i8, |value| value.as_i8().ok_or(ConvError::OutOfRange)?);
try_from_impl!(Value as Int => i16, |value| value.as_i16().ok_or(ConvError::OutOfRange)?);
try_from_impl!(Value as Int => i32, |value| value.as_i32().ok_or(ConvError::OutOfRange)?);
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

impl<T: TryFrom<Value, Error = ConvError>> TryFrom<Value> for Vec<T> {
	type Error = ConvError;
	fn try_from(value: Value) -> Result<Self, Self::Error> {
		match value {
			Value::Arr(arr) => arr.into_iter().map(T::try_from).collect(),
			Value::List(list) => list.into_iter().map(T::try_from).collect(),
			Value::Bytes(bytes) => {
				bytes.into_iter().map(|b| T::try_from(Value::from(b))).collect()
			}
			_ => Err(ConvError::OtherVariant),
		}
	}
}
impl<T: TryFrom<Value, Error = ConvError>, const N: usize> TryFrom<Value> for [T; N] {
	type Error = ConvError;
	fn try_from(value: Value) -> Result<Self, Self::Error> {
		let v: Vec<T> = value.try_into()?;
		v.try_into().map_err(|_| ConvError::MismatchLen)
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
from_impl!(Annotated => Value as Annotated);

try_from_impl!(Value as Map => Map);
try_from_impl!(Value as Struct => Struct);
try_from_impl!(Value as Variant => Variant);
try_from_impl!(Value as Annotated => Annotated);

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
partial_eq_impl!(@[T] Value == &[T] where { Value: PartialEq<T> }, |a, b| a == *b);
partial_eq_impl!(
	@[T, const N: usize] Value == &[T; N] where { Value: PartialEq<T> },
	|a, b| a == b.as_slice()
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
partial_eq_impl!(Value as Annotated == Annotated);

partial_eq_impl!(@[T] Value == Option<T> where { Value: PartialEq<T> }, |a, b| {
	match b {
		None => matches!(a, Self::None),
		Some(val) => a == val,
	}
});
