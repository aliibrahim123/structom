use crate::parse::ValueAnnot;
use crate::parse::typespec::{skip_typespec, try_parse_typespec};
use crate::parse::value::builtin::parse_builtin;
use crate::parse::value::item::parse_item;
use crate::value::Annotated;
use crate::{
	decl::{
		DeclProv,
		items::{DeclFileBuilder, TypeId},
		provider::LocalScope,
		rich::Metadata,
	},
	parse::{
		Span,
		head::Scope,
		lex::{
			token_cursor::*,
			tokens::{Block, Token, TokenKind},
		},
		meta::directiveless_meta,
	},
	value::Value,
};
use alloc_crate::{borrow::Cow, format};
use core::ops::ControlFlow::Continue;

#[cfg(feature = "rich-bitfield")]
mod bitfield;
mod builtin;
mod builtin_rich;
mod inst;
mod item;
#[cfg(any(feature = "rich-unitfield", feature = "rich-dur"))]
mod unitfield;

pub(crate) fn parse_value(
	cur: &mut Cursor, typeid: &TypeId, scope: &Scope, prov: &dyn DeclProv,
) -> Value {
	parse_entry(cur, typeid, Ctx { scope, prov, place: Place::Normal })
		.unwrap_or(Value::Error)
}
pub(crate) fn parse_value_local(
	cur: &mut Cursor, typeid: &TypeId, scope: &Scope, file: &DeclFileBuilder,
	prov: &dyn DeclProv,
) -> Value {
	parse_value(cur, typeid, scope, &LocalScope::new_build(file, prov))
}
pub(crate) fn parse_value_item(
	cur: &mut Cursor, typeid: &TypeId, scope: &Scope, prov: &dyn DeclProv,
) -> Option<Value> {
	match parse_entry(cur, typeid, Ctx { scope, prov, place: Place::CompoundItem }) {
		Ok(value) => Some(value),
		Err(Error::InvalidValue | Error::MismatchType) => Some(Value::Error),
		Err(_) => None,
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
	Normal,
	CompoundItem,
	MapKey,
	Optional,
	RichRaw,
}

#[derive(Clone, Copy)]
struct Ctx<'a> {
	scope: &'a Scope<'a>,
	prov: &'a dyn DeclProv,
	place: Place,
}
impl Ctx<'_> {
	fn with_place(self, place: Place) -> Self {
		Self { place, ..self }
	}
}

#[derive(Debug, Clone, Copy)]
enum Error {
	UnexpectedToken,
	MismatchType,
	InvalidValue,
}

fn parse_typespec<'a>(cur: &mut Cursor, scope: &Scope) -> Option<(TypeId, Span)> {
	try_parse_typespec(cur, scope, true, &mut |_, _| Continue(Metadata::new()))
}

const ANY: &TypeId = &TypeId::ANY;

fn skip_value(cur: &mut Cursor) -> Result<Value, Error> {
	while skip_typespec(cur) || cur.try_symbol(Dot) && cur.try_ident().is_some() {}
	if let Some(Int | Float | StrTk | KwFalse | KwTrue | KwNone | Bytes) =
		cur.peek().map(|token| token.kind.tag())
	{
		cur.skip();
		Err(Error::MismatchType)
	} else if cur.skip_block(Block::Brace) | cur.skip_block(Block::Bracket) {
		Err(Error::MismatchType)
	} else {
		Err(Error::UnexpectedToken)
	}
}
fn expected(cur: &mut Cursor, expected: &str, place: Place) -> Result<Value, Error> {
	if place == Place::RichRaw {
		return Err(Error::MismatchType);
	}
	match cur.peek() {
		Some(Token { kind: TokenKind::Dot, span }) => cur.error(
			format!("mismatch input, expected {expected}, found a variant value"),
			*span,
		),
		Some(Token { kind: TokenKind::BracketOpen { .. }, span }) => cur.error(
			format!("mismatch input, expected {expected}, found a `list` value"),
			*span,
		),
		Some(Token { kind: TokenKind::BraceOpen { .. }, span }) => cur.error(
			format!("mismatch input, expected {expected}, found a `map` value"),
			*span,
		),
		_ => cur.expected(expected),
	}
	skip_value(cur)
}
fn unresolved_type(cur: &mut Cursor, typeid: &TypeId, ctx: Ctx) -> Result<Value, Error> {
	cur.error(format!("unresolved type `{}`", typeid.display(ctx.prov)), cur.span_here());
	_ = skip_value(cur);
	Err(Error::MismatchType)
}

fn parse_base<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	if typeid.is_builtin() {
		parse_builtin(cur, typeid, ctx)
	} else {
		parse_item(cur, typeid, ctx)
	}
}

fn parse_entry_typespec<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, ctx: Ctx,
) -> (Cow<'a, TypeId>, bool) {
	parse_typespec(cur, ctx.scope).map_or(
		(Cow::Borrowed(typeid), false),
		|(spec, span)| {
			if !typeid.is(&spec) {
				let (exp, got) = (typeid.display(ctx.prov), spec.display(ctx.prov));
				cur.error(format!("expected `{exp}`, got `{got}`"), span);
				(Cow::Owned(spec), true)
			} else {
				(Cow::Owned(spec), false)
			}
		},
	)
}

fn parse_entry(cur: &mut Cursor, typeid: &TypeId, ctx: Ctx) -> Result<Value, Error> {
	let annot = cur.options.value_annot;
	let metadata = directiveless_meta(cur, annot.metadata());
	let start = cur.span_here();
	if cur.test(UnitComment) {
		if matches!(ctx.place, Place::CompoundItem | Place::MapKey) {
			cur.skip_until(|cur| {
				(cur.test(Comma) || cur.test(Equal))
					|| cur.peek().is_some_and(|token| token.is_block_closer())
			});
		} else {
			cur.expected("a value");
			cur.skip();
			_ = skip_value(cur);
		}
		return Err(Error::UnexpectedToken);
	}

	if ctx.place == Place::MapKey
		&& (*typeid == TypeId::STR || *typeid == TypeId::ANY)
		&& cur.test_next(Equal, 1)
		&& let Some(key) = cur.try_ident()
	{
		return Ok(Value::Str(key.val.into()));
	}
	if ctx.place == Place::Optional && cur.try_symbol(KwNone) {
		return Ok(Value::None);
	}

	let (typeid, ignore) = parse_entry_typespec(cur, typeid, ctx);

	match parse_base(cur, &typeid, ctx) {
		Ok(_) if ignore => Err(Error::MismatchType),
		Ok(value) if annot != ValueAnnot::NONE => {
			let typeid = if annot.typeid() { typeid.into_owned() } else { TypeId::ANY };
			let mut value = Annotated::new(typeid, value);
			if annot.metadata() {
				*value.metadata_mut() = metadata
			}
			if annot.span() {
				value.set_span(start.join(cur.prev().span));
			}
			Ok(Value::Annotated(value))
		}
		Ok(value) => Ok(value),
		Err(err) => Err(err),
	}
}
