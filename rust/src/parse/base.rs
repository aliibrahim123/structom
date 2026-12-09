use core::{
	num::NonZeroU16,
	ops::ControlFlow::{self, Break, Continue},
};

use alloc_crate::{format, string::ToString};

use thin_vec::ThinVec;

use crate::{
	decl::{
		DeclNs, DeclProv,
		items::{ItemId, TypeId, builtin_by_name},
		provider::Void,
		rich::Metadata,
	},
	parse::{
		Span,
		head::{Scope, UnresolvedKind},
		str_cursor::Ident,
		token_cursor::*,
		tokens::Block,
		value::parse_value,
	},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Directive {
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
	pub fn from_str(str: &str) -> Option<Self> {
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
	pub fn invalid_place(self, cur: &mut Cursor, span: Span, skip: bool) {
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
pub enum MetaContext {
	Root,
	Normal,
	RichItem,
}

pub fn skip_metadata(cur: &mut Cursor) {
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
fn try_metadata(
	cur: &mut Cursor, ctx: MetaContext, metadata: &mut Metadata, scope: &mut Scope,
) {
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
		if skip || !cur.options.metadata {
			cur.skip_block(Block::Paren);
			continue;
		}
		let items: ThinVec<_> = cur
			.try_delim_list(Block::Paren, |cur| {
				Some(parse_value(cur, &TypeId::ANY, true, scope, &Void))
			})
			.unwrap_or_default();
		_ = metadata.add(ident.val, items);
	}
}
pub fn try_directive(cur: &mut Cursor, ctx: MetaContext) -> Option<(Directive, Span)> {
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
		let Some(ident) = cur.ident() else { continue };
		let dir = Directive::from_str(ident.val);
		if dir.is_none() && ctx != MetaContext::RichItem && !skip {
			cur.error(format!("invalid directive \"{ident}\""), span.join(ident.span));
		}
		match dir {
			Some(d) if !skip => return Some((d, span.join(ident.span))),
			_ => cur.skip_block(Block::Paren),
		};
	}
}

pub fn meta_loop(
	cur: &mut Cursor, ctx: MetaContext, metadata: &mut Metadata, scope: &mut Scope,
) -> Option<(Directive, Span)> {
	loop {
		let start = cur.off;
		try_metadata(cur, ctx, metadata, scope);
		if let Some(res) = try_directive(cur, ctx) {
			return Some(res);
		} else if cur.off == start {
			return None;
		}
	}
}

pub fn directiveless_meta(cur: &mut Cursor, scope: &mut Scope) -> Metadata {
	let mut metadata = Metadata::new();
	while let Some((directive, span)) =
		meta_loop(cur, MetaContext::Normal, &mut metadata, scope)
	{
		directive.invalid_place(cur, span, true);
	}
	metadata
}

pub fn skip_meta(cur: &mut Cursor) {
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

macro_rules! head_type {
	($csrc:lifetime, $psrc:lifetime) => { &mut impl FnMut(
		&mut Cursor<$csrc, '_>, &mut Scope<'psrc>
	) -> ControlFlow<TypeId, Metadata> };
}

fn parse_arr_typespec<'csrc, 'psrc>(
	cur: &mut Cursor<'csrc, '_>, scope: &mut Scope<'psrc>, head: head_type!('csrc, 'psrc),
) -> TypeId {
	let typeid = cur.delim(Block::Angle, |cur| {
		let (item, _) = parse_typespec(cur, scope, false, head)?;
		cur.eat(Comma).ok()?;
		let nb = cur.int("`arr` length", 1, u16::MAX as u64)?.0;
		Some(TypeId::arr(item, NonZeroU16::new(nb as u16).unwrap()))
	});
	typeid.unwrap_or(TypeId::ANY)
}
fn resolve_top(name: &str, scope: &mut Scope) -> Option<(TypeId, u16)> {
	if let Some(&(ns, item, params)) = scope.top.get(name) {
		return Some((TypeId::new_unchecked(ns, item), params));
	}
	for file in &scope.unnamespaced {
		if let Some(item) = file.item_by_name(name) {
			let params = item.generic_params().len() as u16;
			scope.top.insert(name.into(), (file.ns, item.id, params));
			return Some((TypeId::new_unchecked(file.ns, item.id), params));
		}
	}
	scope.unresolved.contains_key(name).then(|| (TypeId::ANY, 0))
}
fn resolve_primary<'csrc, 'psrc>(
	primary: &Ident, cur: &mut Cursor<'csrc, '_>, scope: &mut Scope<'psrc>,
	head: head_type!('csrc, 'psrc),
) -> ControlFlow<TypeId, (TypeId, u16)> {
	if *primary == "arr" {
		return Break(parse_arr_typespec(cur, scope, head));
	} else if let Some(typeid) = builtin_by_name(primary.val, scope.profile) {
		let params = match typeid.item {
			ItemId::LIST | ItemId::FAR => 1,
			ItemId::MAP => 2,
			_ => 0,
		};
		Continue((typeid, params))
	} else if let Some(id) = scope.generics.iter().position(|name| primary == name) {
		Continue((TypeId::new_unchecked(DeclNs::GENERIC_PARAMS, ItemId(id as u16)), 0))
	} else if let Some(res) = resolve_top(primary.val, scope) {
		Continue(res)
	} else {
		cur.error(format!("undefined item \"{primary}\""), primary.span);
		return Break(TypeId::ANY);
	}
}
fn resolve_prim_dot_sec(
	primary: &Ident, cur: &mut Cursor, scope: &mut Scope, in_value: bool,
) -> ControlFlow<TypeId, (TypeId, u16)> {
	let Some(secondary) = cur.try_ident() else {
		return Break(TypeId::ANY);
	};
	if let Some(file) = scope.namespaces.get(primary.val) {
		let Some(item) = file.item_by_name(secondary.val) else {
			cur.error(
				format!("undefined item \"{primary}.{secondary}\""),
				primary.span.join(secondary.span),
			);
			return Break(TypeId::ANY);
		};
		Continue((
			TypeId::new_unchecked(file.ns, item.id),
			item.generic_params().len() as u16,
		))
	} else if in_value && let Some(res) = resolve_top(primary.val, scope) {
		cur.off -= 2;
		return Continue(res);
	} else {
		if !matches!(scope.unresolved.get(primary.val), Some(UnresolvedKind::NameSpace)) {
			cur.error(format!("undefined namespace \"{primary}\""), primary.span);
		}
		return Break(TypeId::ANY);
	}
}
pub fn skip_typeid(cur: &mut Cursor) -> bool {
	skip_metadata(cur);
	let mut skiped = cur.try_symbol(KwNone);
	if !skiped && cur.try_ident().is_some() {
		skiped = true;
		_ = cur.try_symbol(Dot) && cur.try_ident().is_some()
	}
	cur.skip_block(Block::Angle);
	skiped
}
fn parse_typepec_generic<'csrc, 'psrc>(
	params: u16, cur: &mut Cursor<'csrc, '_>, scope: &mut Scope<'psrc>, start: Span,
	head: head_type!('csrc, 'psrc),
) -> ThinVec<TypeId> {
	let mut list: ThinVec<_> = cur
		.try_delim_list(Block::Angle, |cur| {
			if cur.try_symbol(UnitComment) {
				skip_typeid(cur);
				Some(TypeId::ANY)
			} else {
				parse_typespec(cur, scope, false, head).map(|(typeid, _)| typeid)
			}
		})
		.unwrap_or_default();
	if list.len() != params as usize {
		cur.error(
			format!("expected {params} generic parameters, got {}", list.len()),
			start.join(cur.prev().span),
		);
		list.resize(params as usize, TypeId::ANY);
	}
	list
}

pub fn try_parse_typespec<'csrc, 'psrc>(
	cur: &mut Cursor<'csrc, '_>, scope: &mut Scope<'psrc>, in_value: bool,
	head: head_type!('csrc, 'psrc),
) -> Option<(TypeId, Span)> {
	let metadata = match head(cur, scope) {
		Break(typeid) => return Some((typeid, Span::EMPTY)),
		Continue(metadata) => metadata,
	};

	let start = cur.span_here();
	let (mut typeid, params) = if !in_value && cur.try_symbol(KwNone) {
		(TypeId::NONE, 0)
	} else if let Some(primary) = cur.try_ident() {
		match match cur.try_symbol(Dot) {
			false => resolve_primary(&primary, cur, scope, head),
			true => resolve_prim_dot_sec(&primary, cur, scope, in_value),
		} {
			Continue(res) => res,
			Break(typeid) => {
				cur.skip_block(Block::Angle);
				return Some((
					TypeId { metadata, ..typeid },
					start.join(cur.prev().span),
				));
			}
		}
	} else {
		return None;
	};

	typeid.metadata = metadata;
	typeid.params = parse_typepec_generic(params, cur, scope, start, head);

	Some((typeid, start.join(cur.prev().span)))
}

pub fn parse_typespec<'csrc, 'psrc>(
	cur: &mut Cursor<'csrc, '_>, scope: &mut Scope<'psrc>, in_value: bool,
	head: head_type!('csrc, 'psrc),
) -> Option<(TypeId, Span)> {
	let res = try_parse_typespec(cur, scope, in_value, head);
	if res.is_none() {
		cur.expected("a type specifier");
	}
	res
}
