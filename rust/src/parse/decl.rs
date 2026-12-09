use core::{
	fmt::Display,
	ops::ControlFlow::{self, Break, Continue},
};

use alloc_crate::{format, vec::Vec};

use crate::{
	decl::DeclProv,
	parse::{
		decl::{body::parse_item_body, post_process::rich_post_process},
		head::UnresolvedKind,
	},
};
use crate::{
	decl::{
		AssignError, DeclNs,
		items::{DeclFileBuilder, Item, ItemId, TypeId},
		rich::Metadata,
	},
	parse::{
		Span,
		base::{self},
		decl::{
			directives::{
				Directives, collect_directives, report_directives, tag_only_meta,
			},
			post_process::{PostProcess, commit_defaults, resolve_defaults},
		},
		head::Scope,
		str_cursor::Ident,
		token_cursor::*,
		tokens::Block,
	},
	value::Value,
};

mod body;
mod directives;
mod post_process;

struct Context<'src, 'other, 'prov> {
	file: &'other mut DeclFileBuilder,
	post_process: &'other mut Vec<PostProcess>,
	prov: &'prov dyn DeclProv,
	scope: &'other mut Scope<'src>,
	inner_def_top: &'other mut u16,
}

#[derive(Debug)]
struct ItemLoc {
	id: ItemId,
	kind: ItemKind,
	start: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemKind {
	Struct,
	Union,
}

fn parse_generic_params<'src>(
	cur: &mut Cursor<'src, '_>, report_error: bool,
) -> Vec<&'src str> {
	let mut generic_params = Vec::new();
	cur.try_delim_list::<(), ()>(Block::Angle, |cur| {
		let skip = cur.try_symbol(UnitComment);
		let Some(param) = cur.ident() else { return None };
		if !skip && generic_params.contains(&param.val) {
			if report_error {
				cur.error(format!("duplicate generic parameter \"{param}\""), param.span);
			}
		} else if !skip {
			generic_params.push(param.val);
		}
		Some(())
	});
	generic_params
}
fn parse_item_kw(cur: &mut Cursor) -> ControlFlow<(), ItemKind> {
	if cur.try_symbol(KwStruct) {
		Continue(ItemKind::Struct)
	} else if cur.try_symbol(KwUnion) {
		Continue(ItemKind::Union)
	} else {
		return Break(());
	}
}
fn skip_item_body(cur: &mut Cursor, kind: ItemKind) {
	if kind == ItemKind::Struct {
		_ = cur.skip_block(Block::Paren) || cur.skip_block(Block::Brace);
	} else {
		cur.skip_block(Block::Paren);
		cur.skip_block(Block::Brace);
	}
}
fn discover_item(
	cur: &mut Cursor, locations: &mut Vec<ItemLoc>, all_file: bool, ctx: &mut Context,
) -> ControlFlow<()> {
	let start = cur.off;
	let tag = tag_only_meta(cur);

	let skip = cur.try_symbol(UnitComment);

	if cur.is_end() {
		if all_file && cur.off != start {
			cur.expected("an item definition");
		}
		return Break(());
	}

	let kind = if let Continue(kind) = parse_item_kw(cur) {
		kind
	} else {
		cur.skip();
		parse_item_kw(cur).map_break(|_| cur.rewind(start))?
	};

	let name = cur.ident().unwrap_or_default();
	let generic_params = parse_generic_params(cur, !skip);

	skip_item_body(cur, kind);
	if skip {
		return Continue(());
	}

	if let Ok(id) = reserve_item(&name, tag, generic_params, cur, ctx) {
		locations.push(ItemLoc { id, start, kind });
	}
	Continue(())
}

fn report_assign_err(
	err: AssignError, cur: &mut Cursor, kinds: &str, name: &Ident,
	tag: Option<(impl Display, Span)>, parent: Option<&Ident>,
) {
	match err {
		AssignError::DuplicateName => {
			cur.error(
				format!("multiple {kinds} with the same name \"{name}\""),
				name.span,
			);
		}
		AssignError::UsedId => {
			let (tag, span) = tag.unwrap();
			cur.error(format!("the specified id `{tag}` is used at \"{name}\""), span);
		}
		AssignError::FullCapacity => {
			let at = parent.map_or_default(|p| format!("at \"{p}\""));
			cur.error(
				format!("all {kinds} ids has been used {at}"),
				parent.map_or(Span::EMPTY, |ident| ident.span),
			);
		}
		_ => unreachable!(),
	}
}

fn reserve_item(
	name: &Ident, id: Option<(u16, Span)>, generic_params: Vec<&str>, cur: &mut Cursor,
	ctx: &mut Context,
) -> Result<ItemId, ()> {
	let Context { file, scope, .. } = ctx;

	if scope.top.get(name.val).is_some_and(|res| res.0 != file.ns()) {
		cur.error(
			format!("local item \"{name}\" conflict with an imported item"),
			name.span,
		);
	};
	if scope.namespaces.contains_key(name.val) {
		cur.error(format!("local item \"{name}\" conflict with a namespace"), name.span);
	}

	let generic_params_len = generic_params.len() as u16;
	file.reserve(Some(name.val), id.map(|(tag, _)| tag), generic_params)
		.inspect(|id| {
			if name.val != "_" {
				scope.top.insert(name.val.into(), (file.ns(), *id, generic_params_len));
			}
		})
		.map_err(|err| {
			report_assign_err(err, cur, "items", name, id, None);
			scope.unresolved.insert(name.val.into(), UnresolvedKind::Item);
		})
}
fn reserve_inner_item(
	name: &Ident, id_dir: Option<(u16, Span)>, cur: &mut Cursor, ctx: &mut Context,
) -> Result<ItemId, ()> {
	let id = match id_dir {
		Some((id, _)) => id,
		None => loop {
			let cur_id = &mut *ctx.inner_def_top;
			if ctx.file.item_by_id(ItemId(*cur_id)).is_none() {
				break *cur_id;
			}
			if *cur_id == 0 {
				cur.error("all items id had been used".into(), Span::EMPTY);
				return Err(());
			}
			*cur_id -= 1;
		},
	};

	ctx.file
		.reserve(Some(name.val), Some(id), ctx.scope.generics.iter().copied())
		.map_err(|err| report_assign_err(err, cur, "items", name, id_dir, None))
}

