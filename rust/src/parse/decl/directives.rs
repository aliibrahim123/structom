use core::num::NonZeroUsize;
use core::ops::BitOrAssign;

use crate::parse::head::Scope;
use crate::{
	decl::rich::Metadata,
	parse::{
		Span,
		lex::{str_cursor::Ident, token_cursor::*, tokens::Block},
		meta::{Directive, MetaContext, meta_loop, skip_metadata, try_directive},
	},
};
use alloc_crate::format;

#[derive(Debug, Default)]
pub(super) struct PostRichDirectives {
	#[cfg(feature = "rich-bitfield")]
	pub(super) bitfield: Option<(Span, NonZeroUsize)>,
	#[cfg(feature = "rich-unitfield")]
	pub(super) unitfield: Option<(Span, NonZeroUsize)>,
}
impl PostRichDirectives {
	pub(super) fn is_some(&self) -> bool {
		let mut res = false;
		#[cfg(feature = "rich-bitfield")]
		res.bitor_assign(self.bitfield.is_some());
		#[cfg(feature = "rich-unitfield")]
		res.bitor_assign(self.unitfield.is_some());
		res
	}
}

#[derive(Debug, Default)]
pub(super) struct Directives<'src> {
	pub(super) tag: Option<(u64, Span)>,
	pub(super) fixed: Option<Span>,
	pub(super) tree: Option<(Ident<'src>, Span)>,
	pub(super) rich: bool,
	pub(super) default: Option<(Span, NonZeroUsize)>,
	pub(super) post_rich: PostRichDirectives,
}
pub(super) fn tag_only_meta(cur: &mut Cursor) -> Option<(u16, Span)> {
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
			if let Some((mag, _, span)) = cur.try_int(&"item id", 0, u16::MAX as u64) {
				tag = (!skip).then_some((mag as u16, span)).or(tag)
			}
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
pub(super) fn get_metadata_tag(
	cur: &mut Cursor, kind: &str,
) -> (Metadata, Option<(u16, Span)>) {
	let mut metadata = Metadata::new();
	let mut tag = None;
	let do_meta = cur.options.decl_annot.metadata();
	while let Some((dir, span)) =
		meta_loop(cur, MetaContext::Normal, do_meta.then_some(&mut metadata))
	{
		if dir == Directive::Tag {
			check_multiple_directive(cur, tag.is_some(), "tag", span);
			if let Some((mag, _, span)) = cur.try_int(&kind, 0, u16::MAX as u64) {
				tag = Some((mag as u16, span))
			}
		} else {
			dir.invalid_place(cur, span, true);
		}
	}
	(metadata, tag)
}

fn post_rich_directive(
	cur: &mut Cursor, dirs: &mut Directives, directive: Directive, span: Span,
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

pub(super) fn collect_directives<'src>(
	cur: &mut Cursor<'src, '_>, tag_kind: &str, tag_max: u64,
) -> (Directives<'src>, Metadata) {
	let mut metadata = Metadata::new();
	let mut dirs = Directives::default();
	let mut rich_marker = false;
	let mut meta_ctx = MetaContext::Normal;
	let do_meta = cur.options.decl_annot.metadata();
	while let Some((directive, span)) =
		meta_loop(cur, meta_ctx, do_meta.then_some(&mut metadata))
	{
		use Directive::*;
		match directive {
			Tag => {
				check_multiple_directive(cur, dirs.tag.is_some(), "tag", span);
				if let Some((mag, _, span)) = cur.try_int(&tag_kind, 0, tag_max) {
					dirs.tag = Some((mag, span))
				}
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
pub(super) fn report_directives(cur: &mut Cursor) {
	while let Some((directive, span)) = {
		skip_metadata(cur);
		try_directive(cur, MetaContext::Normal)
	} {
		directive.invalid_place(cur, span, true);
	}
}
