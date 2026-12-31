use alloc_crate::{
	format,
	string::{String, ToString},
	vec,
};

use crate::{
	decl::{
		items::TypeId,
		rich::{BitField, BitFieldTarget, BitFieldType},
	},
	parse::{
		lex::{token_cursor::*, tokens::Block},
		typespec::skip_typespec,
		value::{Ctx, Error, expected, parse_entry_typespec},
	},
	value::{Uint, Value},
};

fn write_field(base: &mut Value, value: u64, offset: u16) {
	match base {
		Value::Uint(Uint::U8(base)) => *base |= (value << offset) as u8,
		Value::Uint(Uint::U16(base)) => *base |= (value << offset) as u16,
		Value::Uint(Uint::U32(base)) => *base |= (value << offset) as u32,
		Value::Uint(Uint::U64(base)) => *base |= value << offset,
		Value::Bytes(bytes) => {
			let mut ind = (offset / 8) as usize;
			bytes[ind] |= (value << offset % 8) as u8;
			let mut rem = value >> (8 - offset % 8);
			while rem != 0 {
				ind += 1;
				bytes[ind] |= rem as u8;
				rem >>= 8;
			}
		}
		_ => unreachable!(),
	}
}

fn get_field(value: &Value, offset: u16) -> bool {
	match value {
		Value::Uint(Uint::U8(base)) => *base >> offset & 1 == 1,
		Value::Uint(Uint::U16(base)) => *base >> offset & 1 == 1,
		Value::Uint(Uint::U32(base)) => *base >> offset & 1 == 1,
		Value::Uint(Uint::U64(base)) => *base >> offset & 1 == 1,
		Value::Bytes(bytes) => bytes[offset as usize / 8] >> offset % 8 & 1 == 1,
		_ => unreachable!(),
	}
}

fn parse_value(
	cur: &mut Cursor, offset: u16, type_: &BitFieldType, base: &mut Value,
	specified: &mut Value, ctx: Ctx,
) {
	let value = match type_ {
		BitFieldType::Atomic(size) => {
			let kind = core::fmt::from_fn(|f| write!(f, "`{size}` bit field"));
			let max =
				if size.get() == 64 { u64::MAX } else { 2u64.pow(size.get() as u32) - 1 };
			let Some(nb) = cur.int(&kind, 0, max) else { return };
			nb.0
		}
		BitFieldType::Typed(typeid) if *typeid == TypeId::BOOL => {
			cur.try_ident_kw("bool");
			let is_true = cur.try_symbol(KwTrue);
			if !is_true && !cur.try_symbol(KwFalse) {
				cur.expected("`bool` value");
			}
			is_true as u64
		}
		BitFieldType::Typed(typeid) => {
			let Some(item) =
				ctx.prov.get_file(typeid.ns()).and_then(|f| f.item_by_id(typeid.item))
			else {
				cur.error(
					format!("unresolved type `{}`", typeid.display(ctx.prov)),
					cur.span_here(),
				);
				return;
			};
			let bitfield = item.rich_notation().as_bitfield().unwrap();
			parse_entry_typespec(cur, typeid, ctx);
			if let Some(union) = item.as_union() {
				_ = cur.eat(Dot);
				let Some(var) = cur.ident() else { return };
				let Some(def) = union.variant_by_name(var.val) else {
					let msg = format!(
						"union `{}` doesnt contains \"{var}\" variant`",
						typeid.display(ctx.prov)
					);
					cur.error(msg, var.span);
					return;
				};
				def.tag().value() as u64
			} else {
				let target = || typeid.display(ctx.prov).to_string();
				parse_struct(cur, bitfield, offset, base, specified, &target, ctx);
				write_field(specified, 1, offset);
				return;
			}
		}
	};
	write_field(specified, 1, offset);
	write_field(base, value, offset);
}

fn skip_value(cur: &mut Cursor) -> bool {
	cur.try_symbol(Int) || cur.try_symbol(KwTrue) || cur.try_symbol(KwFalse) || {
		skip_typespec(cur);
		cur.skip_block(Block::Brace) || cur.try_symbol(Dot) && cur.try_ident().is_some()
	}
}

fn parse_struct(
	cur: &mut Cursor, bitfield: &BitField, offset: u16, value: &mut Value,
	specified: &mut Value, target: &dyn Fn() -> String, ctx: Ctx,
) {
	let start = cur.span_here();
	cur.delim_list::<(), ()>(Block::Brace, |cur| {
		let skip = cur.try_symbol(UnitComment);
		let Some(field) = cur.ident() else { return None };
		_ = cur.eat(Equal);
		if skip {
			skip_value(cur);
			return Some(());
		}
		let Some(def) = bitfield.field_by_name(field.val) else {
			cur.error(
				format!("`{}` doesnt contain \"{field}\" field", target()),
				field.span,
			);
			return Some(());
		};
		let offset = offset + def.offset();

		if get_field(specified, offset) {
			cur.error(format!("field \"{field}\" specified multiple times"), field.span);
			skip_value(cur);
		} else {
			parse_value(cur, offset, def.type_(), value, specified, ctx);
		}
		Some(())
	});
	if (bitfield.fields_iter())
		.any(|f| f.name() != "_" && !get_field(specified, offset + f.offset()))
	{
		cur.error("not all fields are specified".into(), start.join(cur.prev().span));
	}
}

pub(super) fn parse_bitfield(
	cur: &mut Cursor, bitfield: &BitField, target: &dyn Fn() -> String, ctx: Ctx,
) -> Result<Value, Error> {
	if !cur.test(BraceOpen) {
		return expected(cur, &format!("`{}` value", target()), ctx.place);
	}
	let mut value = match bitfield.target {
		BitFieldTarget::U8 => Value::Uint(Uint::U8(0)),
		BitFieldTarget::U16 => Value::Uint(Uint::U16(0)),
		BitFieldTarget::U32 => Value::Uint(Uint::U32(0)),
		BitFieldTarget::U64 => Value::Uint(Uint::U64(0)),
		BitFieldTarget::Arr => {
			Value::Bytes(vec![0; (bitfield.size() as usize).div_ceil(8)])
		}
		BitFieldTarget::Union => {
			return expected(cur, &format!("`{}` value", target()), ctx.place);
		}
		_ => unreachable!(),
	};
	let mut specified = value.clone();
	parse_struct(cur, bitfield, 0, &mut value, &mut specified, target, ctx);
	Ok(value)
}
