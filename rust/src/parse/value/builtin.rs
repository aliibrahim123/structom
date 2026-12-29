use core::str::FromStr;

use crate::{
	decl::{
		items::{ItemId, TypeId},
		private::private_file,
	},
	parse::{
		lex::{
			str_cursor::StrCursor,
			token_cursor::*,
			tokens::{Block, FloatKind, IntBase, Span, Token, TokenKind},
		},
		value::{
			ANY, Ctx, Error, Place,
			builtin_rich::{parse_bint, parse_color, parse_dec, parse_dur, parse_uuid},
			expected,
			inst::parse_inst,
			item::parse_fields,
			parse_base, parse_entry, parse_typespec, unresolved_type,
		},
	},
	utils::StrExt,
	value::{Float, Int, Uint, Value},
};
use alloc_crate::{format, string::ToString, vec::Vec};
use gramex::str::hex;

fn parse_none(cur: &mut Cursor) -> Result<Value, Error> {
	cur.try_symbol(KwNone);
	Ok(Value::None)
}
fn parse_bool(cur: &mut Cursor, place: Place) -> Result<Value, Error> {
	if cur.try_symbol(KwFalse) {
		Ok(Value::Bool(false))
	} else if cur.try_symbol(KwTrue) {
		Ok(Value::Bool(true))
	} else {
		expected(cur, "`bool` value", place)
	}
}

