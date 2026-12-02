use core::{
	fmt::{Debug, Display},
	hash::Hash,
	ops::{Deref, DerefMut},
};

use alloc_crate::{boxed::Box, prelude::v1::vec, vec::Vec};
#[cfg(feature = "chrono")]
use chrono::prelude::Timelike;
use compact_str::CompactString;

use crate::{
	decl::{
		items::{FieldId, TypeId, VariantTag},
		rich::Metadata,
	},
	utils::{HashMap, Hasher},
};

macro_rules! from_impl {
	($(@[$($arg:tt)*])? $from:ty => $to:ty as $var:ident) => {
		from_impl!($(@[$($arg)*])? $from => $to as $var, |value| value);
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty as $var:ident, |$value:ident| $($expr:tt)*) => {
		impl$(<$($arg)*>)? From<$from> for $to {
			fn from($value: $from) -> Self {
				<$to>::$var($($expr)*)
			}
		}
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty) => {
		from_impl!($(@[$($arg)*])? $from => $to, |value| value);
	};
	($(@[$($arg:tt)*])? $from:ty => $to:ty, |$value:ident| $($expr:tt)*) => {
		impl$(<$($arg)*>)? From<$from> for $to {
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
				match $value {
					$from::$var($value) => Ok($($expr)*),
					_ => Err(()),
				}
			}
		}
	};
	($from:ty => $to:ty, |$value:ident| $($expr:tt)*) => {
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
	Dec(Box<Dec>),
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

#[derive(Debug, Clone, PartialEq, Default, Eq, Hash)]
pub struct Key(Value);
impl Deref for Key {
	type Target = Value;
	fn deref(&self) -> &Self::Target {
		&self.0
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
from_impl!(half::f16 => Float as F16);
from_impl!(f32 => Float as F32);
from_impl!(f64 => Float as F64);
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
type MapRep = HashMap<Key, Value>;
#[cfg(feature = "indexmap")]
type MapRep = indexmap::IndexMap<Key, Value, Hasher>;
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
	pub fn get(&self, key: &Key) -> Option<&Value> {
		self.0.get(key)
	}
	pub fn get_mut(&mut self, key: &Key) -> Option<&mut Value> {
		self.0.get_mut(key)
	}
	pub fn contains_key(&self, key: &Key) -> bool {
		self.0.contains_key(key)
	}
	pub fn insert(&mut self, key: Key, value: Value) -> Option<Value> {
		self.0.insert(key, value)
	}
	pub fn remove(&mut self, key: &Key) -> Option<Value> {
		#[cfg(not(feature = "indexmap"))]
		return self.0.remove(key);
		#[cfg(feature = "indexmap")]
		return self.0.swap_remove(key);
	}
	#[cfg(feature = "indexmap")]
	pub fn remove_preserve_order(&mut self, key: &Key) -> Option<Value> {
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

macro_rules! map_iters {
	 [$($name:ident $(<$life:lifetime>)? ($iter:ident, $item:ty)),*] => {
		$(#[cfg(not(feature = "indexmap"))]
		#[derive(Debug)]
		pub struct $name$(<$life>)?(hashbrown::hash_map::$iter<$($life,)? Key, Value>);
		#[cfg(feature = "indexmap")]
		#[derive(Debug)]
		pub struct $name$(<$life>)?(indexmap::map::$iter<$($life,)? Key, Value>);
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
	MapKeys<'a>(Keys, &'a Key),
	MapValues<'a>(Values, &'a Value),
	MapValuesMut<'a>(ValuesMut, &'a mut Value),
	MapIter<'a>(Iter, (&'a Key, &'a Value)),
	MapIterMut<'a>(IterMut, (&'a Key, &'a mut Value)),
	MapIntoIter(IntoIter, (Key, Value))
];
impl FromIterator<(Key, Value)> for Map {
	fn from_iter<I: IntoIterator<Item = (Key, Value)>>(iter: I) -> Self {
		Self(Box::new(MapRep::from_iter(iter)))
	}
}
impl Extend<(Key, Value)> for Map {
	fn extend<I: IntoIterator<Item = (Key, Value)>>(&mut self, iter: I) {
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
pub struct Var {
	tag: VariantTag,
	body: Option<Box<Value>>,
}
impl Var {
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
