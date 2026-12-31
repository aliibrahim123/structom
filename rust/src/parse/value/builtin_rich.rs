use crate::{
	decl::{
		items::{FieldId, TypeId},
		private::{COLOR_RAW_TYPEID, DEC_RAW_TYPEID, DUR_RAW_TYPEID, private_file},
	},
	parse::{
		lex::{
			token_cursor::*,
			tokenize::{parse_float_base, parse_int_base},
			tokens::{IntBase, Sign, Span, TokenKind},
		},
		value::{
			Ctx, Error,
			builtin::{parse_builtin, parse_byte, parse_list},
			expected,
		},
	},
	utils::StrExt,
	value::{Bint, Color, Dec, Dur, Uuid, Value},
};
use alloc_crate::{boxed::Box, format};
use gramex::str::hex;

pub(super) fn parse_uuid(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	let uuid = if cur.test(Bytes) | cur.test(BracketOpen) {
		cur.with_builtin_opts(|cur| parse_list(cur, &TypeId::U8, Some(16), ctx))?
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
pub(super) fn parse_color(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(BraceOpen) {
		let raw =
			cur.with_builtin_opts(|cur| parse_builtin(cur, &COLOR_RAW_TYPEID, ctx))?;
		let mut raw = raw.into_struct().unwrap();
		let color = Color {
			r: raw.take_field(FieldId(0)).map(|v| v.as_u8()).flatten().unwrap_or(0),
			g: raw.take_field(FieldId(1)).map(|v| v.as_u8()).flatten().unwrap_or(0),
			b: raw.take_field(FieldId(2)).map(|v| v.as_u8()).flatten().unwrap_or(0),
			a: raw.take_field(FieldId(3)).map(|v| v.as_u8()).flatten().unwrap_or(0),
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
pub(super) fn parse_bint(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(Bytes) | cur.test(BracketOpen) {
		let value =
			cur.with_builtin_opts(|cur| parse_list(cur, &TypeId::U8, None, ctx))?;
		Ok(Value::Bint(Bint(value.try_into().map_err(|_| Error::InvalidValue)?)))
	} else if let Some(str) = cur.try_str() {
		#[cfg(feature = "rich-bint")]
		return {
			let mut cur = cur.enter_str(&str);
			let start = cur.off;
			let Some(TokenKind::Int { base, has_dash, sign }) =
				parse_int_base(&mut cur, None)
			else {
				return Err(Error::InvalidValue);
			};
			let skip = usize::from(sign != Sign::None)
				+ if base == IntBase::Dec { 0 } else { 2 };
			let raw = &cur.slice[start + skip..cur.off].remove_all("_", has_dash);
			let mut nb =
				num_bigint::BigInt::parse_bytes(raw.as_bytes(), base.as_nb()).unwrap();
			if sign == Sign::Neg {
				nb = -nb;
			}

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

pub(super) fn parse_dec(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(BraceOpen) {
		let raw =
			cur.with_builtin_opts(|cur| parse_builtin(cur, &DEC_RAW_TYPEID, ctx))?;
		let mut raw = raw.into_struct().unwrap();
		let mut value = Dec {
			exp: raw.take_field(FieldId(0)).map(|v| v.as_i32()).flatten().unwrap_or(0),
			mant: (raw.take_field(FieldId(1)).map(|v| v.into_bint()).flatten())
				.unwrap_or_default(),
		};
		#[cfg(feature = "rich-dec")]
		{
			let dec = bigdecimal::BigDecimal::from_bigint(
				bigdecimal::num_bigint::BigInt::from_signed_bytes_le(&value.mant.0),
				-(value.exp as i64),
			);
			let (mant, scale) = dec.normalized().into_bigint_and_exponent();
			value = Dec { exp: -scale as i32, mant: Bint(mant.to_signed_bytes_le()) };
		};
		Ok(Value::Dec(Box::new(value)))
	} else if let Some(str) = cur.try_str() {
		#[cfg(feature = "rich-dec")]
		return {
			use core::str::FromStr;

			let mut cur = cur.enter_str(&str);
			let start = cur.off;
			let Some(TokenKind::Float { has_dash, .. }) =
				parse_float_base(&mut cur, None)
			else {
				return Err(Error::InvalidValue);
			};
			let raw = &cur.slice[start..cur.off].remove_all("_", has_dash);
			let Some((exp, mant)) =
				bigdecimal::BigDecimal::from_str(&raw).ok().and_then(|nb| {
					let (mant, scale) = nb.normalized().into_bigint_and_exponent();
					Some((
						scale.checked_neg().and_then(|e| i32::try_from(e).ok())?,
						Bint(mant.to_signed_bytes_le()),
					))
				})
			else {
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

pub(super) fn parse_dur(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(Int) {
		let Some((mag, is_neg, _)) = cur.int(&"`i64` value", i64::MIN, i64::MAX as u64)
		else {
			return Err(Error::InvalidValue);
		};
		let value = if is_neg { mag.wrapping_neg() } else { mag };
		Ok(Value::Dur(Dur(value as i64)))
	} else if cur.test(StrTk) {
		#[cfg(feature = "rich-dur")]
		return {
			use crate::parse::value::unitfield::parse_unitfield;

			let item = private_file().item_by_id(DUR_RAW_TYPEID.item()).unwrap();
			let unitfield = item.rich_notation().as_unitfield().unwrap();
			let value = cur.with_builtin_opts(|cur| {
				parse_unitfield(cur, unitfield, &|| "dur".into(), ctx)
			})?;
			Ok(Value::Dur(Dur(value.as_i64().unwrap())))
		};
		#[cfg(not(feature = "rich-dur"))]
		return Ok(Value::Str(cur.str().unwrap().val.into()));
	} else {
		expected(cur, "`dur` value", ctx.place)
	}
}
