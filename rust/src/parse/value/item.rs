#[cfg(feature = "rich-bitfield")]
use crate::parse::value::bitfield::parse_bitfield;
#[cfg(feature = "rich-unitfield")]
use crate::parse::value::unitfield::parse_unitfield;
use crate::{
	decl::{
		items::{Body, Field, Fields, TypeId, Union},
		rich::{Form, RichNotation},
	},
	parse::{
		lex::{
			token_cursor::*,
			tokens::{Block, Span},
		},
		meta::{directiveless_meta, skip_metadata},
		value::{
			Ctx, Error, Place,
			builtin::{parse_any, parse_list},
			expected, parse_base, parse_entry, skip_value, unresolved_type,
		},
	},
	value::{Annotated, Struct, Value},
};
use alloc_crate::{
	format,
	string::{String, ToString},
};
use core::fmt::Write;

fn add_field(
	cur: &mut Cursor, struct_: &mut Struct, field: &Field, value: Value, span: Span,
	spec_required: &mut usize,
) {
	if struct_.has_field(field.id()) {
		cur.error(format!("field \"{}\" specified multiple times", field.name()), span);
	} else {
		*spec_required += if field.is_optional() { 0 } else { 1 };
		_ = struct_.set_field(field.id(), value)
	}
}
pub(super) fn parse_fields(
	cur: &mut Cursor, fields: &Fields, typeid: &TypeId, target: &dyn Fn() -> String,
	ctx: Ctx,
) -> Result<Value, Error> {
	if !cur.test(BraceOpen) && !(fields.tree().is_some() && cur.test(BracketOpen)) {
		let exp = format!("`{}` value", target());
		return expected(cur, &exp, ctx.place);
	}
	let mut struct_ = Struct::new(fields.count());
	let mut spec_required = 0;
	let start = cur.span_here();

	cur.try_delim_list::<(), ()>(Block::Brace, |cur| {
		let annot = cur.options.value_annot;
		let metadata = directiveless_meta(cur, annot.metadata(), ctx.scope);
		if cur.try_symbol(UnitComment) {
			cur.try_ident();
			cur.try_symbol(Equal);
			skip_metadata(cur);
			_ = skip_value(cur);
			return Some(());
		}
		let Some(name) = cur.ident() else { return None };
		let Some(field) = fields.field_by_name(name.val) else {
			if !cur.options.schema_strictness.undefined_fields() {
				let msg = format!("`{}` doesnt contains \"{name}\" field", target());
				cur.error(msg, name.span);
			}
			return None;
		};

		_ = cur.eat(Equal);
		let place = if field.is_optional() { Place::Optional } else { Place::Normal };
		let typeid = field.typeid().resolve_params(typeid.params());
		let value =
			parse_entry(cur, &typeid, Ctx { place, ..ctx }).unwrap_or(Value::Error);
		let value = match (annot.metadata(), value) {
			(false, value) => value,
			(true, Value::Annotated(mut value)) => {
				value.metadata_mut().merge(metadata);
				Value::Annotated(value)
			}
			(true, value) => Value::Annotated(
				Annotated::new(TypeId::ANY, value).with_metadata(metadata),
			),
		};
		add_field(cur, &mut struct_, field, value, name.span, &mut spec_required);

		Some(())
	});

	if let Some(children) = fields.tree()
		&& cur.test(BracketOpen)
	{
		let start = cur.span_here();
		let params = children.typeid().params();
		let typeid = params[0].resolve_params(typeid.params());
		let list = parse_list(cur, &typeid, params.get(1).map(|t| t.item().0), ctx)
			.unwrap_or(Value::Error);
		let span = start.join(cur.prev().span);
		add_field(cur, &mut struct_, children, list, span, &mut spec_required);
	}

	if fields.required() != spec_required {
		let mut msg = String::from("not all required fields are specified, missing ");
		let mut is_first = true;
		for field in fields.iter() {
			if field.is_optional() || struct_.field(field.id()).is_some() {
				continue;
			}
			if !is_first {
				msg.push_str(", ");
			}
			write!(msg, "\"{}\"", field.name()).unwrap();
			is_first = false;
		}
		cur.error(msg, start.join(cur.prev().span));
	}

	for field in fields.iter().filter(|field| field.is_optional()) {
		if !struct_.has_field(field.id()) {
			struct_.set_field(field.id(), Value::None).unwrap();
		}
	}

	Ok(Value::Struct(struct_))
}

