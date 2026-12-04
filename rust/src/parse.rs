mod base;
mod decl;
mod error;
pub(crate) mod head;
pub(crate) mod str_cursor;
mod token_cursor;
mod tokenize;
pub(crate) mod tokens;
mod value;

use alloc_crate::vec::Vec;

use crate::{
	decl::{DeclProv, items::DeclFileBuilder, rich::Metadata},
	parse::{
		decl::parse_decl,
		head::{Scope, resolve_head},
		token_cursor::Cursor,
		tokenize::tokenize,
		tokens::{Source, Tokens},
	},
};
pub use {
	error::{ParseError, ParseResult},
	tokens::Span,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOptions {
	pub metadata: bool,
}
impl Default for ParseOptions {
	fn default() -> Self {
		Self { metadata: false }
	}
}

pub fn parse_logic<T>(
	src: &str, path: &str, options: ParseOptions, prov: &dyn DeclProv, mut value: T,
	parse: impl for<'src> Fn(&mut T, Metadata, &mut Cursor<'src, '_>, &mut Scope<'src, '_>),
) -> ParseResult<T> {
	let mut src = Source::new(src, path);
	let mut errors = Vec::new();
	let Ok(tokens) = tokenize(&mut src, &mut errors) else {
		return ParseResult::new(value, errors);
	};
	let tokens = Tokens(&tokens);
	let mut cur = Cursor::new(&tokens, &src, &options, &mut errors);
	let mut scope = Scope::new(Some(()), prov);
	let Ok(metadata) = resolve_head(&mut cur, &mut scope) else {
		return ParseResult::new(value, errors);
	};
	parse(&mut value, metadata, &mut cur, &mut scope);
	ParseResult::new(value, errors)
}

pub fn parse_decl_file(
	src: &str, path: &str, options: ParseOptions, prov: &dyn DeclProv,
) -> ParseResult<DeclFileBuilder> {
	let file = DeclFileBuilder::new(path);
	parse_logic(src, path, options, prov, file, |file, metadata, cur, scope| {
		*file.metadata_mut() = metadata;
		parse_decl(cur, true, file, scope);
	})
}
