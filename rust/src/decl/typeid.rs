use core::{
	fmt::{Debug, Display, Write},
	hash::{Hash, Hasher},
	num::NonZeroU16,
};

use alloc_crate::{borrow::Cow, format};
use thin_vec::ThinVec;

use crate::{
	decl::{DeclNs, DeclProv, items::ItemId, private::private_file, rich::Metadata},
	profile::Profile,
};

#[derive(Debug, Clone)]
pub struct TypeId {
	pub(crate) ns: DeclNs,
	pub(crate) item: ItemId,
	pub(crate) params: ThinVec<TypeId>,
	pub(crate) metadata: Metadata,
}
macro_rules! declare_builtin_typeids {
	[$($name:ident),*] => {
		$(pub const $name: TypeId = TypeId::new_unchecked(DeclNs::BUILT_INS, ItemId::$name);)*
	};
}
impl TypeId {
	pub const fn new_unchecked(ns: DeclNs, item: ItemId) -> Self {
		Self { ns, item, params: ThinVec::new(), metadata: Metadata::new_const() }
	}
	pub fn with_params_unchecked(
		ns: DeclNs, item: ItemId, params: impl IntoIterator<Item = TypeId>,
	) -> Self {
		Self { ns, item, params: params.into_iter().collect(), metadata: Metadata::new() }
	}
	declare_builtin_typeids![
		NONE, ANY, BOOL, FAR, U8, U16, U32, U64, I8, I16, I32, I64, F32, F64, F16, STR,
		MAP, LIST, ARR, INST, DUR, BINT, DEC, UUID, COLOR
	];
	pub fn arr(item: TypeId, len: NonZeroU16) -> Self {
		let len = TypeId::new_unchecked(DeclNs(0), ItemId(len.into()));
		Self::with_params_unchecked(DeclNs::BUILT_INS, ItemId::ARR, [item, len])
	}
	pub fn list(item: TypeId) -> Self {
		Self::with_params_unchecked(DeclNs::BUILT_INS, ItemId::LIST, [item])
	}
	pub fn map(key: TypeId, value: TypeId) -> Self {
		Self::with_params_unchecked(DeclNs::BUILT_INS, ItemId::MAP, [key, value])
	}
	pub fn far(item: TypeId) -> Self {
		Self::with_params_unchecked(DeclNs::BUILT_INS, ItemId::FAR, [item])
	}
	pub fn ns(&self) -> DeclNs {
		self.ns
	}
	pub fn item(&self) -> ItemId {
		self.item
	}
	pub fn params(&self) -> &[TypeId] {
		&self.params
	}
	pub fn arr_param(&self) -> Option<(&TypeId, u16)> {
		((self.ns(), self.item()) == (DeclNs::BUILT_INS, ItemId::ARR))
			.then(|| (&self.params()[0], self.params()[1].item().value()))
	}
	pub fn is_builtin(&self) -> bool {
		self.ns == DeclNs::BUILT_INS
	}
	pub fn is(&self, other: &TypeId) -> bool {
		self == other || *self == TypeId::ANY
	}
	pub fn strip_metadata(&self) -> Self {
		Self {
			ns: self.ns,
			item: self.item,
			params: self.params.clone(),
			metadata: Metadata::new_const(),
		}
	}
	pub fn metadata(&self) -> &Metadata {
		&self.metadata
	}
	pub fn metadata_mut(&mut self) -> &mut Metadata {
		&mut self.metadata
	}
	pub fn resolve_params<'a>(&'a self, params: &'a [TypeId]) -> Cow<'a, TypeId> {
		resolve_params(self, params).0
	}
	pub fn display<'a>(&'a self, provider: &'a dyn DeclProv) -> TypeIdDisplay<'a> {
		TypeIdDisplay { typeid: self, provider }
	}
}
impl Default for TypeId {
	fn default() -> Self {
		Self::NONE
	}
}
impl PartialEq for TypeId {
	fn eq(&self, other: &Self) -> bool {
		self.ns == other.ns && self.item == other.item && self.params == other.params
	}
}
impl Eq for TypeId {}
impl PartialOrd for TypeId {
	fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
		Some(self.cmp(other))
	}
}
impl Ord for TypeId {
	fn cmp(&self, other: &Self) -> core::cmp::Ordering {
		self.ns
			.cmp(&other.ns)
			.then(self.item.cmp(&other.item))
			.then_with(|| self.params.cmp(&other.params))
	}
}
impl Hash for TypeId {
	fn hash<H: Hasher>(&self, state: &mut H) {
		self.ns.hash(state);
		self.item.hash(state);
		self.params.hash(state);
	}
}

