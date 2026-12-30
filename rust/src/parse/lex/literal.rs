use core::fmt::Display;

use alloc_crate::{borrow::Cow, format, string::String};
use gramex::{cursor::Cursor as _, str::hex};

use crate::{
	parse::{
		Span,
		lex::{
			str_cursor::StrCursor,
			token_cursor::Cursor,
			tokenize::parse_digits,
			tokens::{IntBase, Sign, Source, Token, TokenKind},
		},
	},
	utils::StrExt,
};

#[derive(Debug, Clone)]
pub(crate) struct Str<'src> {
	pub(crate) val: Cow<'src, str>,
	pub(crate) span: Span,
}
impl Display for Str<'_> {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		f.write_str(&self.val)
	}
}

pub(crate) trait LocalCursor {
	fn text(&self) -> &str;
	fn error(&mut self, msg: String, span: Span);
}
impl LocalCursor for Cursor<'_, '_> {
	fn text(&self) -> &str {
		self.src.str
	}
	fn error(&mut self, msg: String, span: Span) {
		self.error(msg, span)
	}
}
impl LocalCursor for StrCursor<'_, '_> {
	fn text(&self) -> &str {
		self.slice
	}
	fn error(&mut self, msg: String, span: Span) {
		self.error(msg, span)
	}
}
pub(crate) fn parse_int(
	token: Token, kind: &dyn Display, min: i64, max: u64, cur: &mut impl LocalCursor,
) -> Option<(u64, bool, Span)> {
	let Token { kind: TokenKind::Int { base, has_dash, sign }, span } = token else {
		unreachable!()
	};
	let radix = match base {
		IntBase::Dec => 10,
		IntBase::Hex => 16,
		IntBase::Bin => 2,
	};

	let dg_start =
		if sign != Sign::None { 1 } else { 0 } + if base != IntBase::Dec { 2 } else { 0 };
	let digits =
		&cur.text()[span.start() + dg_start..span.end()].remove_all("_", has_dash);
	let is_neg = sign == Sign::Neg;

	let Some(mag) = u64::from_str_radix(digits, radix).ok().filter(|&mag| {
		if min >= 0 {
			!is_neg && mag >= min as u64 && mag <= max
		} else {
			if is_neg { mag <= min.unsigned_abs() } else { mag <= max }
		}
	}) else {
		let raw = &cur.text()[span.start()..span.end()];
		cur.error(
			format!(
				"number `{raw}` is out of range for {kind}, valid range is `{min}`..`{max}`"
			),
			token.span,
		);
		return None;
	};
	Some((mag, is_neg, span))
}

pub(crate) fn resolve_str_normal<'src>(
	cur: &mut Cursor<'src, '_>, span: Span, unterminated: bool,
) -> Str<'src> {
	let mut buf = None;
	let end = span.end() - if unterminated { 0 } else { 1 };
	let content_span = Span::new(span.start() + 1, end);
	let mut cur = StrCursor::new(cur.src, Some(content_span), cur.errors);
	resolve_escapes(&mut cur, &mut buf);
	match buf {
		Some(buf) => Str { val: Cow::Owned(buf), span },
		None => Str { val: Cow::Borrowed(cur.src.source_of(content_span)), span },
	}
}

pub(crate) fn resolve_str_multiline<'src>(
	cur: &mut Cursor<'src, '_>, span: Span, unterminated: bool,
) -> Str<'src> {
	let raw = cur.src.source_of(span);
	let body = &raw[3..raw.len() - if unterminated { 0 } else { 3 }];
	let trimmed = body.trim_end_matches([' ', '\t']);
	let indent = &body[trimmed.len()..];
	let trimmed =
		trimmed.trim_start_matches([' ', '\t']).trim_prefix("\n").trim_suffix("\n");

	let mut buf = Some(String::new());
	for (ind, line) in trimmed.split('\n').enumerate() {
		if ind != 0 {
			buf.as_mut().unwrap().push('\n')
		}
		let line = line.strip_prefix(indent).unwrap_or(line);
		let range = cur.src.str.substr_range(line).unwrap();
		let range = Some(Span::new(range.start, range.end));
		let mut cur = StrCursor::new(cur.src, range, cur.errors);
		resolve_escapes(&mut cur, &mut buf);
	}

	Str { val: Cow::Owned(buf.unwrap()), span }
}

fn parse_unicode_escape(cur: &mut StrCursor, start: usize) -> Result<char, ()> {
	cur.eat('{')?;
	let (dg_count, has_dash) = parse_digits(cur, hex);
	let code_end = cur.off;
	_ = cur.eat('}');
	let span = Span::new(start, cur.off);
	if !(1..=6).contains(&dg_count) {
		cur.error("unicode escape should contain 1..6 hex digits".into(), span);
		return Err(());
	}
	let code = cur.src.source_of(Span::new(start + 3, code_end));
	let code = u32::from_str_radix(&code.remove_all("_", has_dash), 16).unwrap();
	let Some(code) = char::from_u32(code) else {
		cur.error("invalid unicode escape".into(), span);
		return Err(());
	};
	Ok(code)
}
fn resolve_escapes(cur: &mut StrCursor, buf: &mut Option<String>) {
	let mut last_ind = cur.off;
	while cur.try_until('\\') {
		let start = cur.off - 1;
		let buf = buf.get_or_insert_default();
		buf.push_str(&cur.src.str[last_ind..cur.off - 1]);

		let char = match cur.try_eat_token() {
			Some('n') => Some('\n'),
			Some('t') => Some('\t'),
			Some('r') => Some('\r'),
			Some('\\') => Some('\\'),
			Some('"') => Some('"'),
			Some('u') => parse_unicode_escape(cur, start).ok(),
			Some(char) => {
				cur.error(
					format!("invalid escape code `\\{char}`"),
					Span::new(start, cur.off),
				);
				None
			}
			None => {
				cur.expected("an escape code");
				None
			}
		};
		char.inspect(|char| buf.push(*char));
		last_ind = cur.off;
	}
	if let Some(buf) = buf {
		buf.push_str(&cur.src.str[last_ind..cur.off]);
	}
}
