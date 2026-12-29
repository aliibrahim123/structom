use core::fmt::{self};

use alloc_crate::{
	boxed::Box,
	fmt::{Display, Write},
	format,
	string::String,
	vec::Vec,
};
use gramex::result::{MatchError, MatchErrorKind};

use crate::parse::lex::tokens::{Source, Span};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParseError {
	full: Box<str>,
	span: Span,
	msg_len: u32,
	file_len: u32,
}
impl ParseError {
	pub(crate) fn from_match_error<'src>(
		err: &MatchError, src: &Source, end_span: Span,
		found: impl Fn(&mut String) -> Span,
	) -> Self {
		let (msg, span) = match &err.kind {
			MatchErrorKind::MisMatch(expected) => {
				let mut msg = format!("expected {expected}, found ");
				let span = found(&mut msg);
				(msg, span)
			}
			MatchErrorKind::InComplete(expected) => {
				(format!("incomplete input, expected {expected}"), end_span)
			}
			_ => unreachable!(),
		};
		Self::new(msg, span, src)
	}
	pub(crate) fn new(mut msg: String, span: Span, src: &Source) -> Self {
		let msg_len = msg.len() as _;
		msg.push_str(MSG_FILE_SEP);
		msg.push_str(src.path);

		if span.is_point() {
			let (line, col) = src.pos_of(span.start());
			write!(msg, ":{line}:{col}",).unwrap();
		} else if span != Span::EMPTY {
			let (start_line, start_col) = src.pos_of(span.start());
			let (end_line, end_col) = src.pos_of(span.end());
			write!(msg, ":{start_line}:{start_col}-{end_line}:{end_col}",).unwrap();
		}
		Self { full: msg.into_boxed_str(), span, msg_len, file_len: src.path.len() as _ }
	}
	pub fn msg(&self) -> &str {
		&self.full[..self.msg_len as usize]
	}
	pub fn span(&self) -> Span {
		self.span
	}
	pub fn file(&self) -> &str {
		let file_start = self.msg_len as usize + MSG_FILE_SEP.len();
		&self.full[file_start..file_start + self.file_len as usize]
	}
}
const MSG_FILE_SEP: &str = "\n  --> ";
impl Display for ParseError {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}", self.full)
	}
}
impl core::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct ParseResult<T> {
	result: T,
	errors: Vec<ParseError>,
}

impl<T> ParseResult<T> {
	pub(crate) fn new(result: T, errors: Vec<ParseError>) -> Self {
		Self { result, errors }
	}

	pub fn is_ok(&self) -> bool {
		self.errors.is_empty()
	}
	pub fn is_err(&self) -> bool {
		!self.errors.is_empty()
	}
	pub fn recovered(&self) -> &T {
		&self.result
	}
	pub fn errors(&self) -> &[ParseError] {
		&self.errors
	}

	pub fn ok(self) -> Option<T> {
		self.errors.is_empty().then_some(self.result)
	}
	pub fn err(self) -> Option<Vec<ParseError>> {
		(!self.errors.is_empty()).then_some(self.errors)
	}
	pub fn into_result(self) -> Result<T, Vec<ParseError>> {
		match self.errors.is_empty() {
			true => Ok(self.result),
			false => Err(self.errors),
		}
	}
	pub fn into_parts(self) -> (T, Vec<ParseError>) {
		(self.result, self.errors)
	}

	pub fn map<U>(self, fun: impl FnOnce(T) -> U) -> ParseResult<U> {
		ParseResult { result: fun(self.result), errors: self.errors }
	}
	pub fn unwrap(self) -> T {
		self.ok().unwrap()
	}
}
impl<T> From<ParseResult<T>> for Result<T, Vec<ParseError>> {
	fn from(value: ParseResult<T>) -> Self {
		value.into_result()
	}
}