fn parse_int(cur: &mut Cursor, type_: ItemId, place: Place) -> Result<Value, Error> {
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
	let (mag, is_neg, _) = cur.try_int(&kind, min, max).ok_or(Error::InvalidValue)?;
	let signed = || if is_neg { mag.wrapping_neg() as i64 } else { mag as i64 };
	Ok(match type_ {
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

#[cfg(not(feature = "f16"))]
use f32 as F16;
#[cfg(feature = "f16")]
use half::f16 as F16;

fn parse_float(cur: &mut Cursor, type_: ItemId, place: Place) -> Result<Value, Error> {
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
	Ok(match (kind, type_) {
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
			let Ok(value) = f64::from_str(&src.remove_all("_", has_dash)) else {
				cur.error(format!("invalid {expected_value} `{src}`"), span);
				return Err(Error::InvalidValue);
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
fn parse_str(cur: &mut Cursor, place: Place) -> Result<Value, Error> {
	match cur.try_str() {
		Some(str) => Ok(Value::Str(str.val.into())),
		None => expected(cur, "`str` value", place),
	}
}
fn parse_byte_char(cur: &mut StrCursor) -> Option<u8> {
	loop {
		cur.skip_ws();
		if let Ok(dg) = cur.eat(hex) {
			return Some(dg.to_digit(16).unwrap() as u8);
		} else if cur.is_end() {
			return None;
		} else {
			cur.skip()
		}
	}
}
fn parse_bytes(cur: &mut Cursor, len: Option<u16>) -> Result<Value, Error> {
	let Ok(Token { kind: TokenKind::Bytes { unterminated }, span }) = cur.eat(Bytes)
	else {
		unreachable!()
	};
	let end = span.end() - if unterminated { 0 } else { 1 };
	let mut cur =
		StrCursor::new(cur.src, Some(Span::new(span.start() + 1, end)), cur.errors);
	let mut bytes = Vec::new();
	while let Some(dg1) = parse_byte_char(&mut cur)
		&& let Some(dg2) = parse_byte_char(&mut cur)
	{
		bytes.push(dg1 << 4 | dg2)
	}
	if let Some(len) = len {
		if bytes.len() != len as usize {
			cur.error(format!("expected `{len}` bytes, got `{}`", bytes.len()), span)
		}
		bytes.resize(len as usize, 0);
	}
	Ok(Value::Bytes(bytes))
}
fn parse_collection_item(cur: &mut Cursor, typeid: &TypeId, ctx: Ctx) -> Option<Value> {
	match parse_entry(cur, typeid, ctx) {
		Ok(value) => Some(value),
		Err(Error::InvalidValue | Error::MismatchType) => Some(Value::None),
		Err(_) => None,
	}
}
pub(super) fn parse_list(
	cur: &mut Cursor, item_id: &TypeId, len: Option<u16>, ctx: Ctx,
) -> Result<Value, Error> {
	if cur.test(Bytes) && item_id.is(&TypeId::U8) {
		return parse_bytes(cur, len);
	} else if !cur.test(BracketOpen) {
		let exp = format!("`list<{}>` value", item_id.display(ctx.prov));
		return expected(cur, &exp, ctx.place);
	}

	let start = cur.span_here();
	let mut items = cur.delim_list::<_, Vec<_>>(Block::Bracket, |cur| {
		parse_collection_item(cur, item_id, ctx.with_place(Place::CompoundItem))
	});
	if let Some(len) = len {
		if items.len() != len as usize {
			cur.error(
				format!("expected `{len}` items, got `{}`", items.len()),
				start.join(cur.prev().span),
			)
		}
		items.resize(len as usize, Value::None);
		Ok(Value::Arr(items.into_boxed_slice()))
	} else {
		Ok(Value::List(items))
	}
}
fn parse_map(
	cur: &mut Cursor, key_id: &TypeId, value_id: &TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	if !cur.test(BraceOpen) {
		let (key, value) = (key_id.display(ctx.prov), value_id.display(ctx.prov));
		return expected(cur, &format!("`map<{key}, {value}>` value"), ctx.place);
	}
	let items = cur.delim_list::<_, Vec<_>>(Block::Brace, |cur| {
		let key = parse_collection_item(cur, key_id, ctx.with_place(Place::MapKey));
		_ = cur.eat(Equal);
		let value = parse_collection_item(cur, value_id, ctx.with_place(Place::Normal));
		key.zip(value)
	});
	Ok(Value::Map(items.into_iter().collect()))
}
pub(super) fn parse_byte(cur: &mut StrCursor) -> Option<u8> {
	let dg1 = cur.eat(hex).ok()?.to_digit(16).unwrap() as u8;
	let dg2 = cur.eat(hex).ok()?.to_digit(16).unwrap() as u8;
	Some(dg1 << 4 | dg2)
}

pub(super) fn parse_any(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if let Some((typeid, _)) = parse_typespec(cur, ctx.scope) {
		parse_base(cur, &typeid, ctx)
	} else {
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
}
pub(crate) fn parse_builtin(
	cur: &mut Cursor, typeid: &TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	match typeid.item() {
		ItemId::NONE => parse_none(cur),
		ItemId::BOOL => parse_bool(cur, ctx.place),
		ItemId::ANY => parse_any(cur, ctx),
		ItemId::FAR => parse_base(cur, typeid.params().get(0).unwrap_or(ANY), ctx),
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
			let item = typeid.params().get(0).unwrap_or(ANY);
			parse_list(cur, item, None, ctx)
		}
		ItemId::ARR => {
			let (item, len) = typeid.arr_param().unwrap_or((ANY, 0));
			parse_list(cur, item, Some(len), ctx)
		}
		ItemId::INST => parse_inst(cur, ctx),
		ItemId::DUR => parse_dur(cur, ctx),
		ItemId::BINT => parse_bint(cur, ctx),
		ItemId::DEC => parse_dec(cur, ctx),
		ItemId::UUID => parse_uuid(cur, ctx),
		ItemId::COLOR => parse_color(cur, ctx),
		id if id.value() >= 0xf000
			&& let Some(item) = private_file().item_by_id(typeid.item()) =>
		{
			let fields = item.as_struct().unwrap().as_fields().unwrap();
			let target = || typeid.display(ctx.prov).to_string();
			parse_fields(cur, fields, &target, ctx)
		}
		_ => unresolved_type(cur, typeid, ctx),
	}
}
