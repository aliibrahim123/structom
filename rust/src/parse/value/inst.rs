use crate::{
	decl::{items::FieldId, private::INST_RAW_TYPEID},
	parse::{
		lex::{str_cursor::StrCursor, token_cursor::*, tokens::Span},
		value::{Ctx, Error, builtin::parse_builtin, expected},
	},
	value::{Inst, Value},
};
use alloc_crate::format;
use gramex::str::dec;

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
pub(super) fn parse_str(cur: &mut StrCursor) -> Option<Inst> {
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

pub(super) fn parse_inst(cur: &mut Cursor, ctx: Ctx) -> Result<Value, Error> {
	if cur.test(BraceOpen) {
		let start = cur.span_here();
		let raw =
			cur.with_builtin_opts(|cur| parse_builtin(cur, &INST_RAW_TYPEID, ctx))?;
		let mut raw = raw.into_struct().unwrap();
		let secs = raw.take_field(FieldId(0)).map(|v| v.as_i64()).flatten().unwrap_or(0);
		let nanos = raw.take_field(FieldId(1)).map(|v| v.as_u32()).flatten().unwrap_or(0);
		let Some(inst) = Inst::new(secs, nanos) else {
			let msg = format!(
				"number `{nanos}` is out of range for `inst.nanos`, valid range is `0`..`999999999`"
			);
			cur.error(msg, start.join(cur.prev().span));
			return Err(Error::InvalidValue);
		};
		Ok(Value::Inst(inst))
	} else if let Some(str) = cur.try_str() {
		#[cfg(feature = "rich-inst")]
		return {
			let mut cur = cur.enter_str(&str);
			let Some(inst) = parse_str(&mut cur) else {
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
