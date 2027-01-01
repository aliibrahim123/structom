use alloc_crate::{format, string::ToString};

use thin_vec::ThinVec;

use crate::{
	decl::{items::TypeId, provider::Void, rich::Metadata},
	parse::{
		Span,
		head::{Scope, UnresolvedKind},
		lex::{token_cursor::*, tokens::Block},
		value::parse_value_item,
	},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Directive {
	Import,
	Profile,
	Fixed,
	Default,
	Tree,
	Tag,
	Rich,
	Bitfield,
	Unitfield,
}
impl Directive {
	pub(super) fn from_str(str: &str) -> Option<Self> {
		match str {
			"import" => Some(Self::Import),
			"profile" => Some(Self::Profile),
			"fixed" => Some(Self::Fixed),
			"default" => Some(Self::Default),
			"tree" => Some(Self::Tree),
			"rich" => Some(Self::Rich),
			"bitfield" => Some(Self::Bitfield),
			"unitfield" => Some(Self::Unitfield),
			_ => None,
		}
	}
	#[cold]
	pub(super) fn invalid_place(self, cur: &mut Cursor, span: Span, skip: bool) {
		let msg = match self {
			Directive::Import => {
				"the \"import\" directive can only be applied at the root level"
			}
			Directive::Profile => {
				"the \"profile\" directive can only be applied at the root level"
			}
			Directive::Fixed => {
				"the \"fixed\" directive can only be applied to a fielded structs or variants"
			}
			Directive::Default => {
				"the \"default\" directive can only be applied to items"
			}
			Directive::Tag => {
				"the tag directive can only be applied to items, variants and fields"
			}
			Directive::Tree => "the \"tree\" directive can only be applied to fields",
			Directive::Rich => {
				"the \"rich\" directive can only be applied to items and variants"
			}
			Directive::Bitfield => {
				"the \"bitfield\" directive can only be applied to tagged structs, variants and unit only unions"
			}
			Directive::Unitfield => {
				"the \"unitfield\" directive can only be applied to tagged structs and variants"
			}
		};

		cur.error(msg.to_string(), span);
		if !skip {
		} else if self == Directive::Tag {
			cur.try_eat(Int);
		} else {
			cur.skip_block(Block::Paren);
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MetaContext {
	Root,
	Normal,
}

pub(super) fn skip_metadata(cur: &mut Cursor) {
	loop {
		let start = cur.off;
		cur.try_symbol(UnitComment);
		if !cur.try_symbol(At) {
			cur.rewind(start);
			return;
		};
		cur.try_ident();
		cur.skip_block(Block::Paren);
	}
}
fn try_metadata(cur: &mut Cursor, ctx: MetaContext, mut metadata: Option<&mut Metadata>) {
	loop {
		let start = cur.off;
		let skip = cur.try_symbol(UnitComment);
		if !cur.try_symbol(At) || ctx == MetaContext::Root && !cur.try_symbol(Bang) {
			cur.rewind(start);
			break;
		}
		if ctx != MetaContext::Root && cur.try_symbol(Bang) {
			cur.try_ident();
			cur.skip_block(Block::Paren);
			if !skip {
				cur.error(
					"root level metadata outside root".into(),
					cur.tokens.0[start].span.join(cur.prev().span),
				);
			}
		}
		let Some(ident) = cur.ident() else { continue };
		if skip || metadata.is_none() {
			cur.skip_block(Block::Paren);
			continue;
		}
		let items: ThinVec<_> = cur
			.try_delim_list(Block::Paren, |cur| {
				parse_value_item(cur, &TypeId::ANY, Scope::builtin(), &Void)
			})
			.unwrap_or_default();
		_ = metadata.as_mut().unwrap().add(ident.val, items);
	}
}
pub(super) fn try_directive(
	cur: &mut Cursor, ctx: MetaContext, scope: &Scope,
) -> Option<(Directive, Span)> {
	loop {
		let start = cur.off;
		let skip = cur.try_symbol(UnitComment);
		let span = cur.peek().map_or(Span::EMPTY, |t| t.span);
		if !cur.try_symbol(Hash) || ctx == MetaContext::Root && !cur.try_symbol(Bang) {
			cur.rewind(start);
			return None;
		}
		if ctx != MetaContext::Root && cur.try_symbol(Bang) {
			_ = cur.try_ident().is_some() || cur.try_symbol(Int);
			cur.skip_block(Block::Paren);
			if !skip {
				cur.error(
					"root level directive outside root".into(),
					cur.tokens.0[start].span.join(cur.prev().span),
				);
			}
			continue;
		}
		if cur.test(Int) {
			if skip {
				cur.skip();
				continue;
			}
			return Some((Directive::Tag, span.join(cur.peek().unwrap().span)));
		}
		let Some(name) = cur.ident() else { continue };
		match Directive::from_str(name.val) {
			Some(dir) if !skip => return Some((dir, span.join(name.span))),
			_ if skip
				|| scope.unresolved.get(name.val) == Some(&UnresolvedKind::Rich) => {}
			_ => cur.error(format!("invalid directive \"{name}\""), span.join(name.span)),
		}
		cur.skip_block(Block::Paren);
	}
}

pub(super) fn meta_loop(
	cur: &mut Cursor, ctx: MetaContext, mut metadata: Option<&mut Metadata>,
	scope: &Scope,
) -> Option<(Directive, Span)> {
	loop {
		let start = cur.off;
		try_metadata(cur, ctx, metadata.as_deref_mut());
		if let Some(res) = try_directive(cur, ctx, scope) {
			return Some(res);
		} else if cur.off == start {
			return None;
		}
	}
}

pub(super) fn directiveless_meta(
	cur: &mut Cursor, do_meta: bool, scope: &Scope,
) -> Metadata {
	let mut metadata = Metadata::new();
	while let Some((directive, span)) =
		meta_loop(cur, MetaContext::Normal, do_meta.then_some(&mut metadata), scope)
	{
		directive.invalid_place(cur, span, true);
	}
	metadata
}

pub(super) fn skip_meta(cur: &mut Cursor) {
	loop {
		skip_metadata(cur);
		let start = cur.off;
		cur.try_symbol(UnitComment);
		if !cur.try_symbol(Hash) {
			cur.rewind(start);
			return;
		};
		if !cur.try_symbol(Int) {
			cur.try_ident();
			cur.skip_block(Block::Paren);
		}
	}
}