fn parse_inner_def_item<'src>(
	cur: &mut Cursor<'src, '_>, mut ctx: Context<'src, '_, '_>,
) -> ControlFlow<TypeId, Metadata> {
	let (item, id) = match parse_item(cur, &mut ctx, |cur, id, ctx| {
		let kind = parse_item_kw(cur)?;
		let name = cur.try_ident().unwrap_or_default();
		let Ok(id) = reserve_inner_item(&name, id, cur, ctx) else {
			skip_item_body(cur, kind);
			return Break(());
		};
		Continue((kind, name, id))
	}) {
		Continue(item) => item,
		Break(metadata) => return Continue(metadata),
	};
	_ = ctx.file.define_reserved(id, item);
	let params = ctx.scope.generics.iter().enumerate().map(|(ind, _)| {
		TypeId::new_unchecked(DeclNs::GENERIC_PARAMS, ItemId(ind as u16))
	});
	Break(TypeId::with_params_unchecked(ctx.file.ns(), id, params))
}

fn parse_typespec<'src>(
	cur: &mut Cursor<'src, '_>, ctx: &mut Context<'src, '_, '_>,
) -> TypeId {
	let Context { file, post_process, scope, inner_def_top, prov } = ctx;
	base::parse_typespec(cur, scope, false, &mut |cur, scope| {
		let ctx = Context { file, post_process, scope, inner_def_top, prov: *prov };
		parse_inner_def_item(cur, ctx)
	})
	.map_or(TypeId::ANY, |(typeid, _)| typeid)
}

macro_rules! item_head {
    ($src:lifetime) => {
    	impl FnMut(
    		&mut Cursor<$src, '_>, Option<(u16, Span)>, &mut Context<$src, '_, '_>,
    	) -> ControlFlow<(), (ItemKind, Ident<$src>, ItemId)>
    };
}

fn parse_item<'src>(
	cur: &mut Cursor<'src, '_>, ctx: &mut Context<'src, '_, '_>,
	mut head: item_head!('src),
) -> ControlFlow<Metadata, (Item, ItemId)> {
	let start = cur.off;
	let (Directives { tag: id, fixed, tree, rich, default, post_rich }, metadata) =
		collect_directives(cur, "item", u16::MAX as u64, ctx.scope);

	let Continue((kind, name, id)) = head(cur, id.map(|(v, s)| (v as u16, s)), ctx)
	else {
		cur.rewind(start);
		report_directives(cur);
		return Break(metadata);
	};

	let (mut item, fields_defaults, variants_procs) =
		parse_item_body(cur, kind, &name, fixed, tree, ctx);

	*item.metadata_mut() = metadata;
	if rich {
		item.rich_notation_mut().mark_rich();
	}

	let default = default.map(|(_, body)| (body.into(), Value::default()));
	let process =
		PostProcess { id, rich: post_rich, default, fields_defaults, variants_procs };
	if process.is_some() {
		ctx.post_process.push(process);
	}
	Continue((item, id))
}

fn parse_root_level_item<'src>(
	cur: &mut Cursor<'src, '_>, loc: ItemLoc, ctx: &mut Context<'src, '_, '_>,
) {
	let ItemLoc { id, start, kind } = loc;
	cur.off = start;
	let Continue((item, _)) = parse_item(cur, ctx, |cur, _, ctx| {
		cur.skip();
		let name = cur.try_ident().unwrap_or_default();
		ctx.scope.generics = parse_generic_params(cur, false);
		Continue((kind, name, id))
	}) else {
		unreachable!()
	};
	ctx.scope.generics = Vec::new();
	ctx.file.define_reserved(id, item).unwrap();
}

pub fn parse_decl<'src>(
	cur: &mut Cursor<'src, '_>, all_file: bool, file: &mut DeclFileBuilder,
	scope: &mut Scope<'src>, prov: &dyn DeclProv,
) {
	let mut locations = Vec::new();
	let mut post_process = &mut Vec::new();
	let mut ctx =
		Context { file, post_process, scope, prov, inner_def_top: &mut u16::MAX };

	loop {
		match discover_item(cur, &mut locations, all_file, &mut ctx) {
			Continue(_) => {}
			Break(()) if all_file && !cur.is_end() => {
				cur.expected("item definition");
				cur.skip();
			}
			Break(()) => break,
		}
	}

	for loc in locations {
		parse_root_level_item(cur, loc, &mut ctx);
	}
	let end = cur.off;

	#[cfg(any(feature = "rich-bitfield", feature = "rich-unitfield"))]
	for process in &*post_process {
		rich_post_process(cur, process, file, scope, prov)
	}
	for process in post_process {
		resolve_defaults(cur, process, file, scope, prov);
		commit_defaults(process, file);
	}

	cur.rewind(end);
}
