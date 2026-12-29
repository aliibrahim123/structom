use core::fmt::Write;
use core::{ops::ControlFlow::Continue, str::FromStr};

#[cfg(feature = "rich-unitfield")]
use crate::decl::rich::UnitField;
#[cfg(feature = "rich-bitfield")]
use crate::decl::rich::{BitField, BitFieldTarget, BitFieldType};
use crate::parse::ValueAnnot;
use crate::parse::lex::tokenize::parse_int_base;
use crate::parse::typespec::{skip_typeid, try_parse_typespec};
use crate::value::Annotated;
use crate::{
	decl::{
		DeclProv,
		items::{
			Body, DeclFileBuilder, Field, FieldId, Fields, ItemId, TypeId, Union,
			builtin_name,
		},
		private::{
			COLOR_RAW_TYPEID, DEC_RAW_TYPEID, DUR_RAW_TYPEID, INST_RAW_TYPEID,
			private_file,
		},
		provider::LocalScope,
		rich::{Form, Metadata, RichNotation},
	},
	parse::{
		Span,
		head::Scope,
		lex::{
			str_cursor::StrCursor,
			token_cursor::*,
			tokenize::parse_float_base,
			tokens::{Block, FloatKind, IntBase, Token, TokenKind},
		},
		meta::{directiveless_meta, skip_metadata},
	},
	utils::StrExt,
	value::{Bint, Color, Dec, Dur, Float, Inst, Int, Struct, Uint, Uuid, Value},
};
use alloc_crate::prelude::v1::vec;
use alloc_crate::{
	borrow::Cow,
	boxed::Box,
	format,
	string::{String, ToString},
	vec::Vec,
};
#[cfg(feature = "rich-dec")]
pub use bigdecimal::BigDecimal;
use gramex::str::{dec, hex};
#[cfg(feature = "rich-bint")]
pub use num_bigint::BigInt;

