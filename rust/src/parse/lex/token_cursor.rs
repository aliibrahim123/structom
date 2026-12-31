use core::fmt::Display;

use alloc_crate::{borrow::Cow, fmt::Write, string::String, vec::Vec};
use gramex::{
	MatchAble, Matcher, Mode,
	result::{Expected, MatchError, MatchResult},
};

use crate::{
	parse::{
		ParseError, ParseOptions, SchemeStrictness, Span, ValueAnnot,
		lex::{
			literal::{Str, parse_int, resolve_str_multiline, resolve_str_normal},
			str_cursor::{Ident, StrCursor},
			tokens::{Block, Source, StrKind, Token, TokenKind, TokenTag, Tokens},
		},
	},
	utils::VecLike,
};
pub(crate) use TokenTag::*;
pub(crate) use gramex::cursor::Cursor as _;

pub(crate) struct Cursor<'src, 'other> {
	pub(crate) tokens: &'src Tokens,
	pub(crate) off: usize,
	pub(crate) src: &'src Source<'src>,
	pub(crate) options: ParseOptions,
	pub(crate) errors: &'other mut Vec<ParseError>,
}
impl<'src, 'other> Cursor<'src, 'other> {
	pub(crate) fn new(
		tokens: &'src Tokens, src: &'src Source<'src>, options: ParseOptions,
		errors: &'other mut Vec<ParseError>,
	) -> Self {
		Self { tokens, src, off: 0, options, errors }
	}
}
impl<'src> gramex::cursor::Cursor<'src> for Cursor<'src, '_> {
	type MatchAble = Tokens;
	type Error = ();
	fn input(&self) -> &'src Self::MatchAble {
		self.tokens
	}
	fn off(&self) -> usize {
		self.off
	}
	fn off_mut(&mut self) -> &mut usize {
		&mut self.off
	}
	#[cold]
	fn map_error(&mut self, err: gramex::result::MatchError) -> Self::Error {
		let err = ParseError::from_match_error(&err, self.src, Span::EMPTY, |buf| {
			let token = self.tokens.0[err.off];
			let found = self.src.source_of(token.span);
			_ = match token.kind {
				TokenKind::StrTk { .. } if found.len() > 32 => {
					write!(buf, "a string")
				}
				TokenKind::Bytes { .. } if found.len() > 32 => {
					write!(buf, "a byte string")
				}
				_ => write!(buf, "`{found}`"),
			};
			token.span
		});
		self.errors.push(err);
	}
	fn skip(&mut self) {
		if let Some(block) = self.peek().and_then(|token| token.is_block_opener()) {
			self.skip_block(block);
		} else {
			self.off += 1;
		}
	}
}
impl<'src> Cursor<'src, '_> {
	pub(crate) fn prev(&self) -> Token {
		match self.off.checked_sub(1) {
			Some(off) => self.tokens.0[off],
			None => Token { kind: TokenKind::Dummy, span: Span::EMPTY },
		}
	}
	pub(crate) fn span_here(&self) -> Span {
		self.peek().map_or(Span::EMPTY, |t| t.span)
	}
	pub(crate) fn try_symbol(&mut self, matcher: impl Matcher<Tokens>) -> bool {
		self.try_eat(matcher).is_some()
	}
	pub(crate) fn test_next(&self, matcher: impl Matcher<Tokens>, next: usize) -> bool {
		matcher.test(self.input(), &mut (self.off + next))
	}
	pub(crate) fn ident(&mut self) -> Option<Ident<'src>> {
		let span = self.eat(Ident).ok()?.span;
		Some(Ident { val: self.src.source_of(span), span })
	}
	pub(crate) fn try_ident(&mut self) -> Option<Ident<'src>> {
		let span = self.try_eat(Ident)?.span;
		Some(Ident { val: self.src.source_of(span), span })
	}
	pub(crate) fn try_ident_kw(&mut self, name: &str) -> bool {
		let matches = self.peek().is_some_and(|token| {
			token.kind == TokenKind::Ident && self.src.source_of(token.span) == name
		});
		matches.then(|| self.skip());
		matches
	}
	pub(crate) fn try_str(&mut self) -> Option<Str<'src>> {
		let Some(&Token { kind: TokenKind::StrTk { kind, unterminated }, span }) =
			self.peek()
		else {
			return None;
		};
		self.skip();
		match kind {
			StrKind::Normal => Some(resolve_str_normal(self, span, unterminated)),
			StrKind::Multiline => Some(resolve_str_multiline(self, span, unterminated)),
		}
	}
	pub(crate) fn str(&mut self) -> Option<Str<'src>> {
		self.try_str().or_else(|| {
			self.expected("a string");
			None
		})
	}
	pub(crate) fn enter_str<'cur>(
		&'cur mut self, str: &'cur Str,
	) -> StrCursor<'cur, 'cur> {
		let Self { src, errors, .. } = self;
		match &str.val {
			Cow::Borrowed(_) => {
				let range = src.str.substr_range(&str.val).unwrap();
				StrCursor::new(src, Some(Span::new(range.start, range.end)), errors)
			}
			Cow::Owned(val) => StrCursor::new_resolved(src, val, str.span, errors),
		}
	}
	pub(crate) fn try_int(
		&mut self, kind: &dyn Display, min: i64, max: u64,
	) -> Option<(u64, bool, Span)> {
		self.try_eat(Int).and_then(|token| parse_int(token, kind, min, max, self))
	}
	pub(crate) fn int(
		&mut self, kind: &dyn Display, min: i64, max: u64,
	) -> Option<(u64, bool, Span)> {
		self.eat(Int).ok().and_then(|token| parse_int(token, kind, min, max, self))
	}
	pub(crate) fn comma_unless_end(&mut self) {
		if !self.try_symbol(Comma) && !self.peek().is_some_and(|t| t.is_block_closer()) {
			self.expected(Comma.expected());
		}
	}
	pub(crate) fn skip_block(&mut self, block: Block) -> bool {
		let (open, close) = block.delim_tags();
		let Some(close_off) = self.try_eat(open).map(Token::get_close_off) else {
			return false;
		};
		if let Some(close_off) = close_off {
			self.off += close_off as usize;
			return true;
		}
		let mut depth = 1;
		while depth > 0 {
			if let Some(closed_off) = self.try_eat(open).map(Token::get_close_off) {
				match closed_off {
					Some(closed_off) => self.off += closed_off as usize,
					None => depth += 1,
				}
			} else if self.try_symbol(close) {
				depth -= 1;
			} else if self.is_end() {
				panic!();
			} else {
				self.skip();
			}
		}
		true
	}
	pub(crate) fn skip_until(&mut self, fun: impl Fn(&mut Self) -> bool) {
		while !fun(self) && !self.is_end() {
			self.skip();
		}
	}
	pub(crate) fn delim_list<T, V: VecLike<T> + Default>(
		&mut self, block: Block, item: impl FnMut(&mut Self) -> Option<T>,
	) -> V {
		let (open, _) = block.delim_tags();
		if !self.test(open) {
			self.expected(open.expected());
			return V::default();
		}
		self.try_delim_list(block, item).unwrap()
	}
	pub(crate) fn try_delim_list<T, V: VecLike<T> + Default>(
		&mut self, block: Block, mut item: impl FnMut(&mut Self) -> Option<T>,
	) -> Option<V> {
		let (open, close) = block.delim_tags();
		let mut items = V::default();
		if !self.try_symbol(open) {
			return None;
		}
		while !self.try_symbol(close) {
			if self.is_end() {
				panic!();
			}
			if let Some(item) = item(self) {
				items.push(item);
				if !(self.try_symbol(Comma) || self.test(close)) {
					self.expected(Comma.expected())
				}
			} else {
				self.skip_until(|cur| cur.try_symbol(Comma) || cur.test(close));
			}
		}
		Some(items)
	}
	pub(crate) fn try_delim<T>(
		&mut self, block: Block, mut item: impl FnMut(&mut Self) -> Option<T>,
	) -> Option<T> {
		let (open, close) = block.delim_tags();
		self.try_eat(open)?;
		let item = item(self);
		if self.eat(close).is_err() {
			self.skip_until(|cur| cur.try_symbol(close));
		}
		item
	}
	pub(crate) fn delim<T>(
		&mut self, block: Block, mut item: impl FnMut(&mut Self) -> Option<T>,
	) -> Option<T> {
		let (open, close) = block.delim_tags();
		self.eat(open).ok()?;
		let item = item(self);
		if self.eat(close).is_err() {
			self.skip_until(|cur| cur.try_symbol(close));
		}
		item
	}
	pub(crate) fn with_builtin_opts<T>(&mut self, fun: impl FnOnce(&mut Self) -> T) -> T {
		let prev_opts = self.options.clone();
		self.options.value_annot = ValueAnnot::NONE;
		self.options.schema_strictness = SchemeStrictness::STRICT;
		let res = fun(self);
		self.options = prev_opts;
		res
	}
	#[cold]
	pub(crate) fn expected(&mut self, expected: impl Into<Expected>) {
		_ = <Self as gramex::cursor::Cursor>::expected::<()>(self, expected);
	}
	#[cold]
	pub(crate) fn error(&mut self, msg: String, span: Span) {
		self.errors.push(ParseError::new(msg, span, self.src));
	}
}

