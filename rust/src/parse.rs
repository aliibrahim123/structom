mod decl;
mod error;
pub(crate) mod head;
mod literal;
mod meta;
pub(crate) mod str_cursor;
mod token_cursor;
mod tokenize;
pub(crate) mod tokens;
mod typespec;
mod value;

use core::{
	num::NonZeroU16,
	ops::{BitAnd, BitOr},
};

use alloc_crate::vec::Vec;
use gramex::cursor::Cursor as _;

use crate::{
	decl::{
		DeclProv,
		items::{DeclFileBuilder, TypeId},
		rich::Metadata,
	},
	parse::{
		decl::parse_decl,
		head::{Scope, resolve_head, resolve_head_async},
		token_cursor::Cursor,
		tokenize::tokenize,
		tokens::{Source, Tokens},
	},
	profile::Profile,
	value::Value,
};
pub use {
	error::{ParseError, ParseResult},
	tokens::Span,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ValueAnnot(u8);
impl ValueAnnot {
	const METADATA_BIT: u8 = 0b00000001;
	const TYPEID_BIT: u8 = 0b00000010;
	const SPAN_BIT: u8 = 0b00000100;
	pub const NONE: Self = Self(0);
	pub const METADATA: Self = Self(Self::METADATA_BIT);
	pub const TYPEID: Self = Self(Self::TYPEID_BIT);
	pub const SPAN: Self = Self(Self::SPAN_BIT);
	pub fn metadata(self) -> bool {
		self.0 & Self::METADATA_BIT != 0
	}
	pub fn typeid(self) -> bool {
		self.0 & Self::TYPEID_BIT != 0
	}
	pub fn span(self) -> bool {
		self.0 & Self::SPAN_BIT != 0
	}
}
impl BitOr for ValueAnnot {
	type Output = Self;
	fn bitor(self, rhs: Self) -> Self::Output {
		Self(self.0 | rhs.0)
	}
}
impl BitAnd for ValueAnnot {
	type Output = Self;
	fn bitand(self, rhs: Self) -> Self::Output {
		Self(self.0 & rhs.0)
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeclAnnot(u8);
impl DeclAnnot {
	const METADATA_BIT: u8 = 0b00000001;
	const SPAN_BIT: u8 = 0b00000100;
	pub const NONE: Self = Self(0);
	pub const METADATA: Self = Self(Self::METADATA_BIT);
	pub const SPAN: Self = Self(Self::SPAN_BIT);
	pub fn metadata(self) -> bool {
		self.0 & Self::METADATA_BIT != 0
	}
	pub fn span(self) -> bool {
		self.0 & Self::SPAN_BIT != 0
	}
}
impl BitOr for DeclAnnot {
	type Output = Self;
	fn bitor(self, rhs: Self) -> Self::Output {
		Self(self.0 | rhs.0)
	}
}
impl BitAnd for DeclAnnot {
	type Output = Self;
	fn bitand(self, rhs: Self) -> Self::Output {
		Self(self.0 & rhs.0)
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchemeStrictness(u8);
impl SchemeStrictness {
	const UNDEFINED_FIELDS_BIT: u8 = 0b00000001;
	const AUTO_IDS_BIT: u8 = 0b00000010;
	const AUTO_TAG_TYPE_BIT: u8 = 0b00000100;
	pub const STRICT: Self = Self(0);
	pub const LOSS: Self = Self(0b11111111);
	pub const UNDEFINED_FIELDS: Self = Self(Self::UNDEFINED_FIELDS_BIT);
	pub const AUTO_IDS: Self = Self(Self::AUTO_IDS_BIT);
	pub const AUTO_TAG_TYPE: Self = Self(Self::AUTO_TAG_TYPE_BIT);
	pub fn undefined_fields(self) -> bool {
		self.0 & Self::UNDEFINED_FIELDS_BIT != 0
	}
	pub fn auto_ids(self) -> bool {
		self.0 & Self::AUTO_IDS_BIT != 0
	}
	pub fn auto_tag_type(self) -> bool {
		self.0 & Self::AUTO_TAG_TYPE_BIT != 0
	}
}
impl BitOr for SchemeStrictness {
	type Output = Self;
	fn bitor(self, rhs: Self) -> Self::Output {
		Self(self.0 | rhs.0)
	}
}
impl BitAnd for SchemeStrictness {
	type Output = Self;
	fn bitand(self, rhs: Self) -> Self::Output {
		Self(self.0 & rhs.0)
	}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOptions {
	pub decl_annot: DeclAnnot,
	pub value_annot: ValueAnnot,
	pub default_profile: Profile,
	pub allowed_profile: Profile,
	pub max_depth: Option<NonZeroU16>,
	pub max_errors: Option<NonZeroU16>,
	pub strict_schema: SchemeStrictness,
	#[doc(hidden)]
	pub __priv: (),
}
impl Default for ParseOptions {
	fn default() -> Self {
		Self {
			decl_annot: DeclAnnot::NONE,
			value_annot: ValueAnnot::NONE,
			default_profile: Profile::default(),
			allowed_profile: Profile::supported(),
			max_depth: Some(128.try_into().unwrap()),
			max_errors: Some(64.try_into().unwrap()),
			strict_schema: SchemeStrictness::LOSS,
			__priv: (),
		}
	}
}

fn parse_logic<T>(
	src: &str, path: &str, options: ParseOptions, prov: &dyn DeclProv, mut value: T,
	parse: impl for<'src> Fn(&mut T, Metadata, &mut Cursor<'src, '_>, &mut Scope<'src>),
) -> ParseResult<T> {
	let mut src = Source::new(src, path);
	let mut errors = Vec::new();
	let Ok(tokens) = tokenize(&mut src, &mut errors) else {
		return ParseResult::new(value, errors);
	};
	let tokens = Tokens(&tokens);
	let mut cur = Cursor::new(&tokens, &src, &options, &mut errors);
	let mut scope = Scope::default();
	let Ok(metadata) = resolve_head(&mut cur, &mut scope, prov) else {
		return ParseResult::new(value, errors);
	};
	parse(&mut value, metadata, &mut cur, &mut scope);
	if !cur.is_end() {
		cur.expected("end of input")
	}
	ParseResult::new(value, errors)
}

async fn parse_logic_async<T>(
	(src, path, options, prov, mut value): (
		&str,
		&str,
		ParseOptions,
		&(dyn DeclProv + Sync),
		T,
	),
	parse: impl for<'src> Fn(&mut T, Metadata, &mut Cursor<'src, '_>, &mut Scope<'src>),
) -> ParseResult<T> {
	let mut src = Source::new(src, path);
	let mut errors = Vec::new();
	let Ok(tokens) = tokenize(&mut src, &mut errors) else {
		return ParseResult::new(value, errors);
	};
	let tokens = Tokens(&tokens);
	let mut cur = Cursor::new(&tokens, &src, &options, &mut errors);
	let mut scope = Scope::default();
	let Ok(metadata) = resolve_head_async(&mut cur, &mut scope, prov).await else {
		return ParseResult::new(value, errors);
	};
	parse(&mut value, metadata, &mut cur, &mut scope);
	if !cur.is_end() {
		cur.expected("end of input")
	}
	ParseResult::new(value, errors)
}

pub fn parse_decl_file(
	src: &str, path: &str, options: ParseOptions, prov: &dyn DeclProv,
) -> ParseResult<DeclFileBuilder> {
	let file = DeclFileBuilder::new(path);
	parse_logic(src, path, options, prov, file, |file, metadata, cur, scope| {
		*file.metadata_mut() = metadata;
		parse_decl(cur, true, file, scope, prov);
	})
}
pub fn parse_value(
	src: &str, typeid: &TypeId, options: ParseOptions, prov: &dyn DeclProv,
) -> ParseResult<Value> {
	let value = Value::None;
	parse_logic(src, "<value>", options, prov, value, |value, _, cur, scope| {
		*value = value::parse_value(cur, typeid, scope, prov);
	})
}
pub fn parse_value_file(
	src: &str, path: &str, options: ParseOptions, prov: &dyn DeclProv,
) -> ParseResult<(Value, DeclFileBuilder)> {
	let res = (Value::None, DeclFileBuilder::new(path));
	parse_logic(src, path, options, prov, res, |(value, file), metadata, cur, scope| {
		*file.metadata_mut() = metadata;
		parse_decl(cur, true, file, scope, prov);
		*value = value::parse_value(cur, &TypeId::ANY, scope, prov);
	})
}

pub mod async_ {
	pub use super::*;
	pub async fn parse_decl_file_async(
		src: &str, path: &str, options: ParseOptions, prov: &(dyn DeclProv + Sync),
	) -> ParseResult<DeclFileBuilder> {
		let file = DeclFileBuilder::new(path);
		parse_logic_async(
			(src, path, options, prov, file),
			|file, metadata, cur, scope| {
				*file.metadata_mut() = metadata;
				parse_decl(cur, true, file, scope, prov);
			},
		)
		.await
	}
	pub async fn parse_value(
		src: &str, typeid: &TypeId, options: ParseOptions, prov: &(dyn DeclProv + Sync),
	) -> ParseResult<Value> {
		let value = Value::None;
		parse_logic_async(
			(src, "<value>", options, prov, value),
			|value, _, cur, scope| {
				*value = value::parse_value(cur, typeid, scope, prov);
			},
		)
		.await
	}
	pub async fn parse_value_file(
		src: &str, path: &str, options: ParseOptions, prov: &(dyn DeclProv + Sync),
	) -> ParseResult<(Value, DeclFileBuilder)> {
		let res = (Value::None, DeclFileBuilder::new(path));
		parse_logic_async(
			(src, path, options, prov, res),
			|(value, file), metadata, cur, scope| {
				*file.metadata_mut() = metadata;
				parse_decl(cur, true, file, scope, prov);
				*value = value::parse_value(cur, &TypeId::ANY, scope, prov);
			},
		)
		.await
	}
}
