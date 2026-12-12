use core::{
	ops::ControlFlow::{self, Break, Continue},
	str::FromStr,
};

use alloc_crate::{borrow::Cow, format, vec::Vec};
use gramex::str::hex;

use crate::{
	decl::{
		DeclProv,
		items::{Body, DeclFileBuilder, Field, Fields, Item, ItemId, TypeId, Union},
		private::private_file,
		provider::LocalScope,
		rich::Metadata,
	},
	parse::{
		Span,
		base::{directiveless_meta, skip_typeid, try_parse_typespec},
		head::Scope,
		str_cursor::Cursor as StrCursor,
		token_cursor::*,
		tokens::{Block, FloatKind, IntBase, Token, TokenKind},
	},
	value::{Float, Int, Struct, Uint, Value},
};

pub fn parse_value(
	cur: &mut Cursor, typeid: &TypeId, scope: &Scope, prov: &dyn DeclProv,
) -> Value {
	parse_base(cur, typeid, Ctx { scope, prov, place: Place::Normal }).unwrap_or_default()
}
pub fn parse_value_local(
	cur: &mut Cursor, typeid: &TypeId, scope: &Scope, file: &DeclFileBuilder,
	prov: &dyn DeclProv,
) -> Value {
	parse_value(cur, typeid, scope, &LocalScope::new_build(file, prov))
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

#[derive(Debug)]
enum LeafKind<'a> {
	None,
	Builtin,
	Fields(&'a Fields),
	Union(&'a Union),
	Rich(&'a Item),
}

fn parse_typespec<'a>(cur: &mut Cursor, scope: &Scope) -> Option<(TypeId, Span)> {
	try_parse_typespec(cur, scope, true, &mut |_, _| Continue(Metadata::new()))
}

const ANY: &TypeId = &TypeId::ANY;

fn resolve_leaf_type<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, ctx: Ctx<'a>,
) -> Option<(Cow<'a, TypeId>, LeafKind<'a>)> {
	let prov = ctx.prov;
	let mut typeid = Cow::<'a, _>::Borrowed(typeid);
	let leaf_type = loop {
		let span = cur.span_here();
		if *typeid == TypeId::ANY {
			if let Some((new, _)) = parse_typespec(cur, ctx.scope) {
				typeid = Cow::Owned(new);
			} else {
				return None;
			}
		} else if *typeid == TypeId::NONE {
			break LeafKind::None;
		} else if typeid.is_builtin() && typeid.item() == ItemId::FAR {
			typeid = match typeid {
				Cow::Borrowed(t) => Cow::Borrowed(&t.params()[0]),
				Cow::Owned(mut t) => Cow::Owned(t.params.swap_remove(0)),
			};
		} else if typeid.is_builtin() && typeid.item().value() >= 0xf000 {
			let Some(item) = private_file().item_by_id(typeid.item()) else {
				cur.error(format!("unresolved type `{}`", typeid.display(prov)), span);
				return None;
			};
			break LeafKind::Fields(item.as_struct().unwrap().as_fields().unwrap());
		} else if typeid.is_builtin() {
			break LeafKind::Builtin;
		} else {
			let Some(item) = prov
				.get_file(typeid.ns())
				.and_then(|file| file.item_by_id(typeid.item()))
			else {
				cur.error(format!("unresolved type `{}`", typeid.display(prov)), span);
				return None;
			};
			if ctx.place != Place::RichRaw && item.rich_notation().is_rich() {
				break LeafKind::Rich(item);
			} else if let Some(body) = item.as_struct() {
				match body {
					Body::Fields(fields) => break LeafKind::Fields(fields),
					Body::Tagged(i) => match typeid {
						Cow::Borrowed(t) => typeid = i.resolve_params(t.params()),
						Cow::Owned(t) => {
							typeid = Cow::Owned(i.resolve_params(t.params()).into_owned())
						}
					},
				}
			} else if let Some(union) = item.as_union() {
				break LeafKind::Union(union);
			}
		}
	};
	Some((typeid, leaf_type))
}

fn skip_value(cur: &mut Cursor) -> Option<Value> {
	while skip_typeid(cur) || cur.try_symbol(Dot) && cur.try_ident().is_some() {}
	if let Some(Int | Float | StrTk | KwFalse | KwTrue | KwNone | Bytes) =
		cur.peek().map(|token| token.kind.tag())
	{
		cur.skip();
	} else {
		cur.skip_block(Block::Brace);
		cur.skip_block(Block::Bracket);
	}
	None
}
fn expected(cur: &mut Cursor, expected: &str, place: Place) -> Option<Value> {
	if place == Place::RichRaw {
		return None;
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

fn parse_none(cur: &mut Cursor) -> Option<Value> {
	cur.try_symbol(KwNone);
	Some(Value::None)
}
fn parse_bool(cur: &mut Cursor, place: Place) -> Option<Value> {
	if cur.try_symbol(KwFalse) {
		Some(Value::Bool(false))
	} else if cur.try_symbol(KwTrue) {
		Some(Value::Bool(true))
	} else {
		expected(cur, "`bool` value", place)
	}
}
fn parse_int(cur: &mut Cursor, type_: ItemId, place: Place) -> Option<Value> {
	let (kind, min, max) = match type_ {
		ItemId::U8 => ("`u8` value", 0, u8::MAX as u64),
		ItemId::U16 => ("`u16` value", 0, u16::MAX as u64),
		ItemId::U32 => ("`u32` value", 0, u32::MAX as u64),
		ItemId::U64 => ("`u64` value", 0, u64::MAX),
		ItemId::I8 => ("`i8` value", i8::MIN as i64, i8::MAX as u64),
		ItemId::I16 => ("`i16` value", i16::MIN as i64, i16::MAX as u64),
		ItemId::I32 => ("`i32` value", i32::MIN as i64, i32::MAX as u64),
		ItemId::I64 => ("`i64` value", i64::MIN, i64::MAX as u64),
		_ => unreachable!(),
	};
	if !cur.test(Int) {
		return expected(cur, kind, place);
	}
	let (mag, is_neg, _) = cur.try_int(kind, min, max)?;
	let signed = || if is_neg { mag.wrapping_neg() as i64 } else { mag as i64 };
	Some(match type_ {
		ItemId::U8 => Value::Uint(Uint::U8(mag as u8)),
		ItemId::U16 => Value::Uint(Uint::U16(mag as u16)),
		ItemId::U32 => Value::Uint(Uint::U32(mag as u32)),
		ItemId::U64 => Value::Uint(Uint::U64(mag)),
		ItemId::I8 => Value::Int(Int::I8(signed() as i8)),
		ItemId::I16 => Value::Int(Int::I16(signed() as i16)),
		ItemId::I32 => Value::Int(Int::I32(signed() as i32)),
		ItemId::I64 => Value::Int(Int::I64(signed())),
		_ => unreachable!(),
	})
}

#[cfg(feature = "f16")]
use half::f16 as F16;
#[cfg(not(feature = "f16"))]
use half::f16 as F16;

fn parse_float(cur: &mut Cursor, type_: ItemId, place: Place) -> Option<Value> {
	let expected_value = match type_ {
		ItemId::F16 => "`f16` value",
		ItemId::F32 => "`f32` value",
		ItemId::F64 => "`f64` value",
		_ => unreachable!(),
	};
	let (kind, has_dash, span) = match cur.peek().map(|t| (t.kind, t.span)) {
		Some((TokenKind::Float { kind, has_dash }, span)) => (kind, has_dash, span),
		Some((TokenKind::Int { base: IntBase::Dec, has_dash, .. }, span)) => {
			(FloatKind::Normal, has_dash, span)
		}
		_ => return expected(cur, expected_value, place),
	};
	cur.skip();
	Some(match (kind, type_) {
		(FloatKind::PosInf, ItemId::F16) => Value::Float(F16::INFINITY.into()),
		(FloatKind::PosInf, ItemId::F32) => Value::Float(Float::F32(f32::INFINITY)),
		(FloatKind::PosInf, ItemId::F64) => Value::Float(Float::F64(f64::INFINITY)),
		(FloatKind::NegInf, ItemId::F16) => Value::Float(F16::NEG_INFINITY.into()),
		(FloatKind::NegInf, ItemId::F32) => Value::Float(Float::F32(f32::NEG_INFINITY)),
		(FloatKind::NegInf, ItemId::F64) => Value::Float(Float::F64(f64::NEG_INFINITY)),
		#[cfg(feature = "f16")]
		(FloatKind::Nan, ItemId::F16) => Value::Float(Float::F16_NAN),
		#[cfg(not(feature = "f16"))]
		(FloatKind::Nan, ItemId::F16) => Value::Float(Float::F32_NAN),
		(FloatKind::Nan, ItemId::F32) => Value::Float(Float::F32_NAN),
		(FloatKind::Nan, ItemId::F64) => Value::Float(Float::F64_NAN),
		_ => {
			let src = cur.src.source_of(span);
			let raw = if has_dash { &src.replace('_', "") } else { src };
			let Ok(value) = f64::from_str(raw) else {
				cur.error(format!("invalid {expected_value} `{src}`"), span);
				return None;
			};
			match type_ {
				#[cfg(feature = "f16")]
				ItemId::F16 => Value::Float(Float::f16(half::f16::from_f64(value))),
				#[cfg(not(feature = "f16"))]
				ItemId::F16 => Value::Float(Float::f32(value as f32)),
				ItemId::F32 => Value::Float(Float::f32(value as f32)),
				ItemId::F64 => Value::Float(Float::f64(value)),
				_ => unreachable!(),
			}
		}
	})
}
fn parse_str(cur: &mut Cursor, place: Place) -> Option<Value> {
	cur.try_str()
		.map(|str| Value::Str(str.val.into_owned().into()))
		.or_else(|| expected(cur, "`str` value", place))
}
fn parse_byte_char(cur: &mut StrCursor) -> Option<u8> {
	loop {
		cur.skip_ws();
		if let Ok(dg) = cur.eat(hex) {
			return Some(dg.chars().next().unwrap().to_digit(16).unwrap() as u8);
		} else if cur.is_end() {
			return None;
		} else {
			cur.skip()
		}
	}
}
fn parse_bytes(cur: &mut Cursor) -> Option<Value> {
	let Ok(Token { kind: TokenKind::Bytes { unterminated }, span }) = cur.eat(Bytes)
	else {
		return None;
	};
	let end = span.end() - if unterminated { 0 } else { 1 };
	let mut cur =
		StrCursor::new(cur.src, Some(Span::new(span.start() + 1, end)), cur.errors);
	let mut bytes = Vec::new();
	while let Some(dg1) = parse_byte_char(&mut cur)
		&& let Some(dg2) = parse_byte_char(&mut cur)
	{
		bytes.push(dg1 << 4 & dg2)
	}
	Some(Value::Bytes(bytes))
}
fn parse_list(
	cur: &mut Cursor, item_id: &TypeId, len: Option<u16>, ctx: Ctx,
) -> Option<Value> {
	if cur.test(Bytes) && item_id.is(&TypeId::U8) {
		return parse_bytes(cur);
	} else if !cur.test(BracketOpen) {
		let exp = format!("`list<{}>` value", item_id.display(ctx.prov));
		return expected(cur, &exp, ctx.place);
	}

	let start = cur.span_here();
	let mut items = cur.delim_list::<_, Vec<_>>(Block::Bracket, |cur| {
		parse_base(cur, item_id, Ctx { place: Place::CompoundItem, ..ctx })
	});
	match len {
		Some(len) => {
			if items.len() != len as usize {
				cur.error(
					format!("expected `{len}` items, got `{}`", items.len()),
					start.join(cur.prev().span),
				)
			}
			items.resize(len as usize, Value::None);
			Some(Value::Arr(items.into_boxed_slice()))
		}
		None => Some(Value::List(items)),
	}
}
fn parse_map(
	cur: &mut Cursor, key_id: &TypeId, value_id: &TypeId, ctx: Ctx,
) -> Option<Value> {
	if !cur.test(BraceOpen) {
		let (key, value) = (key_id.display(ctx.prov), value_id.display(ctx.prov));
		return expected(cur, &format!("`map<{key}, {value}>` value"), ctx.place);
	}
	let items = cur.delim_list::<_, Vec<_>>(Block::Brace, |cur| {
		let key = parse_base(cur, key_id, Ctx { place: Place::MapKey, ..ctx });
		_ = cur.eat(Equal);
		let value = parse_base(cur, value_id, Ctx { place: Place::Normal, ..ctx });
		key.zip(value)
	});
	Some(Value::Map(items.into_iter().collect()))
}
fn parse_any(cur: &mut Cursor, ctx: Ctx) -> Option<Value> {
	match cur.peek().map(|token| token.kind.tag()) {
		Some(KwTrue | KwFalse) => parse_bool(cur, ctx.place),
		Some(Int) => parse_int(cur, ItemId::I64, ctx.place),
		Some(Float) => parse_float(cur, ItemId::F64, ctx.place),
		Some(StrTk) => parse_str(cur, ctx.place),
		Some(BracketOpen | Bytes) => parse_list(cur, ANY, None, ctx),
		Some(BraceOpen) => parse_map(cur, ANY, ANY, ctx),
		None | Some(KwNone) => parse_none(cur),
		_ => expected(cur, "any value", ctx.place),
	}
}
fn parse_builtin(cur: &mut Cursor, typeid: &TypeId, ctx: Ctx) -> Option<Value> {
	match typeid.item() {
		ItemId::NONE => parse_none(cur),
		ItemId::BOOL => parse_bool(cur, ctx.place),
		ItemId::ANY => parse_any(cur, ctx),
		(ItemId::U8 | ItemId::U16 | ItemId::U32 | ItemId::U64 | ItemId::I8)
		| (ItemId::I16 | ItemId::I32 | ItemId::I64) => parse_int(cur, typeid.item(), ctx.place),
		ItemId::F16 | ItemId::F32 | ItemId::F64 => {
			parse_float(cur, typeid.item(), ctx.place)
		}
		ItemId::STR => parse_str(cur, ctx.place),
		ItemId::MAP => {
			let key_id = typeid.params().get(0).unwrap_or(ANY);
			let value_id = typeid.params().get(1).unwrap_or(ANY);
			parse_map(cur, key_id, value_id, ctx)
		}
		ItemId::LIST => {
			let item = typeid.params().get(1).unwrap_or(ANY);
			parse_list(cur, item, None, ctx)
		}
		ItemId::ARR => {
			let (item, len) = typeid.arr_param().unwrap_or((ANY, 0));
			parse_list(cur, item, Some(len), ctx)
		}
		ItemId::INST => todo!(),
		ItemId::DUR => todo!(),
		ItemId::BINT => todo!(),
		ItemId::DEC => todo!(),
		ItemId::UUID => todo!(),
		ItemId::COLOR => todo!(),
		_ => unreachable!(),
	}
}

fn add_field(
	cur: &mut Cursor, struct_: &mut Struct, field: &Field, value: Value, span: Span,
	spec_required: &mut usize,
) {
	if !struct_.field(field.id()).unwrap().is_none() {
		cur.error(format!("field \"{}\" specified multiple times", field.name()), span);
	} else {
		*spec_required += if field.is_optional() { 0 } else { 1 };
		_ = struct_.set_field(field.id(), value)
	}
}
fn parse_fields(
	cur: &mut Cursor, typeid: &TypeId, fields: &Fields, ctx: Ctx,
) -> Option<Value> {
	if !cur.test(BraceClose) && !(fields.tree().is_some() && cur.test(BracketOpen)) {
		let exp = format!("`{}` value", typeid.display(ctx.prov));
		return expected(cur, &exp, ctx.place);
	}
	let mut struct_ = Struct::for_(fields);
	let mut spec_required = 0;
	let start = cur.span_here();

	cur.try_delim_list::<(), ()>(Block::Brace, |cur| {
		if cur.try_symbol(UnitComment) {
			cur.try_ident();
			cur.try_symbol(Equal);
			skip_value(cur);
			return Some(());
		}
		let Some(name) = cur.ident() else { return None };
		let Some(field) = fields.field_by_name(name.val) else {
			let msg = format!(
				"struct `{}` doesnt contains \"{name}\" field",
				typeid.display(ctx.prov)
			);
			cur.error(msg, name.span);
			return None;
		};

		_ = cur.eat(Equal);
		let place = if field.is_optional() { Place::Optional } else { Place::Normal };
		if let Some(value) = parse_base(cur, field.typeid(), Ctx { place, ..ctx }) {
			add_field(cur, &mut struct_, field, value, name.span, &mut spec_required);
		}
		Some(())
	});

	if let Some(children) = fields.tree()
		&& cur.test(BracketOpen)
	{
		let params = children.typeid().params();
		let start = cur.span_here();
		let list = parse_list(cur, &params[0], params.get(0).map(|t| t.item().0), ctx);
		let span = start.join(cur.prev().span);
		add_field(cur, &mut struct_, children, list.unwrap(), span, &mut spec_required);
	}

	if fields.required() != spec_required {
		cur.error(
			"not all required fields are specified".into(),
			start.join(cur.prev().span),
		);
	}

	Some(Value::Struct(struct_))
}

fn parse_body<'a>(cur: &mut Cursor, typeid: &'a TypeId, ctx: Ctx) -> Option<Value> {
	match resolve_leaf_type(cur, typeid, ctx) {
		Some((_, LeafKind::None)) => Some(Value::None),
		Some((typeid, LeafKind::Builtin)) => parse_builtin(cur, &typeid, ctx),
		Some((typeid, LeafKind::Fields(fields))) => {
			parse_fields(cur, &typeid, fields, ctx)
		}
		Some((typeid, LeafKind::Union(union))) => {
			_ = cur.eat(Dot);
			let Some(name) = cur.ident() else { return skip_value(cur) };
			let Some(var) = union.variant_by_name(name.val) else {
				let msg = format!(
					"union `{}` doesnt contains \"{name}\" variant`",
					typeid.display(ctx.prov)
				);
				cur.error(msg, name.span);
				return skip_value(cur);
			};
			match var.body() {
				Some(Body::Tagged(inner)) => {
					parse_body(cur, &inner.resolve_params(typeid.params()), ctx)
				}
				Some(Body::Fields(fields)) => parse_fields(cur, &typeid, fields, ctx),
				None => Some(Value::None),
			}
			.map(|value| Value::variant(var.tag(), value))
		}
		Some((typeid, LeafKind::Rich(item))) => {
			if let Some(value) =
				parse_body(cur, &typeid, Ctx { place: Place::RichRaw, ..ctx })
			{
				Some(value)
			} else {
				parse_any(cur, ctx)
			}
		}
		None => skip_value(cur),
	}
}

fn parse_base(cur: &mut Cursor, typeid: &TypeId, ctx: Ctx) -> Option<Value> {
	let metadata = directiveless_meta(cur, ctx.scope);
	if cur.test(UnitComment) {
		if matches!(ctx.place, Place::CompoundItem | Place::MapKey) {
			cur.skip_until(|cur| {
				(cur.test(Comma) || cur.test(Equal))
					|| cur.peek().is_some_and(|token| token.is_block_closer())
			});
		} else {
			cur.expected("a value");
			cur.skip();
			skip_value(cur);
		}
		return None;
	}

	if (ctx.place == Place::MapKey && cur.test_next(Equal, 1))
		&& let Some(key) = cur.try_ident()
	{
		return Some(Value::Str(key.val.into()));
	}
	if ctx.place == Place::Optional && cur.try_symbol(KwNone) {
		return Some(Value::None);
	}

	let specified =
		try_parse_typespec(cur, ctx.scope, true, &mut |_, _| Continue(Metadata::new()));
	let (typeid, ignore) = specified.as_ref().map_or((typeid, false), |(spec, span)| {
		if !spec.is(typeid) {
			let (exp, got) = (typeid.display(ctx.prov), spec.display(ctx.prov));
			cur.error(format!("expected `{exp}`, got `{got}`"), *span);
			(spec, true)
		} else {
			(spec, false)
		}
	});
	parse_body(cur, typeid, ctx).filter(|_| !ignore)
}