fn parse_rich(
	cur: &mut Cursor, rich_notation: &RichNotation, value: Result<Value, Error>,
	target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	match value {
		Ok(value) => Ok(value),
		Err(Error::InvalidValue) => Err(Error::InvalidValue),
		Err(_) => match rich_notation.form() {
			#[cfg(feature = "rich-bitfield")]
			Some(Form::BitField(bitfield)) => parse_bitfield(cur, bitfield, target, ctx),
			#[cfg(feature = "rich-unitfield")]
			Some(Form::UnitField(bitfield)) => parse_unitfield(cur, bitfield, target, ctx),
			Some(Form::Reader(reader)) => {
				let start = cur.span_here();
				reader.call(parse_any(cur, ctx)?).map_err(|err| {
					let msg =
						format!("while parsing through `{}` reader: {err}", target());
					cur.error(msg, start.join(cur.prev().span));
					Error::InvalidValue
				})
			}
			_ => parse_any(cur, ctx),
		},
	}
}

fn parse_body(
	cur: &mut Cursor, body: &Body, rich_notation: &RichNotation, typeid: &TypeId,
	target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	let new_ctx =
		if rich_notation.is_rich() { ctx.with_place(Place::RichRaw) } else { ctx };
	let value = match body {
		Body::Fields(fields) => parse_fields(cur, fields, typeid, target, new_ctx),
		Body::Tagged(inner) => {
			parse_base(cur, &inner.resolve_params(typeid.params()), new_ctx)
		}
	};
	if rich_notation.is_rich() {
		parse_rich(cur, rich_notation, value, target, ctx)
	} else {
		value
	}
}
fn parse_variant(
	cur: &mut Cursor, union: &Union, typeid: &TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	let Some(name) = cur.ident() else { return skip_value(cur) };
	let Some(var) = union.variant_by_name(name.val) else {
		let msg = format!(
			"union `{}` doesnt contains \"{name}\" variant`",
			typeid.display(ctx.prov)
		);
		cur.error(msg, name.span);
		_ = skip_value(cur);
		return Err(Error::InvalidValue);
	};

	if let Some(body) = var.body() {
		let target = || format!("{}.{}", typeid.display(ctx.prov), var.name());
		parse_body(cur, body, var.rich_notation(), typeid, &target, ctx).map(Some)
	} else {
		Ok(None)
	}
	.map(|value| Value::variant(var.tag(), value))
}

pub(super) fn parse_item(
	cur: &mut Cursor, typeid: &TypeId, ctx: Ctx,
) -> Result<Value, Error> {
	let target = || typeid.display(ctx.prov).to_string();
	let Some(item) =
		ctx.prov.get_file(typeid.ns()).and_then(|file| file.item_by_id(typeid.item()))
	else {
		return unresolved_type(cur, typeid, ctx);
	};
	let rich_not = item.rich_notation();
	if let Some(body) = item.as_struct() {
		parse_body(cur, body, rich_not, typeid, &target, ctx)
	} else if let Some(union) = item.as_union() {
		let dot = cur.try_symbol(Dot);
		if !dot {
			if rich_not.is_rich() {
				return parse_rich(cur, rich_not, Err(Error::MismatchType), &target, ctx);
			} else {
				cur.expected("`.`");
			}
		}
		parse_variant(cur, union, typeid, ctx)
	} else {
		cur.error(
			format!("item `{}` is reserved", typeid.display(ctx.prov)),
			cur.span_here(),
		);
		_ = skip_value(cur);
		return Err(Error::InvalidValue);
	}
}