const ANY: &'static TypeId = &TypeId::ANY;
fn resolve_params<'a>(ty: &'a TypeId, params: &'a [TypeId]) -> (Cow<'a, TypeId>, bool) {
	if ty.ns() == DeclNs::GENERIC_PARAMS {
		let param = params.get(ty.item().0 as usize).unwrap_or(ANY);
		(Cow::Borrowed(param), true)
	} else {
		let mut new_params = None;
		for (index, param) in ty.params().iter().enumerate() {
			let (param, changed) = resolve_params(param, params);
			if changed | new_params.is_some() {
				let new_params = new_params.get_or_insert_with(|| {
					let mut new_params = ThinVec::with_capacity(ty.params().len());
					new_params.extend_from_slice(&ty.params()[..index]);
					new_params
				});
				new_params.push(param.into_owned())
			}
		}
		if let Some(new) = new_params {
			let mut typeid = TypeId::with_params_unchecked(ty.ns(), ty.item(), new);
			*typeid.metadata_mut() = ty.metadata().clone();
			(Cow::Owned(typeid), true)
		} else {
			(Cow::Borrowed(ty), false)
		}
	}
}

pub struct TypeIdDisplay<'a> {
	typeid: &'a TypeId,
	provider: &'a dyn DeclProv,
}
impl Display for TypeIdDisplay<'_> {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		let Self { typeid, provider } = self;
		if let Some((item, len)) = typeid.arr_param() {
			return write!(f, "arr<{}, {len}>", item.display(*provider));
		} else if typeid.is_builtin() {
			f.write_str(&builtin_name(typeid.item()))?;
		} else if typeid.ns() == DeclNs::GENERIC_PARAMS {
			write!(f, "GENERIC_PARAM_{:04x}", typeid.item().0)?;
		} else if let Some(file) = provider.get_file(typeid.ns()) {
			write!(f, "\"{}\".", file.path())?;
			match file.item_by_id(typeid.item()) {
				Some(item) => f.write_str(item.name())?,
				None => write!(f, "UNKNOWN_{:04x}", typeid.item().0)?,
			}
		} else {
			write!(f, "UNKNOWN_{:04x}_{:04x}", typeid.ns().0, typeid.item().0)?;
		}
		if !typeid.params().is_empty() {
			f.write_char('<')?;
			for (ind, param) in typeid.params().iter().enumerate() {
				if ind != 0 {
					f.write_str(", ")?
				}
				write!(f, "{}", param.display(*provider))?;
			}
			f.write_char('>')?;
		}
		Ok(())
	}
}
impl Debug for TypeIdDisplay<'_> {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		write!(f, "TypeId({self})")
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeIdError {
	UnknownItem,
	Reserved,
	MismatchParams,
}

pub(crate) mod raw {
	pub(crate) const NONE: u16 = 0x00;
	pub(crate) const ANY: u16 = 0x01;
	pub(crate) const BOOL: u16 = 0x02;
	pub(crate) const FAR: u16 = 0x03;

	pub(crate) const U8: u16 = 0x10;
	pub(crate) const U16: u16 = 0x11;
	pub(crate) const U32: u16 = 0x12;
	pub(crate) const U64: u16 = 0x13;
	pub(crate) const I8: u16 = 0x14;
	pub(crate) const I16: u16 = 0x15;
	pub(crate) const I32: u16 = 0x16;
	pub(crate) const I64: u16 = 0x17;

	pub(crate) const F16: u16 = 0x18;
	pub(crate) const F32: u16 = 0x19;
	pub(crate) const F64: u16 = 0x1a;