pub fn parse_value(
	cur: &mut Cursor, typeid: &TypeId, scope: &Scope, prov: &dyn DeclProv,
) -> Value {
	parse_entry(cur, typeid, Ctx { scope, prov, place: Place::Normal })
		.unwrap_or_default()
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
	while skip_typeid(cur) || cur.try_symbol(Dot) && cur.try_ident().is_some() {}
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
fn parse_list(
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
fn parse_byte(cur: &mut StrCursor) -> Option<u8> {
	let dg1 = cur.eat(hex).ok()?.to_digit(16).unwrap() as u8;
	let dg2 = cur.eat(hex).ok()?.to_digit(16).unwrap() as u8;
	Some(dg1 << 4 | dg2)
}
fn parse_uuid(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	let uuid = if cur.test(Bytes) | cur.test(BracketOpen) {
		parse_list(cur, &TypeId::U8, Some(16), ctx)?
			.into_type::<[u8; 16]>()
			.ok_or(Error::InvalidValue)?
	} else if let Some(str) = cur.try_str() {
		let mut cur = cur.enter_str(&str);
		let mut uuid = [0u8; 16];
		for (i, byte) in uuid.iter_mut().enumerate() {
			*byte = parse_byte(&mut cur).ok_or(Error::InvalidValue)?;
			if matches!(i, 3 | 5 | 7 | 9) {
				_ = cur.eat('-');
			}
		}
		if !cur.is_end() {
			cur.error(
				"expected end of input in `uuid` value".into(),
				Span::new(cur.off, cur.slice.len()),
			);
		}
		uuid
	} else {
		return expected(cur, "`uuid` value", ctx.place);
	};
	Ok(Value::Uuid(Uuid(uuid)))
}
fn parse_color(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(BraceOpen) {
		let raw = parse_builtin(cur, &COLOR_RAW_TYPEID, ctx)?;
		let mut raw = raw.into_struct().unwrap();
		let color = Color {
			r: raw.take_field(FieldId(0)).unwrap().as_u8().unwrap_or(0),
			g: raw.take_field(FieldId(1)).unwrap().as_u8().unwrap_or(0),
			b: raw.take_field(FieldId(2)).unwrap().as_u8().unwrap_or(0),
			a: raw.take_field(FieldId(3)).unwrap().as_u8().unwrap_or(0),
		};
		Ok(Value::Color(color))
	} else if let Some(str) = cur.try_str() {
		let mut cur = cur.enter_str(&str);
		_ = cur.eat('#');
		let r = parse_byte(&mut cur).ok_or(Error::InvalidValue)?;
		let g = parse_byte(&mut cur).ok_or(Error::InvalidValue)?;
		let b = parse_byte(&mut cur).ok_or(Error::InvalidValue)?;
		let a = if cur.test(hex) {
			parse_byte(&mut cur).ok_or(Error::InvalidValue)?
		} else {
			255
		};
		if !cur.is_end() {
			cur.error(
				"expected end of input in `color` value".into(),
				Span::new(cur.off, cur.slice.len()),
			);
		}
		Ok(Value::Color(Color { r, g, b, a }))
	} else {
		expected(cur, "`color` value", ctx.place)
	}
}
fn parse_bint(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(Bytes) | cur.test(BracketOpen) {
		let value = parse_list(cur, &TypeId::U8, None, ctx)?;
		Ok(Value::Bint(Bint(value.try_into().unwrap())))
	} else if let Some(str) = cur.try_str() {
		#[cfg(feature = "rich-bint")]
		return {
			let mut cur = cur.enter_str(&str);
			let start = cur.off;
			let Some(TokenKind::Int { base, has_dash, .. }) =
				parse_int_base(&mut cur, None)
			else {
				return Err(Error::InvalidValue);
			};
			let raw = &cur.slice[start..cur.off].remove_all("_", has_dash);
			let nb = BigInt::parse_bytes(raw.as_bytes(), base.as_nb()).unwrap();
			if !cur.is_end() {
				cur.error(
					"expected end of input in `bint` value".into(),
					Span::new(cur.off, cur.slice.len()),
				);
			}
			Ok(Value::Bint(Bint(nb.to_signed_bytes_le())))
		};
		#[cfg(not(feature = "rich-bint"))]
		return Ok(Value::Str(str.val.into()));
	} else {
		expected(cur, "`bint` value", ctx.place)
	}
}

fn parse_dec(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(BraceOpen) {
		let raw = parse_builtin(cur, &DEC_RAW_TYPEID, ctx)?;
		let mut raw = raw.into_struct().unwrap();
		let value = Dec {
			exp: raw.take_field(FieldId(0)).unwrap().as_i32().unwrap_or(0),
			mant: raw.take_field(FieldId(1)).unwrap().into_bint().unwrap_or_default(),
		};
		Ok(Value::Dec(Box::new(value)))
	} else if let Some(str) = cur.try_str() {
		#[cfg(feature = "rich-dec")]
		return {
			let mut cur = cur.enter_str(&str);
			let start = cur.off;
			let Some(TokenKind::Float { has_dash, .. }) =
				parse_float_base(&mut cur, None)
			else {
				return Err(Error::InvalidValue);
			};
			let raw = &cur.slice[start..cur.off].remove_all("_", has_dash);
			let Some((exp, mant)) = BigDecimal::from_str(&raw).ok().and_then(|nb| {
				let (mant, scale) = nb.into_bigint_and_exponent();
				Some((
					scale.checked_neg().and_then(|e| i32::try_from(e).ok())?,
					Bint(mant.to_signed_bytes_le()),
				))
			}) else {
				cur.error(format!("invalid `dec` value `{str}`"), str.span);
				return Err(Error::InvalidValue);
			};
			if !cur.is_end() {
				cur.error(
					"expected end of input in `dec` value".into(),
					Span::new(cur.off, cur.slice.len()),
				);
			}
			Ok(Value::Dec(Box::new(Dec { exp, mant })))
		};
		#[cfg(not(feature = "rich-dec"))]
		return Ok(Value::Str(str.val.into()));
	} else {
		expected(cur, "`dec` value", ctx.place)
	}
}

#[cfg(feature = "rich-inst")]
mod parse_inst {
	pub use super::*;
	fn parse_dec(cur: &mut StrCursor) -> Option<u8> {
		cur.eat(dec).ok().map(|n| n.to_digit(10).unwrap() as u8)
	}
	fn parse_2dg(cur: &mut StrCursor, min: i64, max: i64, kind: &str) -> Option<i64> {
		let start = cur.off;
		let dg1 = parse_dec(cur)? as i64;
		let dg2 = parse_dec(cur)? as i64;
		let nb = dg1 * 10 + dg2;
		if nb > max || nb < min {
			cur.error(
				format!("{kind} `{nb}` is out of range, valid range `{min}..{max}`"),
				Span::new(start, cur.off),
			);
			return None;
		}
		Some(nb)
	}
	const SEC_PER_DAY: i64 = 24 * SEC_PER_HR;
	const SEC_PER_HR: i64 = 60 * SEC_PER_MIN;
	const SEC_PER_MIN: i64 = 60;
	fn parse_hr_min(cur: &mut StrCursor) -> Option<i64> {
		let hour = parse_2dg(cur, 0, 23, "hour")?;
		cur.eat(':').ok()?;
		let minute = parse_2dg(cur, 0, 59, "minute")?;
		Some(hour * SEC_PER_HR + minute * SEC_PER_MIN)
	}
	fn is_leap(year: i64) -> bool {
		year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
	}
	fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
		let year = year - (month <= 2) as i64;
		let era = year.div_euclid(400);
		let yoe = year - era * 400;
		let mp = if month > 2 { month - 3 } else { month + 9 };
		let doy = (153 * mp + 2) / 5 + day - 1;
		let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
		era * 146_097 + doe - 719_468
	}
	pub fn parse(cur: &mut StrCursor) -> Option<Inst> {
		let year_neg = cur.try_char('-');
		let year_exp = year_neg || cur.try_char('+');
		let mut year = 0;
		for _ in 0..4 {
			year = year * 10 + parse_dec(cur)? as i64
		}
		if year_exp {
			for _ in 4..11 {
				let Some(dg) = cur.try_eat(dec) else { break };
				year = (dg.to_digit(10).unwrap() as i64) + year * 10;
			}
		}
		year = if year_neg { -year } else { year };

		cur.eat('-').ok()?;
		let month = parse_2dg(cur, 1, 12, "month")?;
		cur.eat('-').ok()?;
		let day_max = match month {
			2 => 28 + is_leap(year) as i64,
			4 | 6 | 9 | 11 => 30,
			_ => 31,
		};
		let day = parse_2dg(cur, 1, day_max, "day")?;
		let days = days_from_civil(year, month, day);

		if !cur.try_char('T') && !cur.try_char('t') && !cur.try_char(' ') {
			cur.expected(["`T`", "`t`", "` `"]);
			return None;
		}

		let hr_min = parse_hr_min(cur)?;
		cur.eat(':').ok()?;
		let sec = parse_2dg(cur, 0, 59, "second")?;

		let nanos = if cur.try_char('.') {
			const P10: [u32; 9] =
				[100_000_000, 10_000_000, 1_000_000, 100_000, 10_000, 1_000, 100, 10, 1];
			let mut res = parse_dec(cur)? as u32 * P10[0];
			for i in 1..9 {
				let Some(dg) = cur.try_eat(dec) else { break };
				res += dg.to_digit(10).unwrap() * P10[i]
			}
			res
		} else {
			0
		};

		let offset = if cur.try_char('Z') || cur.try_char('z') {
			0
		} else if cur.try_char('+') {
			parse_hr_min(cur)?
		} else if cur.try_char('-') {
			-parse_hr_min(cur)?
		} else {
			cur.expected(["`Z`", "`z`", "`+`", "`-`"]);
			return None;
		};

		Some(Inst { secs: days * SEC_PER_DAY + hr_min + sec - offset, nanos })
	}
}
fn parse_inst(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(BraceOpen) {
		let raw = parse_builtin(cur, &INST_RAW_TYPEID, ctx)?;
		let mut raw = raw.into_struct().unwrap();
		let inst = Inst {
			secs: raw.take_field(FieldId(0)).unwrap().as_i64().unwrap_or(0),
			nanos: raw.take_field(FieldId(1)).unwrap().as_u32().unwrap_or(0),
		};
		Ok(Value::Inst(inst))
	} else if let Some(str) = cur.try_str() {
		#[cfg(feature = "rich-inst")]
		return {
			let mut cur = cur.enter_str(&str);
			let Some(inst) = parse_inst::parse(&mut cur) else {
				return Err(Error::InvalidValue);
			};
			if !cur.is_end() {
				cur.error(
					"expected end of input in `inst` value".into(),
					Span::new(cur.off, cur.slice.len()),
				);
			}
			Ok(Value::Inst(inst))
		};
		#[cfg(not(feature = "rich-inst"))]
		return Ok(Value::Str(str.val.into()));
	} else {
		expected(cur, "`inst` value", ctx.place)
	}
}
fn parse_dur(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(Int) {
		let Some(dur) = cur.int(&"`i64` value", 0, i64::MAX as u64) else {
			return Err(Error::InvalidValue);
		};
		Ok(Value::Dur(Dur(dur.0 as i64)))
	} else if cur.test(StrTk) {
		#[cfg(feature = "rich-dur")]
		return {
			let item = private_file().item_by_id(DUR_RAW_TYPEID.item()).unwrap();
			let unitfield = item.rich_notation().as_unitfield().unwrap();
			parse_unitfield(cur, unitfield, &|| "dur".into(), ctx)
		};
		#[cfg(not(feature = "rich-dur"))]
		return Ok(Value::Str(cur.str().unwrap().val.into()));
	} else {
		expected(cur, "`dur` value", ctx.place)
	}
}
fn parse_any(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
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
fn parse_builtin(cur: &mut Cursor, typeid: &TypeId, ctx: Ctx) -> Result<Value, Error> {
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
	cur: &mut Cursor, fields: &Fields, target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	if !cur.test(BraceOpen) && !(fields.tree().is_some() && cur.test(BracketOpen)) {
		let exp = format!("`{}` value", target());
		return expected(cur, &exp, ctx.place);
	}
	let mut struct_ = Struct::for_(fields);
	let mut spec_required = 0;
	let start = cur.span_here();

	cur.try_delim_list::<(), ()>(Block::Brace, |cur| {
		if cur.try_symbol(UnitComment) {
			cur.try_ident();
			cur.try_symbol(Equal);
			skip_metadata(cur);
			_ = skip_value(cur);
			return Some(());
		}
		let Some(name) = cur.ident() else { return None };
		let Some(field) = fields.field_by_name(name.val) else {
			let msg = format!("`{}` doesnt contains \"{name}\" field", target());
			cur.error(msg, name.span);
			return None;
		};

		_ = cur.eat(Equal);
		let place = if field.is_optional() { Place::Optional } else { Place::Normal };
		if let Ok(value) = parse_entry(cur, field.typeid(), Ctx { place, ..ctx }) {
			add_field(cur, &mut struct_, field, value, name.span, &mut spec_required);
		}
		Some(())
	});

	if let Some(children) = fields.tree()
		&& cur.test(BracketOpen)
	{
		let params = children.typeid().params();
		let start = cur.span_here();
		let list = parse_list(cur, &params[0], params.get(1).map(|t| t.item().0), ctx);
		let span = start.join(cur.prev().span);
		add_field(cur, &mut struct_, children, list.unwrap(), span, &mut spec_required);
	}

	if fields.required() != spec_required {
		cur.error(
			"not all required fields are specified".into(),
			start.join(cur.prev().span),
		);
	}

	Ok(Value::Struct(struct_))
}

#[cfg(feature = "rich-bitfield")]
fn write_bit_field(base: &mut Value, value: u64, offset: u16) {
	match base {
		Value::Uint(Uint::U8(base)) => *base |= (value << offset) as u8,
		Value::Uint(Uint::U16(base)) => *base |= (value << offset) as u16,
		Value::Uint(Uint::U32(base)) => *base |= (value << offset) as u32,
		Value::Uint(Uint::U64(base)) => *base |= value << offset,
		Value::Bytes(bytes) => {
			let mut ind = (offset / 8) as usize;
			bytes[ind] |= (value << offset % 8) as u8;
			let mut rem = value >> (8 - offset % 8);
			while rem != 0 {
				ind += 1;
				bytes[ind] |= rem as u8;
				rem >>= 8;
			}
		}
		_ => unreachable!(),
	}
}
#[cfg(feature = "rich-bitfield")]
fn get_bit_field(value: &Value, offset: u16) -> bool {
	match value {
		Value::Uint(Uint::U8(base)) => *base >> offset & 1 == 1,
		Value::Uint(Uint::U16(base)) => *base >> offset & 1 == 1,
		Value::Uint(Uint::U32(base)) => *base >> offset & 1 == 1,
		Value::Uint(Uint::U64(base)) => *base >> offset & 1 == 1,
		Value::Bytes(bytes) => bytes[offset as usize / 8] >> offset % 8 & 1 == 1,
		_ => unreachable!(),
	}
}
#[cfg(feature = "rich-bitfield")]
fn parse_bitfield_value(
	cur: &mut Cursor, offset: u16, type_: &BitFieldType, base: &mut Value,
	specified: &mut Value, ctx: Ctx,
) {
	let value = match type_ {
		BitFieldType::Atomic(size) => {
			let kind = core::fmt::from_fn(|f| write!(f, "`{size}` bit field"));
			let max =
				if size.get() == 64 { u64::MAX } else { 2u64.pow(size.get() as u32) - 1 };
			let Some(nb) = cur.int(&kind, 0, max) else { return };
			nb.0
		}
		BitFieldType::Typed(typeid) => {
			let Some(item) =
				ctx.prov.get_file(typeid.ns()).and_then(|f| f.item_by_id(typeid.item))
			else {
				cur.error(
					format!("unresolved type `{}`", typeid.display(ctx.prov)),
					cur.span_here(),
				);
				return;
			};
			let bitfield = item.rich_notation().as_bitfield().unwrap();
			parse_entry_typespec(cur, typeid, ctx);
			if let Some(union) = item.as_union() {
				_ = cur.eat(Dot);
				let Some(var) = cur.ident() else { return };
				let Some(def) = union.variant_by_name(var.val) else {
					let msg = format!(
						"union `{}` doesnt contains \"{var}\" variant`",
						typeid.display(ctx.prov)
					);
					cur.error(msg, var.span);
					return;
				};
				def.tag().value() as u64
			} else {
				let target = || typeid.display(ctx.prov).to_string();
				parse_bitfield_struct(
					cur, bitfield, offset, base, specified, &target, ctx,
				);
				return;
			}
		}
	};
	write_bit_field(specified, 1, offset);
	write_bit_field(base, value, offset);
}
#[cfg(feature = "rich-bitfield")]
fn parse_bitfield_struct(
	cur: &mut Cursor, bitfield: &BitField, offset: u16, value: &mut Value,
	specified: &mut Value, target: &dyn Fn() -> String, ctx: Ctx,
) {
	let start = cur.span_here();
	cur.delim_list::<(), ()>(Block::Brace, |cur| {
		let Some(field) = cur.ident() else { return None };
		let Some(def) = bitfield.field_by_name(field.val) else {
			cur.error(
				format!("`{}` doesnt contain \"{field}\" field", target()),
				field.span,
			);
			return Some(());
		};
		let offset = offset + def.offset();
		if get_bit_field(value, offset) {
			cur.error(format!("field \"{field}\" specified multiple times"), field.span);
		} else {
			parse_bitfield_value(cur, offset, def.type_(), value, specified, ctx);
		}
		Some(())
	});
	if bitfield.fields_iter().any(|f| !get_bit_field(specified, offset + f.offset())) {
		cur.error("not all fields are specified".into(), start.join(cur.prev().span));
	}
}
#[cfg(feature = "rich-bitfield")]
fn parse_bitfield(
	cur: &mut Cursor, bitfield: &BitField, target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	if !cur.test(BraceOpen) {
		return expected(cur, &format!("`{}` value", target()), ctx.place);
	}
	let mut value = match (bitfield.target, bitfield.size()) {
		(BitFieldTarget::Uint, 8) => Value::Uint(Uint::U8(0)),
		(BitFieldTarget::Uint, 16) => Value::Uint(Uint::U16(0)),
		(BitFieldTarget::Uint, 32) => Value::Uint(Uint::U32(0)),
		(BitFieldTarget::Uint, 64) => Value::Uint(Uint::U64(0)),
		(BitFieldTarget::Arr, n) => Value::Bytes(vec![0; n as usize / 8]),
		(BitFieldTarget::Union, _) => {
			return expected(cur, &format!("`{}` value", target()), ctx.place);
		}
		_ => unreachable!(),
	};
	let mut specified = value.clone();
	parse_bitfield_struct(cur, bitfield, 0, &mut value, &mut specified, target, ctx);
	Ok(value)
}

#[cfg(any(feature = "rich-unitfield", feature = "rich-dur"))]
struct ValueOverflow;

#[cfg(any(feature = "rich-unitfield", feature = "rich-dur"))]
fn parse_unitfield_number(
	cur: &mut StrCursor, unitfield: &UnitField, acc: &mut Value, cur_unit: &mut usize,
) -> Result<(), ValueOverflow> {
	while cur.try_char('-') {
		cur.error(
			"unitfields numbers can not be negative".into(),
			Span::point(cur.off - 1),
		);
		cur.skip_ws();
	}
	let start = cur.off;
	let nb_kind = match acc {
		Value::Int(_) | Value::Uint(_) => parse_int_base(cur, None),
		Value::Float(_) => parse_float_base(cur, None),
		_ => unreachable!(),
	};
	if cur.off == start {
		cur.skip();
		return Ok(());
	}
	let Some(nb_kind) = nb_kind else { return Ok(()) };
	let nb_token = Token { kind: nb_kind, span: Span::new(start, cur.off) };
	let first = *cur_unit == 0;

	let Some(unit) = cur.eat_ident() else { return Ok(()) };
	let span = nb_token.span.join(Span::point(cur.off));
	cur.skip_ws();
	let mut units = unitfield.units()[*cur_unit..].iter().enumerate();
	let (index, def) = match units.find(|(_, def)| def.names().contains(unit.val)) {
		Some(res) => res,
		None if unitfield.unit_by_name(unit.val).is_some() => {
			cur.error(format!("unit \"{unit}\" is out of decleration order"), unit.span);
			return Ok(());
		}
		None => {
			cur.error(format!("unit \"{unit}\" is not defined"), unit.span);
			return Ok(());
		}
	};
	*cur_unit = index + 1;

	match acc {
		Value::Uint(_) | Value::Int(_) => {
			use crate::parse::lex::literal;

			let max = match unitfield.unit_type {
				ItemId::U8 => u8::MAX as u64,
				ItemId::U16 => u16::MAX as u64,
				ItemId::U32 => u32::MAX as u64,
				ItemId::U64 => u64::MAX,
				ItemId::I8 => i8::MAX as u64,
				ItemId::I16 => i16::MAX as u64,
				ItemId::I32 => i32::MAX as u64,
				ItemId::I64 => i64::MAX as u64,
				_ => unreachable!(),
			};
			let Some(nb) = literal::parse_int(
				nb_token,
				&format!("unit `{unit}` value"),
				def.min().map_or(1, |value| value.as_u64().unwrap()) as i64,
				def.max().filter(|_| !first).map_or(max, |value| value.as_u64().unwrap()),
				cur,
			) else {
				return Ok(());
			};
			let Some(sum) =
				nb.0.checked_mul(def.mult().as_u64().unwrap())
					.and_then(|v| v.checked_add(acc.as_u64().unwrap()))
					.filter(|&v| v <= max)
			else {
				return Err(ValueOverflow);
			};
			match acc {
				Value::Uint(Uint::U8(v)) => *v = sum as u8,
				Value::Uint(Uint::U16(v)) => *v = sum as u16,
				Value::Uint(Uint::U32(v)) => *v = sum as u32,
				Value::Uint(Uint::U64(v)) => *v = sum,
				Value::Int(Int::I8(v)) => *v = sum as i8,
				Value::Int(Int::I16(v)) => *v = sum as i16,
				Value::Int(Int::I32(v)) => *v = sum as i32,
				Value::Int(Int::I64(v)) => *v = sum as i64,
				_ => unreachable!(),
			}
		}
		Value::Float(acc) => {
			let TokenKind::Float { has_dash, .. } = nb_token.kind else { unreachable!() };
			let src = &cur.slice[nb_token.span.start()..nb_token.span.end()];
			let Ok(nb) = f64::from_str(&src.remove_all("_", has_dash)) else {
				cur.error(format!("invalid unit `{unit}` float value `{src}`"), span);
				return Ok(());
			};
			if nb == 0.
				|| def.min().is_some_and(|min| nb < min.as_f64().unwrap())
				|| def.max().is_some_and(|max| nb > max.as_f64().unwrap())
			{
				let mut msg = format!(
					"float `{src}` is out of range for `{unit}`, valid range is "
				);
				if let Some(min) = def.min() {
					msg.write_fmt(format_args!("`{}`", min.as_f64().unwrap())).unwrap()
				}
				msg.push_str("..");
				if let Some(max) = def.max() {
					msg.write_fmt(format_args!("`{}`", max.as_f64().unwrap())).unwrap()
				}
				cur.error(msg, span);
				return Ok(());
			}
			let nb = nb.mul_add(def.mult().as_f64().unwrap(), acc.as_f64());
			match acc {
				#[cfg(feature = "f16")]
				Float::F16(acc)
					if let nb = half::f16::from_f64(nb)
						&& nb.is_finite() =>
				{
					*acc = nb
				}
				Float::F32(acc) if (nb as f32).is_finite() => *acc = nb as f32,
				Float::F64(acc) if nb.is_finite() => *acc = nb,
				_ => return Err(ValueOverflow),
			}
		}
		_ => unreachable!(),
	};
	Ok(())
}
#[cfg(any(feature = "rich-unitfield", feature = "rich-dur"))]
fn parse_unitfield(
	cur: &mut Cursor, unitfield: &UnitField, target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	let Some(str) = cur.try_str() else {
		let exp = format!("`{}` value", target());
		return expected(cur, &exp, ctx.place);
	};
	let unit_type = unitfield.unit_type;
	let mut cur = cur.enter_str(&str);
	let mut acc = match unit_type {
		ItemId::U8 => Value::Uint(Uint::U8(0)),
		ItemId::U16 => Value::Uint(Uint::U16(0)),
		ItemId::U32 => Value::Uint(Uint::U32(0)),
		ItemId::U64 => Value::Uint(Uint::U64(0)),
		ItemId::I8 => Value::Int(Int::I8(0)),
		ItemId::I16 => Value::Int(Int::I16(0)),
		ItemId::I32 => Value::Int(Int::I32(0)),
		ItemId::I64 => Value::Int(Int::I64(0)),
		#[cfg(feature = "f16")]
		ItemId::F16 => Value::Float(Float::F16(half::f16::ZERO)),
		ItemId::F32 => Value::Float(Float::F32(0.)),
		ItemId::F64 => Value::Float(Float::F64(0.)),
		ItemId::BINT | ItemId::DEC => return Ok(Value::Str(str.val.into())),
		_ => unreachable!(),
	};
	cur.skip_ws();
	if unitfield.allow_zero && cur.try_char('0') {
		cur.skip_ws();
		if !cur.is_end() {
			cur.error(
				format!("expected end of input in `{}` value", target()),
				Span::new(cur.off, cur.slice.len()),
			);
		}
		return Ok(acc);
	}
	let is_neg = cur.try_char('-');
	if is_neg && acc.is_uint() {
		cur.error(
			format!("`{}` unitfield can not be negative", builtin_name(unit_type)),
			Span::point(cur.off - 1),
		);
	}
	cur.skip_ws();

	let mut cur_unit = 0;
	while !cur.is_end() {
		if parse_unitfield_number(&mut cur, unitfield, &mut acc, &mut cur_unit).is_err() {
			cur.error(
				format!("`{str}` value overflow `{}` unitfield", builtin_name(unit_type)),
				str.span,
			);
			return Err(Error::InvalidValue);
		}
	}
	if is_neg {
		match &mut acc {
			Value::Int(Int::I8(acc)) => *acc = -*acc,
			Value::Int(Int::I16(acc)) => *acc = -*acc,
			Value::Int(Int::I32(acc)) => *acc = -*acc,
			Value::Int(Int::I64(acc)) => *acc = -*acc,
			#[cfg(feature = "f16")]
			Value::Float(Float::F16(acc)) => *acc = -*acc,
			Value::Float(Float::F32(acc)) => *acc = -*acc,
			Value::Float(Float::F64(acc)) => *acc = -*acc,
			_ => {}
		}
	}
	Ok(acc)
}
fn parse_rich(
	cur: &mut Cursor, rich_notation: &RichNotation, value: Result<Value, Error>,
	target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	match value {
		Ok(value) => Ok(value),
		Err(Error::InvalidValue) => Err(Error::InvalidValue),
		Err(_) => match rich_notation.form() {
			#[cfg(feature = "rich-bitfield")]
			Some(Form::BitField(bitfield)) => parse_bitfield(cur, bitfield, target, ctx),
			#[cfg(feature = "rich-unitfield")]
			Some(Form::UnitField(bitfield)) => parse_unitfield(cur, bitfield, target, ctx),
			Some(Form::Reader(reader)) => {
				let start = cur.span_here();
				reader.call(parse_any(cur, ctx)?).map_err(|err| {
					let msg =
						format!("while parsing through `{}` reader: {err}", target());
					cur.error(msg, start.join(cur.prev().span));
					Error::InvalidValue
				})
			}
			_ => parse_any(cur, ctx),
		},
	}
}
fn parse_body(
	cur: &mut Cursor, body: &Body, rich_notation: &RichNotation, typeid: &TypeId,
	target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	let new_ctx =
		if rich_notation.is_rich() { ctx.with_place(Place::RichRaw) } else { ctx };
	let value = match body {
		Body::Fields(fields) => parse_fields(cur, fields, target, new_ctx),
		Body::Tagged(inner) => {
			parse_base(cur, &inner.resolve_params(typeid.params()), new_ctx)
		}
	};
	if rich_notation.is_rich() {
		parse_rich(cur, rich_notation, value, target, ctx)
	} else {
		value
	}
}
fn parse_variant(
	cur: &mut Cursor, union: &Union, typeid: &TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	let Some(name) = cur.ident() else { return skip_value(cur) };
	let Some(var) = union.variant_by_name(name.val) else {
		let msg = format!(
			"union `{}` doesnt contains \"{name}\" variant`",
			typeid.display(ctx.prov)
		);
		cur.error(msg, name.span);
		_ = skip_value(cur);
		return Err(Error::InvalidValue);
	};

	if let Some(body) = var.body() {
		let target = || format!("{}.{}", typeid.display(ctx.prov), var.name());
		parse_body(cur, body, var.rich_notation(), typeid, &target, ctx)
	} else {
		Ok(Value::None)
	}
	.map(|value| Value::variant(var.tag(), value))
}
fn parse_base<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	let prov = ctx.prov;
	if typeid.is_builtin() {
		parse_builtin(cur, typeid, ctx)
	} else {
		let target = || typeid.display(ctx.prov).to_string();
		let Some(item) =
			prov.get_file(typeid.ns()).and_then(|file| file.item_by_id(typeid.item()))
		else {
			return unresolved_type(cur, typeid, ctx);
		};
		let rich_not = item.rich_notation();
		if let Some(body) = item.as_struct() {
			parse_body(cur, body, rich_not, typeid, &target, ctx)
		} else if let Some(union) = item.as_union() {
			let dot = cur.eat(Dot).is_ok();
			if !dot && rich_not.is_rich() {
				return parse_rich(cur, rich_not, Err(Error::MismatchType), &target, ctx);
			}
			parse_variant(cur, union, typeid, ctx)
		} else {
			cur.error(
				format!("item `{}` is reserved", typeid.display(prov)),
				cur.span_here(),
			);
			_ = skip_value(cur);
			return Err(Error::InvalidValue);
		}
	}
}

fn parse_entry_typespec<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, ctx: Ctx,
) -> (Cow<'a, TypeId>, bool) {
	parse_typespec(cur, ctx.scope).map_or(
		(Cow::Borrowed(typeid), false),
		|(spec, span)| {
			if !spec.is(typeid) {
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
	let metadata = directiveless_meta(cur, ctx.scope);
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

	if (ctx.place == Place::MapKey && cur.test_next(Equal, 1))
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
