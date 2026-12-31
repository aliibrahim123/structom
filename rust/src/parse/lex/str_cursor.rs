use core::fmt::Display;

use alloc_crate::{fmt::Write, string::String, vec::Vec};
use gramex::{Matcher, result::Expected};

use crate::{
	parse::{ParseError, Span, lex::tokens::Source},
	utils::StrExt,
};

pub(crate) use gramex::cursor::Cursor as _;

#[derive(Debug, Clone)]
pub(crate) struct Ident<'src> {
	pub(crate) val: &'src str,
	pub(crate) span: Span,
}
impl Default for Ident<'_> {
	fn default() -> Self {
		Self { val: "_", span: Span::EMPTY }
	}
}
impl PartialEq<&str> for Ident<'_> {
	fn eq(&self, other: &&str) -> bool {
		self.val == *other
	}
}
impl Display for Ident<'_> {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		f.write_str(self.val)
	}
}

#[derive(Debug, Clone, Copy)]
enum ErrorSpan {
	Normal { end_span: Span },
	Whole(Span),
}
impl ErrorSpan {
	fn map(self, span: Span) -> Span {
		match self {
			ErrorSpan::Normal { .. } => span,
			ErrorSpan::Whole(span) => span,
		}
	}
}
#[derive(Debug)]
pub(crate) struct StrCursor<'src, 'err> {
	pub(crate) slice: &'src str,
	pub(crate) off: usize,
	pub(crate) src: &'src Source<'src>,
	pub(crate) errors: &'err mut Vec<ParseError>,
	error_span: ErrorSpan,
}
impl<'src> gramex::cursor::Cursor<'src> for StrCursor<'src, '_> {
	type MatchAble = str;
	type Error = ();

	fn input(&self) -> &'src str {
		self.slice
	}
	fn off(&self) -> usize {
		self.off
	}
	fn off_mut(&mut self) -> &mut usize {
		&mut self.off
	}
	#[cold]
	fn map_error(&mut self, err: gramex::result::MatchError) -> Self::Error {
		let end_span = match self.error_span {
			ErrorSpan::Normal { end_span: end } => end,
			ErrorSpan::Whole(span) => span,
		};
		let err = ParseError::from_match_error(&err, self.src, end_span, |buf| {
			let char = self.slice.char_at(err.off).unwrap();
			_ = write!(buf, "`{char}`");
			self.error_span.map(Span::new(err.off, err.off + char.len_utf8()))
		});
		self.errors.push(err);
	}
}
impl<'src> StrCursor<'src, '_> {
	pub(crate) fn new<'err>(
		src: &'src Source<'src>, range: Option<Span>, errors: &'err mut Vec<ParseError>,
	) -> StrCursor<'src, 'err> {
		let (slice, off, end_span) = match range {
			Some(range) => {
				(&src.str[..range.end()], range.start(), Span::point(range.end()))
			}
			None => (src.str, 0, Span::EMPTY),
		};
		StrCursor { slice, src, off, errors, error_span: ErrorSpan::Normal { end_span } }
	}
	pub(crate) fn new_resolved<'err>(
		src: &'src Source<'src>, resolved: &'src str, span: Span,
		errors: &'err mut Vec<ParseError>,
	) -> StrCursor<'src, 'err> {
		let error_span = ErrorSpan::Whole(span);
		StrCursor { slice: resolved, off: 0, src, errors, error_span }
	}
	pub(crate) fn try_char(&mut self, char: char) -> bool {
		self.try_eat(char).is_some()
	}
	pub(crate) fn test_next(&self, offset: isize, matcher: impl Matcher<str>) -> bool {
		let off = self.off as isize + offset;
		if off < 0 || !self.slice.is_char_boundary(off as usize) {
			return false;
		}
		matcher.test(self.slice, &mut (off as usize))
	}
	pub(crate) fn skip_ws(&mut self) {
		while matches!(self.peek(), Some(' ' | '\n' | '\t' | '\r')) {
			self.skip()
		}
	}
	pub(crate) fn try_until(&mut self, char: char) -> bool {
		let res = self.slice[self.off..].find(char);
		self.off = res.map_or(self.slice.len(), |i| self.off + i + char.len_utf8());
		res.is_some()
	}
	pub(crate) fn try_until_str(&mut self, chars: &str) -> bool {
		let res = self.slice[self.off..].find(chars);
		self.off = res.map_or(self.slice.len(), |i| self.off + i + chars.len());
		res.is_some()
	}
	pub(crate) fn eat_ident(&mut self) -> Option<Ident<'src>> {
		let res = self.try_ident();
		if res.is_none() {
			self.expected("an identifier");
		}
		res
	}
	pub(crate) fn try_ident(&mut self) -> Option<Ident<'src>> {
		let start = self.off;
		if !matches!(self.peek(), Some('a'..='z' | 'A'..='Z' | '_')) {
			return None;
		}
		let end = self.slice[self.off + 1..]
			.find(|c: char| !matches!(c, 'a'..='z' | 'A'..='Z' | '0'..='9' | '_'))
			.map_or(self.slice.len(), |i| self.off + i + 1);
		self.off = end;
		Some(Ident { val: &self.slice[start..end], span: Span::new(start, end) })
	}
	#[cold]
	pub(crate) fn expected(&mut self, expected: impl Into<Expected>) {
		_ = <Self as gramex::cursor::Cursor>::expected::<()>(self, expected);
	}
	#[cold]
	pub(crate) fn error(&mut self, msg: String, span: Span) {
		let span = self.error_span.map(span);
		self.errors.push(ParseError::new(msg, span, self.src));
	}
}
