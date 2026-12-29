use core::{fmt::Display, hash::Hash};

use crate::value::{
	ConvError,
	macro_dump::{from_impl, partial_eq_impl, try_from_impl},
};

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
try_from_impl!(Uint => u8, |value| value.as_u8().ok_or(ConvError::OutOfRange));
try_from_impl!(Uint => u16, |value| value.as_u16().ok_or(ConvError::OutOfRange));
try_from_impl!(Uint => u32, |value| value.as_u32().ok_or(ConvError::OutOfRange));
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
try_from_impl!(Int => i8, |value| value.as_i8().ok_or(ConvError::OutOfRange));
try_from_impl!(Int => i16, |value| value.as_i16().ok_or(ConvError::OutOfRange));
try_from_impl!(Int => i32, |value| value.as_i32().ok_or(ConvError::OutOfRange));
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