	pub(crate) const ARR: u16 = 0x20;
	pub(crate) const LIST: u16 = 0x21;
	pub(crate) const STR: u16 = 0x22;
	pub(crate) const MAP: u16 = 0x23;

	pub(crate) const INST: u16 = 0x80;
	pub(crate) const DUR: u16 = 0x81;
	pub(crate) const BINT: u16 = 0x82;
	pub(crate) const DEC: u16 = 0x83;
	pub(crate) const UUID: u16 = 0x84;
	pub(crate) const COLOR: u16 = 0x85;
}

pub(crate) fn builtin_name(id: ItemId) -> Cow<'static, str> {
	match id {
		ItemId::NONE => Cow::Borrowed("none"),
		ItemId::ANY => Cow::Borrowed("any"),
		ItemId::BOOL => Cow::Borrowed("bool"),
		ItemId::FAR => Cow::Borrowed("far"),
		ItemId::U8 => Cow::Borrowed("u8"),
		ItemId::U16 => Cow::Borrowed("u16"),
		ItemId::U32 => Cow::Borrowed("u32"),
		ItemId::U64 => Cow::Borrowed("u64"),
		ItemId::I8 => Cow::Borrowed("i8"),
		ItemId::I16 => Cow::Borrowed("i16"),
		ItemId::I32 => Cow::Borrowed("i32"),
		ItemId::I64 => Cow::Borrowed("i64"),
		ItemId::F32 => Cow::Borrowed("f32"),
		ItemId::F64 => Cow::Borrowed("f64"),
		ItemId::F16 => Cow::Borrowed("f16"),
		ItemId::ARR => Cow::Borrowed("arr"),
		ItemId::LIST => Cow::Borrowed("list"),
		ItemId::MAP => Cow::Borrowed("map"),
		ItemId::STR => Cow::Borrowed("str"),
		ItemId::INST => Cow::Borrowed("inst"),
		ItemId::DUR => Cow::Borrowed("dur"),
		ItemId::BINT => Cow::Borrowed("bint"),
		ItemId::DEC => Cow::Borrowed("dec"),
		ItemId::UUID => Cow::Borrowed("uuid"),
		ItemId::COLOR => Cow::Borrowed("color"),
		_ if id.0 >= 0xf000
			&& let Some(item) = private_file().item_by_id(id) =>
		{
			Cow::Owned(format!("\"@structom/private\".{}", item.name()))
		}
		_ => Cow::Owned(format!("unknown_builtin_{:04x}", id.0)),
	}
}

pub(crate) fn builtin_by_name(name: &str, profile: Profile) -> Option<TypeId> {
	match name {
		"none" => Some(TypeId::NONE),
		"any" => Some(TypeId::ANY),
		"bool" => Some(TypeId::BOOL),
		"far" => Some(TypeId::FAR),
		"u8" => Some(TypeId::U8),
		"u16" => Some(TypeId::U16),
		"u32" => Some(TypeId::U32),
		"u64" => Some(TypeId::U64),
		"i8" => Some(TypeId::I8),
		"i16" => Some(TypeId::I16),
		"i32" => Some(TypeId::I32),
		"i64" => Some(TypeId::I64),
		"f32" => Some(TypeId::F32),
		"f64" => Some(TypeId::F64),
		"f16" => Some(TypeId::F16),
		"arr" => Some(TypeId::ARR),
		"list" => Some(TypeId::LIST),
		"map" => Some(TypeId::MAP),
		"str" => Some(TypeId::STR),
		"inst" if profile.rich().is_some_and(|r| r.inst()) => Some(TypeId::INST),
		"dur" if profile.rich().is_some_and(|r| r.dur()) => Some(TypeId::DUR),
		"bint" if profile.rich().is_some_and(|r| r.bint()) => Some(TypeId::BINT),
		"dec" if profile.rich().is_some_and(|r| r.dec()) => Some(TypeId::DEC),
		"uuid" if profile.rich().is_some_and(|r| r.uuid()) => Some(TypeId::UUID),
		"color" if profile.rich().is_some_and(|r| r.color()) => Some(TypeId::COLOR),
		_ => None,
	}
}
