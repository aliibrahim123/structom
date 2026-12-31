use core::{
	fmt::{Debug, Display},
	hash::Hash,
};

use alloc_crate::{boxed::Box, string::String, vec, vec::Vec};
use compact_str::CompactString;

use crate::{
	decl::{
		DeclProv,
		items::{Body, ItemId, TypeId, VariantTag},
	},
	value::macro_dump::{value_as, value_as_int, value_into, value_is},
};

mod compound;
mod macro_dump;
pub mod map;
mod nb;
mod rich;

pub use crate::value::{
	compound::{Annotated, Struct, UndefinedField, Variant},
	map::Map,
	nb::{Float, Int, Uint},
	rich::{Bint, Color, Dec, Dur, Inst, Uuid},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvError {
	OtherVariant,
	OutOfRange,
	MismatchLen,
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
	Annotated(Annotated),
	Error,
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
	pub fn variant(tag: VariantTag, value: Option<impl Into<Value>>) -> Self {
		match value {
			Some(value) => Self::Variant(Variant::tagged(tag, value)),
			None => Self::Variant(Variant::unit(tag)),
		}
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
				TypeId::arr(common_typeid(arr.iter()), len.try_into().ok()?)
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

			Self::Struct(_) | Self::Variant(_) | Self::Error => return None,
			Self::Annotated(annotated) => annotated.typeid().clone(),
		})
	}
	pub fn default_of(typeid: &TypeId, prov: &dyn DeclProv) -> Self {
		if typeid.is_builtin() {
			match typeid.item() {
				ItemId::BOOL => Value::Bool(false),
				ItemId::FAR => Value::default_of(&typeid.params[0], prov),
				ItemId::U8 => Value::Uint(Uint::U8(0)),
				ItemId::U16 => Value::Uint(Uint::U16(0)),
				ItemId::U32 => Value::Uint(Uint::U32(0)),
				ItemId::U64 => Value::Uint(Uint::U64(0)),
				ItemId::I8 => Value::Int(Int::I8(0)),
				ItemId::I16 => Value::Int(Int::I16(0)),
				ItemId::I32 => Value::Int(Int::I32(0)),
				ItemId::I64 => Value::Int(Int::I64(0)),
				#[cfg(not(feature = "f16"))]
				ItemId::F16 => Value::Float(Float::F32(0.)),
				#[cfg(feature = "f16")]
				ItemId::F16 => Value::Float(Float::F16(half::f16::ZERO)),
				ItemId::F32 => Value::Float(Float::F32(0.)),
				ItemId::F64 => Value::Float(Float::F64(0.)),
				ItemId::STR => Value::Str(CompactString::default()),
				ItemId::LIST => Value::List(Vec::new()),
				ItemId::ARR => {
					let (elem, len) = typeid.arr_param().unwrap();
					Value::Arr(vec![Value::default_of(&elem, prov); len as usize].into())
				}
				ItemId::MAP => Value::Map(Map::default()),
				ItemId::INST => Value::Inst(Inst::default()),
				ItemId::DUR => Value::Dur(Dur::default()),
				ItemId::BINT => Value::Bint(Bint::default()),
				ItemId::DEC => Value::Dec(Box::new(Dec::default())),
				ItemId::UUID => Value::Uuid(Uuid::default()),
				ItemId::COLOR => Value::Color(Color::default()),
				_ => Value::None,
			}
		} else {
			let Some(file) = prov.get_file(typeid.ns()) else { return Value::None };
			let Some(item) = file.item_by_id(typeid.item()) else { return Value::None };
			match item.default_value() {
				Some(value) => value.clone(),
				None if let Some(body) = item.as_struct() => match body {
					Body::Fields(fields) => Value::Struct(Struct::for_(fields)),
					Body::Tagged(inner) => Value::default_of(inner, prov),
				},
				_ => Value::None,
			}
		}
	}
	pub fn unwrap(self) -> Self {
		match self {
			Value::Annotated(annotated) => annotated.into_value(),
			_ => self,
		}
	}
	pub fn unwrap_ref(&self) -> &Self {
		match self {
			Value::Annotated(annotated) => annotated.value(),
			_ => self,
		}
	}
	pub fn unwrap_mut(&mut self) -> &mut Self {
		match self {
			Value::Annotated(annotated) => annotated.value_mut(),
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
	let Some(first) = iter.next().and_then(Value::typeid) else {
		return TypeId::ANY;
	};
	if iter.all(|val| val.typeid().as_ref() == Some(&first)) {
		first
	} else {
		TypeId::ANY
	}
}
impl Display for Value {
	fn fmt(&self, _f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		todo!()
	}
}
value_is![
	is_none(None),
	is_bool(Bool(_)),
	is_uint(Uint(_)),
	is_int(Int(_)),
	is_float(Float(_)),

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
	is_slice(Arr(_) | Value::List(_)),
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
	is_annotated(Annotated(_)),
	is_error(Error),
];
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
	as_annotated(Annotated => &Annotated),
	as_annotated_mut(&mut Annotated => &mut Annotated),
]);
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
	into_annotated(Annotated => Annotated),
]);

#[cfg(target_pointer_width = "64")]
const _: () = debug_assert!(core::mem::size_of::<Value>() == 32);
