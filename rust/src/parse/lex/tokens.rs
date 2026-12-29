use alloc_crate::vec::Vec;

use crate::utils::OnceBox;

#[derive(Debug)]
pub(crate) struct Source<'a> {
	pub(crate) str: &'a str,
	pub(crate) path: &'a str,
	pub(crate) line_poses: OnceBox<Vec<usize>>,
}
impl Source<'_> {
	pub(crate) fn new<'a>(str: &'a str, path: &'a str) -> Source<'a> {
		Source { str, path, line_poses: OnceBox::new() }
	}
	pub(crate) fn source_of(&self, span: Span) -> &str {
		&self.str[span.start()..span.end()]
	}
	fn init_line_poses(&self) -> Vec<usize> {
		self.str.match_indices('\n').map(|(ind, _)| ind).collect()
	}
	pub(crate) fn pos_of(&self, ind: usize) -> (usize, usize) {
		let Source { str: src, line_poses, .. } = self;
		let line_poses = line_poses.get_or_init(|| self.init_line_poses());
		let nl_before = line_poses.partition_point(|&p| p < ind);
		if nl_before == 0 {
			(1, src[..ind].chars().count() + 1)
		} else {
			(nl_before + 1, src[line_poses[nl_before - 1]..ind].chars().count())
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct Span {
	#[cfg(not(feature = "large-span"))]
	pub(crate) start: u32,
	#[cfg(not(feature = "large-span"))]
	pub(crate) end: u32,
	#[cfg(feature = "large-span")]
	pub(crate) start: u64,
	#[cfg(feature = "large-span")]
	pub(crate) end: u64,
}

impl Span {
	pub const EMPTY: Span = Span { start: 0, end: 0 };
	pub(crate) fn new(start: usize, end: usize) -> Self {
		Self { start: start as _, end: end as _ }
	}
	pub fn start(&self) -> usize {
		self.start as usize
	}
	pub fn end(&self) -> usize {
		self.end as usize
	}
	pub fn is_point(&self) -> bool {
		self.start + 1 == self.end
	}
	pub(crate) fn join(&self, other: Span) -> Span {
		Self::new(self.start().min(other.start()), self.end().max(other.end()))
	}
	pub fn point(pos: usize) -> Self {
		Self::new(pos, pos + 1)
	}
	pub fn len(&self) -> usize {
		(self.end - self.start) as usize
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IntBase {
	Dec,
	Bin,
	Hex,
}
impl IntBase {
	pub(crate) fn as_nb(self) -> u32 {
		match self {
			Self::Dec => 10,
			Self::Bin => 2,
			Self::Hex => 16,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sign {
	None,
	Pos,
	Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FloatKind {
	Normal,
	PosInf,
	NegInf,
	Nan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StrKind {
	Normal,
	Multiline,
}

macro_rules! token_kinds {
	{$($name:ident $({$($fields:tt)*})?),+} => {
		#[derive(Debug, Clone, Copy, PartialEq, Eq)]
		pub(crate) enum TokenKind {
			$($name $({$($fields)*})?,)+
		}
		#[derive(Debug, Clone, Copy, PartialEq, Eq)]
		pub(crate) enum TokenTag {
			$($name,)+
		}
		impl TokenKind {
			pub(crate) fn tag(self) -> TokenTag {
				match self {
					$(TokenKind::$name {..} => TokenTag::$name,)+
				}
			}
		}
	};
}

token_kinds! {
	Ident,
	StrTk { kind: StrKind, unterminated: bool },
	Bytes { unterminated: bool },
	Int { sign: Sign, base: IntBase, has_dash: bool },
	Float { kind: FloatKind, has_dash: bool },

	KwTrue,
	KwFalse,
	KwStruct,
	KwUnion,
	KwNone,

	BraceOpen { close_off: Option<u32> },
	BracketOpen { close_off: Option<u32> },
	ParenOpen { close_off: Option<u32> },
	AngleOpen { close_off: Option<u32> },

	BraceClose,
	BracketClose,
	ParenClose,
	AngleClose,

	Comma,
	Colon,
	Dot,
	Question,
	Equal,
	Hash,
	At,
	Bang,

	UnitComment,

	Dummy
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
	pub kind: TokenKind,
	pub span: Span,
}
impl Token {
	pub(crate) const DUMMY: Token = Token { kind: TokenKind::Dummy, span: Span::EMPTY };
	pub(crate) fn is_block_opener(&self) -> Option<Block> {
		match self.kind {
			TokenKind::ParenOpen { .. } => Some(Block::Paren),
			TokenKind::BraceOpen { .. } => Some(Block::Brace),
			TokenKind::BracketOpen { .. } => Some(Block::Bracket),
			TokenKind::AngleOpen { .. } => Some(Block::Angle),
			_ => None,
		}
	}
	pub(crate) fn is_block_closer(&self) -> bool {
		match self.kind {
			TokenKind::ParenClose => true,
			TokenKind::BraceClose => true,
			TokenKind::BracketClose => true,
			TokenKind::AngleClose => true,
			_ => false,
		}
	}
	pub(crate) fn set_close_off(&mut self, off: Option<usize>) {
		let off = off.map(|v| v.try_into().ok()).flatten();
		match &mut self.kind {
			TokenKind::ParenOpen { close_off } => *close_off = off,
			TokenKind::BraceOpen { close_off } => *close_off = off,
			TokenKind::BracketOpen { close_off } => *close_off = off,
			TokenKind::AngleOpen { close_off } => *close_off = off,
			_ => {}
		}
	}
	pub(crate) fn get_close_off(self) -> Option<u32> {
		match self.kind {
			TokenKind::ParenOpen { close_off } => close_off,
			TokenKind::BraceOpen { close_off } => close_off,
			TokenKind::BracketOpen { close_off } => close_off,
			TokenKind::AngleOpen { close_off } => close_off,
			_ => None,
		}
	}
}
#[derive(Debug, PartialEq, Clone)]
pub(crate) struct Tokens(pub Vec<Token>);
impl gramex::MatchAble for Tokens {
	type Slice<'src> = &'src Tokens;
	type Token<'src> = &'src Token;
	fn len(&self) -> usize {
		self.0.len()
	}
	fn get_token<'src>(&'src self, off: usize) -> Option<&'src Token> {
		self.0.get(off)
	}
	fn slice<'src>(
		&'src self, _: ::core::ops::Range<usize>,
	) -> Option<Self::Slice<'src>> {
		unreachable!()
	}
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
	Brace,
	Bracket,
	Paren,
	Angle,
}
impl Block {
	pub(crate) fn delims(&self) -> (char, char) {
		match self {
			Block::Brace => ('{', '}'),
			Block::Bracket => ('[', ']'),
			Block::Paren => ('(', ')'),
			Block::Angle => ('<', '>'),
		}
	}
	pub(crate) fn end(&self) -> TokenKind {
		match self {
			Block::Brace => TokenKind::BraceClose,
			Block::Bracket => TokenKind::BracketClose,
			Block::Paren => TokenKind::ParenClose,
			Block::Angle => TokenKind::AngleClose,
		}
	}
	pub(crate) fn delim_tags(self) -> (TokenTag, TokenTag) {
		match self {
			Block::Paren => (TokenTag::ParenOpen, TokenTag::ParenClose),
			Block::Bracket => (TokenTag::BracketOpen, TokenTag::BracketClose),
			Block::Brace => (TokenTag::BraceOpen, TokenTag::BraceClose),
			Block::Angle => (TokenTag::AngleOpen, TokenTag::AngleClose),
		}
	}
}
