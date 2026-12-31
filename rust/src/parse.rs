mod decl;
mod error;
pub(crate) mod head;
pub(crate) mod lex;
mod meta;
mod typespec;
mod value;

use core::num::NonZeroU16;

use alloc_crate::vec::Vec;
use gramex::cursor::Cursor as _;

use crate::{
	decl::{
		DeclProv,
		items::{DeclFileBuilder, TypeId},
		provider::LocalScope,
		rich::Metadata,
	},
	parse::{
		decl::parse_decl,
		head::{Scope, resolve_head, resolve_head_async},
		lex::{
			str_cursor::StrCursor, token_cursor::Cursor, tokenize::tokenize,
			tokens::Source,
		},
	},
	profile::Profile,
	utils::bit_flag,
	value::Value,
};
pub use {
	error::{ParseError, ParseResult},
	lex::tokens::Span,
};

bit_flag!(ValueAnnot(u8){ NONE, pub METADATA(metadata), pub TYPEID(typeid), pub SPAN(span) });
bit_flag!(DeclAnnot(u8){ NONE, pub METADATA(metadata), pub SPAN(span) });
bit_flag!(SchemeStrictness(u8){
	STRICT, pub UNDEFINED_FIELDS(undefined_fields), pub AUTO_IDS(auto_ids), pub AUTO_TAG_TYPE(auto_tag_type)
});
impl SchemeStrictness {
	pub const LOSS: Self =
		Self(Self::UNDEFINED_FIELDS.0 | Self::AUTO_IDS.0 | Self::AUTO_TAG_TYPE.0);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOptions {
	pub decl_annot: DeclAnnot,
	pub value_annot: ValueAnnot,
	pub base_profile: Profile,
	pub allowed_profile: Profile,
	pub max_depth: Option<NonZeroU16>,
	pub max_errors: Option<NonZeroU16>,
	pub schema_strictness: SchemeStrictness,
	#[doc(hidden)]
	pub __priv: (),
}
impl Default for ParseOptions {
	fn default() -> Self {
		Self {
			decl_annot: DeclAnnot::NONE,
			value_annot: ValueAnnot::NONE,
			base_profile: Profile::default(),
			allowed_profile: Profile::supported(),
			max_depth: Some(128.try_into().unwrap()),
			max_errors: Some(64.try_into().unwrap()),
			schema_strictness: SchemeStrictness::LOSS,
			__priv: (),
		}
	}
}

fn parse_logic<T>(
	(src, path, options, do_meta, prov, mut value): (
		&str,
		&str,
		ParseOptions,
		bool,
		&dyn DeclProv,
		T,
	),
	parse: impl for<'src> Fn(&mut T, Metadata, &mut Cursor<'src, '_>, &mut Scope<'src>),
) -> ParseResult<T> {
	let src = Source::new(src, path);
	let mut errors = Vec::new();
	let mut cur = StrCursor::new(&src, None, &mut errors);
	let Ok(tokens) = tokenize(&mut cur) else {
		return ParseResult::new(value, errors);
	};
	let mut cur = Cursor::new(&tokens, &src, options, &mut errors);
	let mut scope = Scope::new(cur.options.base_profile);
	let Ok(metadata) = resolve_head(&mut cur, do_meta, &mut scope, prov) else {
		return ParseResult::new(value, errors);
	};
	parse(&mut value, metadata, &mut cur, &mut scope);
	if !cur.is_end() {
		cur.expected("end of input")
	}
	ParseResult::new(value, errors)
}

async fn parse_logic_async<T>(
	(src, path, options, do_meta, prov, mut value): (
		&str,
		&str,
		ParseOptions,
		bool,
		&(dyn DeclProv + Sync),
		T,
	),
	parse: impl for<'src> Fn(&mut T, Metadata, &mut Cursor<'src, '_>, &mut Scope<'src>),
) -> ParseResult<T> {
	let src = Source::new(src, path);
	let mut errors = Vec::new();
	let mut cur = StrCursor::new(&src, None, &mut errors);
	let Ok(tokens) = tokenize(&mut cur) else {
		return ParseResult::new(value, errors);
	};
	let mut cur = Cursor::new(&tokens, &src, options, &mut errors);
	let mut scope = Scope::default();
	let Ok(metadata) = resolve_head_async(&mut cur, do_meta, &mut scope, prov).await
	else {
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
	let do_meta = options.decl_annot.metadata();
	parse_logic(
		(src, path, options, do_meta, prov, file),
		|file, metadata, cur, scope| {
			*file.metadata_mut() = metadata;
			parse_decl(cur, true, file, scope, prov);
		},
	)
}
pub fn parse_value(
	src: &str, typeid: &TypeId, options: ParseOptions, prov: &dyn DeclProv,
) -> ParseResult<Value> {
	let value = Value::None;
	parse_logic((src, "<value>", options, false, prov, value), |value, _, cur, scope| {
		*value = value::parse_value(cur, typeid, scope, prov);
	})
}
pub fn parse_value_file(
	src: &str, path: &str, options: ParseOptions, prov: &dyn DeclProv,
) -> ParseResult<(Value, DeclFileBuilder)> {
	let res = (Value::None, DeclFileBuilder::new(path));
	let do_meta = options.decl_annot.metadata();
	parse_logic(
		(src, path, options, do_meta, prov, res),
		|(value, file), metadata, cur, scope| {
			*file.metadata_mut() = metadata;
			parse_decl(cur, false, file, scope, prov);
			let prov = LocalScope::new_build(file, prov);
			*value = value::parse_value(cur, &TypeId::ANY, scope, &prov);
		},
	)
}

pub mod async_ {
	use super::*;
	pub async fn parse_decl_file(
		src: &str, path: &str, options: ParseOptions, prov: &(dyn DeclProv + Sync),
	) -> ParseResult<DeclFileBuilder> {
		let file = DeclFileBuilder::new(path);
		let do_meta = options.decl_annot.metadata();
		parse_logic_async(
			(src, path, options, do_meta, prov, file),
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
			(src, "<value>", options, false, prov, value),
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
		let do_meta = options.decl_annot.metadata();
		parse_logic_async(
			(src, path, options, do_meta, prov, res),
			|(value, file), metadata, cur, scope| {
				*file.metadata_mut() = metadata;
				parse_decl(cur, false, file, scope, prov);
				let prov = LocalScope::new_build(file, prov);
				*value = value::parse_value(cur, &TypeId::ANY, scope, &prov);
			},
		)
		.await
	}
}
