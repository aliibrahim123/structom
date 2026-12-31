use core::{
	num::NonZeroU16,
	ops::ControlFlow::{self, Break, Continue},
};

use alloc_crate::format;

use thin_vec::ThinVec;

use crate::{
	decl::{
		DeclNs,
		items::{ItemId, TypeId, builtin_by_name},
		rich::Metadata,
	},
	parse::{
		Span,
		head::{Scope, UnresolvedKind},
		lex::{str_cursor::Ident, token_cursor::*, tokens::Block},
		meta::skip_metadata,
	},
};

macro_rules! head_type {
	() => { &mut impl FnMut(&mut Cursor, &Scope) -> ControlFlow<TypeId, Metadata> };
}

fn parse_arr_typespec(cur: &mut Cursor, scope: &Scope, head: head_type!()) -> TypeId {
	let typeid = cur.delim(Block::Angle, |cur| {
		while cur.try_symbol(UnitComment) {
			skip_typespec(cur);
			cur.try_symbol(Comma);
		}
		let (item, _) = parse_typespec(cur, scope, false, head)?;
		cur.eat(Comma).ok()?;
		while cur.try_symbol(UnitComment) {
			cur.try_symbol(Int);
			cur.try_symbol(Comma);
		}
		let nb = cur.int(&"`arr` length", 1, u16::MAX as u64)?.0;
		Some(TypeId::arr(item, NonZeroU16::new(nb as u16).unwrap()))
	});
	typeid.unwrap_or(TypeId::ANY)
}
fn resolve_top(name: &str, scope: &Scope) -> Option<(TypeId, u16)> {
	if let Some(&(ns, item, params)) = scope.top.get(name) {
		return Some((TypeId::new_unchecked(ns, item), params));
	}
	for file in &scope.unnamespaced {
		if let Some(item) = file.item_by_name(name) {
			let params = item.generic_params().len() as u16;
			return Some((TypeId::new_unchecked(file.ns, item.id), params));
		}
	}
	scope.unresolved.contains_key(name).then(|| (TypeId::ANY, 0))
}
fn resolve_primary(
	primary: &Ident, cur: &mut Cursor, scope: &Scope, head: head_type!(),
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
	primary: &Ident, cur: &mut Cursor, scope: &Scope, in_value: bool,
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
pub(super) fn skip_typespec(cur: &mut Cursor) -> bool {
	skip_metadata(cur);
	let mut skiped = cur.try_symbol(KwNone);
	if !skiped && cur.try_ident().is_some() {
		skiped = true;
		_ = cur.try_symbol(Dot) && cur.try_ident().is_some()
	}
	cur.skip_block(Block::Angle);
	skiped
}
fn parse_typepec_generic(
	params: u16, cur: &mut Cursor, scope: &Scope, start: Span, head: head_type!(),
) -> ThinVec<TypeId> {
	let mut list: ThinVec<_> = cur
		.try_delim_list(Block::Angle, |cur| {
			if cur.try_symbol(UnitComment) {
				skip_typespec(cur);
				None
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

pub(super) fn try_parse_typespec(
	cur: &mut Cursor, scope: &Scope, in_value: bool, head: head_type!(),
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

pub(super) fn parse_typespec(
	cur: &mut Cursor, scope: &Scope, in_value: bool, head: head_type!(),
) -> Option<(TypeId, Span)> {
	let res = try_parse_typespec(cur, scope, in_value, head);
	if res.is_none() {
		cur.expected("a type specifier");
	}
	res
}
