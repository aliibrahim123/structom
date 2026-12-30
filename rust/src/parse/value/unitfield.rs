use alloc_crate::{format, string::String};
use core::{fmt::Write, str::FromStr};

use crate::{
	decl::{
		items::{ItemId, builtin_name},
		rich::UnitField,
	},
	parse::{
		Span,
		lex::{
			str_cursor::StrCursor,
			token_cursor::*,
			tokenize::{parse_float_base, parse_int_base},
			tokens::{Token, TokenKind},
		},
		value::{Ctx, Error, expected},
	},
	utils::StrExt,
	value::{Float, Int, Uint, Value},
};

struct ValueOverflow;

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
		if !cur.is_end() {
			cur.skip()
		};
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
	*cur_unit += index + 1;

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
			let max = def.max().filter(|_| !first).map(|max| max.as_f64().unwrap());
			if nb == 0.
				|| def.min().is_some_and(|min| nb < min.as_f64().unwrap())
				|| max.is_some_and(|max| nb > max)
			{
				let mut msg = format!(
					"float `{src}` is out of range for `{unit}`, valid range is "
				);
				if let Some(min) = def.min() {
					msg.write_fmt(format_args!("`{}`", min.as_f64().unwrap())).unwrap()
				}
				msg.push_str("..");
				if let Some(max) = max {
					msg.write_fmt(format_args!("`{max}`")).unwrap()
				}
				cur.error(msg, span);
				return Ok(());
			}
			let nb = nb.mul_add(def.mult().as_f64().unwrap(), acc.as_f64());
			match acc {
				#[cfg(feature = "f16")]
				#[rustfmt::skip]
				Float::F16(acc) if let nb = half::f16::from_f64(nb) && nb.is_finite() => {
					*acc = nb
				},
				Float::F32(acc) if (nb as f32).is_finite() => *acc = nb as f32,
				Float::F64(acc) if nb.is_finite() => *acc = nb,
				_ => return Err(ValueOverflow),
			}
		}
		_ => unreachable!(),
	};
	Ok(())
}
pub(super) fn parse_unitfield(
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
		#[cfg(not(feature = "f16"))]
		ItemId::F16 => Value::Float(Float::F32(0.)),
		ItemId::F32 => Value::Float(Float::F32(0.)),
		ItemId::F64 => Value::Float(Float::F64(0.)),
		ItemId::BINT | ItemId::DEC => return Ok(Value::Str(str.val.into())),
		_ => unreachable!(),
	};
	cur.skip_ws();
	'zero: {
		let start = cur.off;
		if unitfield.allow_zero && cur.try_char('0') {
			while cur.try_char('0') {}
			if cur.test('.') {
				cur.rewind(start);
				break 'zero;
			}
			cur.skip_ws();
			if !cur.is_end() {
				cur.error(
					format!("expected end of input in `{}` value", target()),
					Span::new(cur.off, cur.slice.len()),
				);
			}
			return Ok(acc);
		}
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
