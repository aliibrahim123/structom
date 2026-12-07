use core::ops::BitOrAssign;
use core::{fmt::Display, num::NonZeroUsize};

use crate::parse::head::Scope;
use crate::{
	decl::rich::Metadata,
	parse::{
		Span,
		base::{Directive, MetaContext, meta_loop, skip_metadata, try_directive},
		str_cursor::Ident,
		token_cursor::*,
		tokens::Block,
	},
	utils::IntFromStr,
};
use alloc_crate::format;

#[derive(Debug, Default)]
pub struct PostRichDirectives {
	#[cfg(feature = "rich-bitfield")]
	pub bitfield: Option<(Span, NonZeroUsize)>,
	#[cfg(feature = "rich-unitfield")]
	pub unitfield: Option<(Span, NonZeroUsize)>,
}
impl PostRichDirectives {
	pub fn is_some(&self) -> bool {
		let mut res = false;
		#[cfg(feature = "rich-bitfield")]
		res.bitor_assign(self.bitfield.is_some());
		#[cfg(feature = "rich-unitfield")]
		res.bitor_assign(self.unitfield.is_some());
		res
	}
}

#[derive(Debug, Default)]
pub struct Directives<'src, T: IntFromStr> {
	pub tag: Option<(T, Span)>,
	pub fixed: Option<Span>,
	pub tree: Option<(Ident<'src>, Span)>,
	pub rich: bool,
	pub default: Option<(Span, NonZeroUsize)>,
	pub post_rich: PostRichDirectives,
}
pub fn tag_only_meta(cur: &mut Cursor) -> Option<(u16, Span)> {
	let mut tag = None;
	loop {
		skip_metadata(cur);
		let start = cur.off;
		let skip = cur.try_symbol(UnitComment);
		if !cur.try_symbol(Hash) {
			cur.rewind(start);
			return tag;
		}
		if cur.test(Int) {
			tag = cur.try_int("item id").filter(|_| !skip).or(tag)
		} else {
			cur.try_ident();
			cur.skip_block(Block::Paren);
		}
	}
}
fn check_multiple_directive(cur: &mut Cursor, emit: bool, name: &str, span: Span) {
	if emit {
		let msg = format!("multiple {name} directives applied on the same item");
		cur.error(msg, span)
	}
}
fn arg_directive(
	cur: &mut Cursor, res: &mut Option<(Span, NonZeroUsize)>, name: &str, span: Span,
) {
	check_multiple_directive(cur, res.is_some(), name, span);
	if cur.test(ParenOpen) {
		*res = Some((span, NonZeroUsize::new(cur.off).unwrap()));
		cur.skip_block(Block::Paren);
	} else {
		cur.expected("`(`");
	}
}
pub fn get_metadata_tag<T: IntFromStr + Display>(
	cur: &mut Cursor, kind: &str, scope: &mut Scope,
) -> (Metadata, Option<(T, Span)>) {
	let mut metadata = Metadata::new();
	let mut tag = None;
	while let Some((dir, span)) =
		meta_loop(cur, MetaContext::Normal, &mut metadata, scope)
	{
		if dir == Directive::Tag {
			check_multiple_directive(cur, tag.is_some(), "tag", span);
			tag = cur.int(kind).or(tag);
		} else {
			dir.invalid_place(cur, span, true);
		}
	}
	(metadata, tag)
}

fn post_rich_directive(
	cur: &mut Cursor, dirs: &mut Directives<impl IntFromStr>, directive: Directive,
	span: Span,
) {
	dirs.rich = true;
	match directive {
		Directive::Bitfield => {
			#[cfg(feature = "rich-bitfield")]
			arg_directive(cur, &mut dirs.post_rich.bitfield, "`bitfield`", span);
			#[cfg(not(feature = "rich-bitfield"))]
			cur.skip_block(Block::Paren);
		}
		Directive::Unitfield => {
			#[cfg(feature = "rich-unitfield")]
			arg_directive(cur, &mut dirs.post_rich.unitfield, "`unitfield`", span);
			#[cfg(not(feature = "rich-unitfield"))]
			cur.skip_block(Block::Paren);
		}
		_ => unreachable!(),
	}
}

pub fn collect_directives<'src, T: IntFromStr + Display + Default>(
	cur: &mut Cursor<'src, '_>, tag_kind: &str, scope: &mut Scope,
) -> (Directives<'src, T>, Metadata) {
	let mut metadata = Metadata::new();
	let mut dirs = Directives::default();
	let mut rich_marker = false;
	let mut meta_ctx = MetaContext::Normal;
	while let Some((directive, span)) = meta_loop(cur, meta_ctx, &mut metadata, scope) {
		use Directive::*;
		match directive {
			Tag => {
				check_multiple_directive(cur, dirs.tag.is_some(), "tag", span);
				dirs.tag = cur.int(tag_kind).or(dirs.tag);
			}
			Fixed => {
				check_multiple_directive(cur, dirs.fixed.is_some(), "`fixed`", span);
				dirs.fixed = Some(span);
			}
			Default => arg_directive(cur, &mut dirs.default, "`default`", span),
			Tree => {
				check_multiple_directive(cur, dirs.tree.is_some(), "`tree`", span);
				dirs.tree = cur
					.delim(Block::Paren, |cur| cur.ident().map(|f| (f, span)))
					.or(dirs.tree);
			}
			Rich => {
				check_multiple_directive(cur, rich_marker, "`rich`", span);
				dirs.rich = true;
				rich_marker = true;
				meta_ctx = MetaContext::RichItem;
			}
			Bitfield | Unitfield => post_rich_directive(cur, &mut dirs, directive, span),
			_ => directive.invalid_place(cur, span, true),
		}
	}
	(dirs, metadata)
}
pub fn report_directives(cur: &mut Cursor) {
	while let Some((directive, span)) = {
		skip_metadata(cur);
		try_directive(cur, MetaContext::Normal)
	} {
		directive.invalid_place(cur, span, true);
	}
}
