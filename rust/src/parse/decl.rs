use core::{
	fmt::Display,
	ops::ControlFlow::{self, Break, Continue},
};

use alloc_crate::{format, vec::Vec};

use crate::parse::decl::post_process::rich_post_process;
use crate::{
	decl::{
		AssignError, DeclNs,
		items::{
			Body, DeclFileBuilder, Field, Fields, Item, ItemId, TagType, TypeId, Union,
			Variant,
		},
		rich::Metadata,
	},
	parse::{
		Span,
		base::{self, Directive},
		decl::{
			directives::{
				Directives, collect_directives, get_metadata_tag, report_directives,
				tag_only_meta,
			},
			post_process::{
				FieldDefault, PostProcess, VarPostProc, commit_defaults, resolve_defaults,
			},
		},
		head::Scope,
		str_cursor::Ident,
		token_cursor::*,
		tokens::Block,
	},
	value::Value,
};
mod directives;
mod post_process;

struct Context<'src, 'other, 'prov> {
	file: &'other mut DeclFileBuilder,
	post_process: &'other mut Vec<PostProcess>,
	scope: &'other mut Scope<'src, 'prov>,
	cur_inner_def_id: &'other mut u16,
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
	let generic_params_len = generic_params.len() as u16;
	let id = match file.reserve(Some(name.val), id.map(|(tag, _)| tag), generic_params) {
		Ok(id) => id,
		Err(err) => return Err(report_assign_err(err, cur, "items", name, id, None)),
	};

	if scope.top.insert(name.val.into(), (file.ns(), id, generic_params_len)).is_some() {
		cur.error(
			format!("local item \"{name}\" conflict with an imported item"),
			name.span,
		);
	};
	if scope.namespaces.contains_key(name.val) {
		cur.error(format!("local item \"{name}\" conflict with a namespace"), name.span);
	}
	Ok(id)
}
fn parse_generic_params<'src>(cur: &mut Cursor<'src, '_>) -> Vec<&'src str> {
	let mut generic_params = Vec::new();
	cur.try_delim_list::<(), ()>(Block::Angle, |cur, skip| {
		cur.ident().map(|param| {
			if !skip && generic_params.contains(&param.val) {
				cur.error(format!("duplicate generic parameter \"{param}\""), param.span);
			} else if !skip {
				generic_params.push(param.val);
			}
		})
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
	cur: &mut Cursor, locations: &mut Vec<ItemLoc>, ctx: &mut Context,
) -> ControlFlow<()> {
	let start = cur.off;
	let tag = tag_only_meta(cur);

	let skip = cur.try_symbol(UnitComment);

	let kind = if let Continue(kind) = parse_item_kw(cur) {
		kind
	} else {
		cur.skip();
		parse_item_kw(cur).map_break(|_| cur.rewind(start))?
	};

	let name = cur.ident().unwrap_or_default();
	let generic_params = parse_generic_params(cur);

	skip_item_body(cur, kind);
	if skip {
		return Continue(());
	}

	if let Ok(id) = reserve_item(&name, tag, generic_params, cur, ctx) {
		locations.push(ItemLoc { id, start, kind });
	}
	Continue(())
}

fn reserve_inner_item(
	name: &Ident, id_dir: Option<(u16, Span)>, cur: &mut Cursor, ctx: &mut Context,
) -> Result<ItemId, ()> {
	let id = match id_dir {
		Some((id, _)) => id,
		None => loop {
			let cur_id = &mut *ctx.cur_inner_def_id;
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

fn parse_typespec<'src>(
	cur: &mut Cursor<'src, '_>, ctx: &mut Context<'src, '_, '_>,
) -> TypeId {
	let Context { file, post_process, scope, cur_inner_def_id } = ctx;
	base::parse_typespec(cur, scope, false, &mut |cur, scope| {
		let ctx = &mut Context { file, post_process, scope, cur_inner_def_id };
		let item = match parse_item(cur, ctx, |cur, id, ctx| {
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
		let id = item.id();
		_ = file.define_reserved(id, item);
		let params = scope.generics.iter().enumerate().map(|(ind, _)| {
			TypeId::new_unchecked(DeclNs::GENERIC_PARAMS, ItemId(ind as u16))
		});
		Break(TypeId::with_params_unchecked(file.ns(), id, params))
	})
	.unwrap_or(TypeId::ANY)
}

fn report_fielded_directives(
	cur: &mut Cursor, fixed: Option<Span>, tree: Option<(Ident, Span)>,
) {
	if let Some(span) = fixed {
		Directive::Fixed.invalid_place(cur, span);
	}
	if let Some((_, span)) = tree {
		Directive::Tree.invalid_place(cur, span);
	}
}

fn parse_field<'src>(
	cur: &mut Cursor<'src, '_>, fields: &mut Fields, parent: Option<&Ident>,
	fields_defaults: &mut Vec<FieldDefault>, ctx: &mut Context<'src, '_, '_>,
) -> Option<()> {
	let (metadata, id) = get_metadata_tag(cur, "field id");

	let Some(name) = cur.ident() else { return None };
	let is_opt = cur.try_symbol(Question);
	_ = cur.eat(Colon);
	let typeid = parse_typespec(cur, ctx);

	let mut default_off = None;
	if cur.try_symbol(Equal) {
		default_off = Some(cur.off);
		cur.skip_until(|cur| cur.test(Comma) || cur.test(BraceClose));
	}

	let mut field = Field::new(name.val, typeid);
	if is_opt || default_off.is_some() {
		field.set_optional(None);
	}
	*field.metadata_mut() = metadata;

	match match id {
		None => fields.add_field(field),
		Some((id, _)) => fields.add_field_at(field, id),
	} {
		Ok(id) if let Some(offset) = default_off => {
			fields_defaults.push(FieldDefault { id, offset, value: Value::None })
		}
		Ok(_) => {}
		Err((_, err)) => report_assign_err(err, cur, "fields", &name, id, parent),
	};
	Some(())
}

fn parse_fields<'src>(
	cur: &mut Cursor<'src, '_>, fixed: Option<Span>, tree: Option<(Ident, Span)>,
	ctx: &mut Context<'src, '_, '_>, parent: Option<&Ident>,
) -> (Body, Vec<FieldDefault>) {
	let mut fields = Fields::new(fixed.is_some());
	let mut defaults = Vec::new();
	cur.try_delim_list::<(), ()>(Block::Brace, |cur, skip| {
		if skip {
			cur.skip_until(|cur| cur.test(Comma) || cur.test(BraceClose));
			Some(())
		} else {
			parse_field(cur, &mut fields, parent, &mut defaults, ctx)
		}
	});

	let at = || {
		if let Some(name) = parent { format!(" at {name}") } else { format!("") }
	};
	if let Some((children, _)) = tree {
		match fields.field_by_name(children.val) {
			Some(field) => fields.as_tree(field.id()).unwrap(),
			None => cur.error(
				format!("field \"{children}\" is not defined{}", at()),
				children.span,
			),
		}
	}
	if fields.finalize().is_err() {
		cur.error(
			format!("detected holes in field idspace{}", at()),
			parent.map_or(Span::EMPTY, |i| i.span),
		);
	}
	(Body::Fields(fields), defaults)
}

fn parse_body<'src>(
	cur: &mut Cursor<'src, '_>, fixed: Option<Span>, tree: Option<(Ident, Span)>,
	ctx: &mut Context<'src, '_, '_>, parent: Option<&Ident>,
) -> Option<(Body, Vec<FieldDefault>)> {
	if let Some(inner) = cur.delim(Block::Paren, |cur| Some(parse_typespec(cur, ctx))) {
		report_fielded_directives(cur, fixed, tree);
		Some((Body::Tagged(inner), Vec::new()))
	} else if cur.test(BraceOpen) {
		Some(parse_fields(cur, fixed, tree, ctx, parent))
	} else {
		report_fielded_directives(cur, fixed, tree);
		None
	}
}

fn var_tag_out_range(cur: &mut Cursor, tag: Option<(u32, Span)>, tag_type: TagType) {
	let (tag, span) = tag.unwrap();
	let (ty, max) = match tag_type {
		TagType::U8 => ("`u8`", u8::MAX as u64),
		TagType::U16 => ("`u16`", u16::MAX as u64),
		_ => ("`u32`", u32::MAX as u64),
	};
	cur.error(
		format!(
			"number `{tag}` is out of range for {ty} variant tag, valid range is `0`..`{max}`",
		),
		span,
	)
}

fn parse_variant<'src>(
	cur: &mut Cursor<'src, '_>, union: &mut Union, vars_procs: &mut Vec<VarPostProc>,
	ctx: &mut Context<'src, '_, '_>,
) -> Option<()> {
	let (Directives { tag, fixed, tree, rich, default, post_rich }, metadata) =
		collect_directives(cur, "variant tag");

	if let Some((span, _)) = default {
		Directive::Default.invalid_place(cur, span);
	}

	let Some(name) = cur.ident() else { return None };
	let (body, fields_defaults) = parse_body(cur, fixed, tree, ctx, Some(&name)).unzip();

	let mut variant = Variant::new(name.val, body).unwrap();
	*variant.metadata_mut() = metadata;
	if rich {
		variant.rich_notation_mut().mark_rich();
	}

	match match tag {
		None => union.add_variant(variant),
		Some((id, _)) => union.add_variant_at(variant, id),
	} {
		Ok(tag) => {
			let fields_defaults = fields_defaults.unwrap_or_default();
			if post_rich.is_some() || !fields_defaults.is_empty() {
				vars_procs.push(VarPostProc { tag, rich: post_rich, fields_defaults });
			}
		}
		Err((_, AssignError::IdOutOfRange)) => {
			var_tag_out_range(cur, tag, union.tag_type())
		}
		Err((_, err)) => report_assign_err(err, cur, "variants", &name, tag, Some(&name)),
	};
	Some(())
}

fn parse_union_body<'src>(
	cur: &mut Cursor<'src, '_>, ctx: &mut Context<'src, '_, '_>,
) -> (Union, Vec<VarPostProc>) {
	let tag_type = cur
		.try_delim(Block::Paren, |cur| match () {
			_ if cur.try_ident_kw("u32") => Some(TagType::U32),
			_ if cur.try_ident_kw("u16") => Some(TagType::U16),
			_ if cur.try_ident_kw("u8") => Some(TagType::U8),
			_ => {
				cur.expected(["`u8`", "`u16`", "`u32`"]);
				None
			}
		})
		.unwrap_or(TagType::Auto);

	let mut union = Union::new(tag_type);
	let mut vars_procs = Vec::new();
	cur.delim_list::<(), ()>(Block::Brace, |cur, skip| {
		if skip {
			cur.skip_until(|cur| cur.test(Comma) || cur.test(BraceClose));
			Some(())
		} else {
			parse_variant(cur, &mut union, &mut vars_procs, ctx)
		}
	});
	(union, vars_procs)
}

fn parse_item<'src>(
	cur: &mut Cursor<'src, '_>, ctx: &mut Context<'src, '_, '_>,
	mut head: impl FnMut(
		&mut Cursor<'src, '_>,
		Option<(u16, Span)>,
		&mut Context<'src, '_, '_>,
	) -> ControlFlow<(), (ItemKind, Ident<'src>, ItemId)>,
) -> ControlFlow<Metadata, Item> {
	let start = cur.off;
	let (Directives { tag: id, fixed, tree, rich, default, post_rich }, metadata) =
		collect_directives(cur, "item");

	let Continue((kind, name, id)) = head(cur, id, ctx) else {
		cur.rewind(start);
		report_directives(cur);
		return Break(metadata);
	};

	let default = default.map(|(_, body)| (body.into(), Value::default()));

	let (mut item, fields_defaults, variants_procs) = if kind == ItemKind::Struct {
		let (body, fields_defaults) = parse_body(cur, fixed, tree, ctx, Some(&name))
			.unwrap_or_else(|| {
				cur.expected(["`{`", "`(`"]);
				(Body::Fields(Fields::new(false)), Vec::new())
			});
		(Item::struct_(name.val, body).unwrap(), fields_defaults, Vec::new())
	} else {
		report_fielded_directives(cur, fixed, tree);
		let (union, variants_procs) = parse_union_body(cur, ctx);
		(Item::union(name.val, union), Vec::new(), variants_procs)
	};

	*item.metadata_mut() = metadata;
	if rich {
		item.rich_notation_mut().mark_rich();
	}

	let process = PostProcess {
		item_id: id,
		rich: post_rich,
		default,
		fields_defaults,
		variants_procs,
	};
	if process.is_some() {
		ctx.post_process.push(process);
	}
	Continue(item)
}

fn parse_root_level_item<'src>(
	cur: &mut Cursor<'src, '_>, loc: ItemLoc, ctx: &mut Context<'src, '_, '_>,
) {
	let ItemLoc { id, start, kind } = loc;
	cur.off = start;
	let Continue(item) = parse_item(cur, ctx, |cur, _, ctx| {
		cur.skip();
		let name = cur.try_ident().unwrap_or_default();
		ctx.scope.generics = parse_generic_params(cur);
		Continue((kind, name, id))
	}) else {
		unreachable!()
	};
	ctx.scope.generics = Vec::new();
	ctx.file.define_reserved(id, item).unwrap();
}

pub fn parse_decl<'src>(
	cur: &mut Cursor<'src, '_>, path: &str, scope: &mut Scope<'src, '_>,
) -> DeclFileBuilder {
	let mut file = DeclFileBuilder::new(path);
	let mut locations = Vec::new();
	let mut post_process = Vec::new();
	let mut ctx = Context {
		file: &mut file,
		post_process: &mut post_process,
		scope,
		cur_inner_def_id: &mut u16::MAX,
	};
	while discover_item(cur, &mut locations, &mut ctx).is_continue() {}

	for loc in locations {
		parse_root_level_item(cur, loc, &mut ctx);
	}
	let end = cur.off;

	#[cfg(any(feature = "rich-bitfield", feature = "rich-unitfield"))]
	for process in &post_process {
		rich_post_process(cur, process, &mut file, scope)
	}

	for process in &mut post_process {
		resolve_defaults(cur, process, &mut file, scope);
		commit_defaults(process, &mut file);
	}
	cur.rewind(end);
	file
}