impl<'slice> Matcher<Tokens> for TokenTag {
	type Capture<'src> = Token;
	fn do_match<'src, M: Mode>(
		&self, matched: &'src Tokens, off: &mut usize,
	) -> MatchResult<Self::Capture<'src>, M> {
		if let Some(&token) = matched.0.get(*off).filter(|v| v.kind.tag() == *self) {
			*off += 1;
			Ok(M::wrap_success(token))
		} else {
			M::err(|| MatchError::expected(self.expected(), *off == matched.len(), *off))
		}
	}
	fn expected(&self) -> Expected {
		Expected::from(match self {
			TokenTag::Ident => "an identifier",
			TokenTag::StrTk { .. } => "a string",
			TokenTag::Bytes { .. } => "a byte string",
			TokenTag::Int { .. } => "an integer",
			TokenTag::Float { .. } => "a float",

			TokenTag::KwFalse => "`false`",
			TokenTag::KwTrue => "`true`",
			TokenTag::KwStruct => "`struct`",
			TokenTag::KwUnion => "`union`",
			TokenTag::KwNone => "`none`",

			TokenTag::BraceOpen { .. } => "`{`",
			TokenTag::BracketOpen { .. } => "`[`",
			TokenTag::ParenOpen { .. } => "`(`",
			TokenTag::AngleOpen { .. } => "`<`",

			TokenTag::BraceClose => "`}`",
			TokenTag::BracketClose => "`]`",
			TokenTag::ParenClose => "`)`",
			TokenTag::AngleClose => "`>`",

			TokenTag::Comma => "`,`",
			TokenTag::Colon => "`:`",
			TokenTag::Dot => "`.`",
			TokenTag::Question => "`?`",
			TokenTag::Equal => "`=`",
			TokenTag::Hash => "`#`",
			TokenTag::At => "`@`",
			TokenTag::Bang => "`!`",

			TokenTag::UnitComment => "`/-`",
			TokenTag::Dummy => "",
		})
	}
}
