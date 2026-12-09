use core::ops::ControlFlow::Continue;

use alloc_crate::{format, vec::Vec};

use crate::{
	decl::{
		AssignError,
		items::{
			Body, Field, Fields, Item, ItemKind as ItemKind2, TagType, TypeId, Union,
			Variant,
		},
	},
	parse::{
		Span,
		base::{self, Directive},
		decl::{
			Context, ItemKind,
			directives::{Directives, collect_directives, get_metadata_tag},
			parse_item_kw, parse_typespec,
			post_process::{FieldDefault, VarPostProc},
			report_assign_err, skip_item_body,
		},
		str_cursor::Ident,
		token_cursor::*,
		tokens::Block,
	},
	value::Value,
};

pub fn report_fielded_directives(
	cur: &mut Cursor, fixed: Option<Span>, tree: Option<(Ident, Span)>,
) {
	if let Some(span) = fixed {
		Directive::Fixed.invalid_place(cur, span, false);
	}
	if let Some((_, span)) = tree {
		Directive::Tree.invalid_place(cur, span, false);
	}
}

fn skip_typeid(cur: &mut Cursor) -> TypeId {
	if !base::skip_typeid(cur)
		&& let Continue(kind) = parse_item_kw(cur)
	{
		cur.try_ident();
		skip_item_body(cur, kind);
	}
	TypeId::ANY
}

fn parse_field<'src>(
	cur: &mut Cursor<'src, '_>, fields: &mut Fields, parent: Option<&Ident>,
	fields_defaults: &mut Vec<FieldDefault>, ctx: &mut Context<'src, '_, '_>,
) -> Option<()> {
	let (metadata, id) = get_metadata_tag(cur, "field id", ctx.scope);

	let skip = cur.try_symbol(UnitComment);

	let Some(name) = cur.ident() else { return None };
	let is_opt = cur.try_symbol(Question);
	_ = cur.eat(Colon);
	let typeid = if skip { skip_typeid(cur) } else { parse_typespec(cur, ctx) };

	let mut default_off = None;
	if cur.try_symbol(Equal) {
		default_off = Some(cur.off);
		cur.skip_until(|cur| cur.test(Comma) || cur.test(BraceClose));
	}
	if skip {
		return Some(());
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

fn check_fields(
	fields: &mut Fields, tree: Option<(Ident, Span)>, cur: &mut Cursor,
	parent: Option<&Ident>,
) {
	let at = || {
		if let Some(name) = parent { format!(" at {name}") } else { format!("") }
	};
	if let Some((children, _)) = tree {
		if let Some(field) = fields.field_by_name(children.val) {
			if fields.as_tree(field.id()).is_err() {
				cur.error(
					format!("field \"{children}\" is not of `arr` or `list` type"),
					children.span,
				)
			}
		} else {
			cur.error(
				format!("field \"{children}\" is not defined{}", at()),
				children.span,
			)
		}
	}
	if fields.finalize().is_err() {
		cur.error(
			format!("detected holes in field idspace{}", at()),
			parent.map_or(Span::EMPTY, |i| i.span),
		);
	}
}
fn parse_fields<'src>(
	cur: &mut Cursor<'src, '_>, fixed: Option<Span>, tree: Option<(Ident, Span)>,
	ctx: &mut Context<'src, '_, '_>, parent: Option<&Ident>,
) -> (Body, Vec<FieldDefault>) {
	let mut fields = Fields::new(fixed.is_some());
	let mut defaults = Vec::new();
	cur.try_delim_list::<(), ()>(Block::Brace, |cur, skip| {
		if skip {
			cur.off -= 1;
		}
		parse_field(cur, &mut fields, parent, &mut defaults, ctx)
	});

	check_fields(&mut fields, tree, cur, parent);

	(Body::Fields(fields), defaults)
}
pub fn parse_body<'src>(
	cur: &mut Cursor<'src, '_>, fixed: Option<Span>, tree: Option<(Ident, Span)>,
	ctx: &mut Context<'src, '_, '_>, parent: Option<&Ident>,
) -> Option<(Body, Vec<FieldDefault>)> {
	if let Some(inner) = cur.try_delim(Block::Paren, |cur| Some(parse_typespec(cur, ctx)))
	{
		report_fielded_directives(cur, fixed, tree);
		Some((Body::Tagged(inner), Vec::new()))
	} else if cur.test(BraceOpen) {
		Some(parse_fields(cur, fixed, tree, ctx, parent))
	} else {
		report_fielded_directives(cur, fixed, tree);
		None
	}
}

fn var_tag_out_range(cur: &mut Cursor, tag: Option<(u64, Span)>, tag_type: TagType) {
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
		collect_directives(cur, "variant tag", u32::MAX as u64, ctx.scope);

	let skip = cur.try_symbol(UnitComment);

	if let Some((span, _)) = default {
		Directive::Default.invalid_place(cur, span, false);
	}

	let Some(name) = cur.ident() else { return None };
	if skip {
		skip_item_body(cur, ItemKind::Struct);
		return Some(());
	}
	let (body, fields_defaults) = parse_body(cur, fixed, tree, ctx, Some(&name)).unzip();

	let mut variant = Variant::new_compact(name.val.into(), body);
	*variant.metadata_mut() = metadata;
	if rich {
		variant.rich_notation_mut().mark_rich();
	}

	match match tag {
		None => union.add_variant(variant),
		Some((id, _)) => union.add_variant_at(variant, id as u32),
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

fn parse_tag_type(cur: &mut Cursor) -> TagType {
	cur.try_delim(Block::Paren, |cur| match () {
		_ if cur.try_ident_kw("u32") => Some(TagType::U32),
		_ if cur.try_ident_kw("u16") => Some(TagType::U16),
		_ if cur.try_ident_kw("u8") => Some(TagType::U8),
		_ => {
			cur.expected(["`u8`", "`u16`", "`u32`"]);
			None
		}
	})
	.unwrap_or(TagType::Auto)
}

pub fn parse_union_body<'src>(
	cur: &mut Cursor<'src, '_>, ctx: &mut Context<'src, '_, '_>,
) -> (Union, Vec<VarPostProc>) {
	let tag_type = parse_tag_type(cur);

	let mut union = Union::new(tag_type);
	let mut vars_procs = Vec::new();
	cur.delim_list::<(), ()>(Block::Brace, |cur, skip| {
		if skip {
			cur.off -= 1;
		}
		parse_variant(cur, &mut union, &mut vars_procs, ctx)
	});
	(union, vars_procs)
}

pub fn parse_item_body<'src>(
	cur: &mut Cursor<'src, '_>, kind: ItemKind, name: &Ident<'src>, fixed: Option<Span>,
	tree: Option<(Ident<'src>, Span)>, ctx: &mut Context<'src, '_, '_>,
) -> (Item, Vec<FieldDefault>, Vec<VarPostProc>) {
	if kind == ItemKind::Struct {
		let (body, fields_defaults) = parse_body(cur, fixed, tree, ctx, Some(name))
			.unwrap_or_else(|| {
				cur.expected(["`{`", "`(`"]);
				(Body::Fields(Fields::new(false)), Vec::new())
			});
		let item = Item::new_compact(name.val.into(), ItemKind2::Struct(body));
		(item, fields_defaults, Vec::new())
	} else {
		report_fielded_directives(cur, fixed, tree);
		let (union, variants_procs) = parse_union_body(cur, ctx);
		(Item::union(name.val, union), Vec::new(), variants_procs)
	}
}
