use core::{
	fmt::Display,
	ops::ControlFlow::{Break, Continue},
};

use alloc_crate::{borrow::Cow, format, string::ToString, vec::Vec};

use crate::{
	decl::{
		DeclFile, DeclNs, DeclProv,
		items::{Body, DeclFileBuilder, Fields, Item, ItemId, TypeId, Union},
		provider::LocalScope,
		rich::Metadata,
	},
	parse::{
		Span,
		base::{directiveless_meta, skip_typeid, try_parse_typespec},
		head::Scope,
		token_cursor::{self, *},
		tokens::{Block, Sign, Token, TokenKind},
	},
	utils::BoolExt,
	value::Value,
};

pub fn parse_value(
	cur: &mut Cursor, typeid: &TypeId, only_builtin: bool, scope: &mut Scope,
	prov: &dyn DeclProv,
) -> Value {
	parse_base(cur, typeid, only_builtin, scope, prov)
}
pub fn parse_value_local(
	cur: &mut Cursor, typeid: &TypeId, scope: &mut Scope, file: &DeclFileBuilder,
	prov: &dyn DeclProv,
) -> Value {
	parse_base(cur, typeid, false, scope, &LocalScope::new_build(file, prov))
}

#[derive(Debug)]
enum LeafKind<'a> {
	None,
	Builtin,
	Fields(&'a Fields),
	Union(&'a Union),
	Rich(&'a Item),
}

fn parse_typespec<'a>(cur: &mut Cursor, scope: &mut Scope) -> Option<(TypeId, Span)> {
	try_parse_typespec(cur, scope, true, &mut |_, _| Continue(Metadata::new()))
}

const ANY: &TypeId = &TypeId::ANY;

fn resolve_leaf_type<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, scope: &mut Scope, prov: &'a dyn DeclProv,
) -> Option<(Cow<'a, TypeId>, LeafKind<'a>)> {
	let mut typeid = Cow::<'a, _>::Borrowed(typeid);
	let leaf_type = loop {
		let span = cur.span_here();
		if *typeid == TypeId::ANY {
			if let Some((new, _)) = parse_typespec(cur, scope) {
				typeid = Cow::Owned(new);
			} else {
				return None;
			}
		} else if *typeid == TypeId::NONE {
			break LeafKind::None;
		} else if typeid.is_builtin() && typeid.item() == ItemId::FAR {
			typeid = match typeid {
				Cow::Borrowed(t) => Cow::Borrowed(&t.params()[0]),
				Cow::Owned(mut t) => Cow::Owned(t.params.swap_remove(0)),
			};
		} else if typeid.is_builtin() {
			break LeafKind::Builtin;
		} else {
			let Some(item) = prov
				.get_file(typeid.ns())
				.and_then(|file| file.item_by_id(typeid.item()))
			else {
				cur.error(format!("unresolved type `{}`", typeid.display(prov)), span);
				return None;
			};
			if item.rich_notation().is_rich() {
				break LeafKind::Rich(item);
			} else if let Some(body) = item.as_struct() {
				match body {
					Body::Fields(fields) => break LeafKind::Fields(fields),
					Body::Tagged(inner) => match typeid {
						Cow::Borrowed(t) => typeid = inner.resolve_params(t.params()),
						Cow::Owned(t) => {
							typeid =
								Cow::Owned(inner.resolve_params(t.params()).into_owned())
						}
					},
				}
			}
		}
	};
	Some((typeid, leaf_type))
}

fn skip_value(cur: &mut Cursor) -> Option<Value> {
	while skip_typeid(cur) || cur.try_symbol(Dot) && cur.try_ident().is_some() {}
	if let Some(Int | Float | StrTk | KwFalse | KwTrue | KwNone | Bytes) =
		cur.peek().map(|token| token.kind.tag())
	{
		cur.skip();
	} else {
		cur.skip_block(Block::Brace);
		cur.skip_block(Block::Bracket);
	}
	Some(Value::None)
}

fn parse_none(cur: &mut Cursor) -> Option<Value> {
	_ = cur.eat(KwNone);
	Some(Value::None)
}
fn parse_bool(cur: &mut Cursor) -> Option<Value> {
	if cur.try_symbol(KwFalse) {
		Some(Value::Bool(false))
	} else if cur.try_symbol(KwTrue) {
		Some(Value::Bool(true))
	} else {
		cur.expected(["`false`", "`true`"]);
		None
	}
}

fn parse_int(cur: &mut Cursor, type_: ItemId) -> Option<Value> {
	let (kind, min, max) = match type_ {
		ItemId::U8 => ("`u8` value", 0, u8::MAX as u64),
		ItemId::U16 => ("`u16` value", 0, u16::MAX as u64),
		ItemId::U32 => ("`u32` value", 0, u32::MAX as u64),
		ItemId::U64 => ("`u64` value", 0, u64::MAX),
		ItemId::I8 => ("`i8` value", i8::MIN as i64, i8::MAX as u64),
		ItemId::I16 => ("`i16` value", i16::MIN as i64, i16::MAX as u64),
		ItemId::I32 => ("`i32` value", i32::MIN as i64, i32::MAX as u64),
		ItemId::I64 => ("`i64` value", i64::MIN, i64::MAX as u64),
		_ => unreachable!(),
	};
	let (mag, is_neg, _) = cur.int(kind, min, max)?;
	let signed = || if is_neg { mag.wrapping_neg() as i64 } else { mag as i64 };
	Some(match type_ {
		ItemId::U8 => Value::from(mag as u8),
		ItemId::U16 => Value::from(mag as u16),
		ItemId::U32 => Value::from(mag as u32),
		ItemId::U64 => Value::from(mag),
		ItemId::I8 => Value::from(signed() as i8),
		ItemId::I16 => Value::from(signed() as i16),
		ItemId::I32 => Value::from(signed() as i32),
		ItemId::I64 => Value::from(signed()),
		_ => unreachable!(),
	})
}

fn parse_builtin(cur: &mut Cursor, typeid: &TypeId) -> Option<Value> {
	let typ = typeid.item();
	todo!()
}
fn parse_fields(cur: &mut Cursor, typeid: &TypeId, fields: &Fields) -> Option<Value> {
	Some(Value::None)
}

fn parse_body<'a>(
	cur: &mut Cursor, typeid: &'a TypeId, scope: &mut Scope, prov: &'a dyn DeclProv,
) -> Option<Value> {
	match resolve_leaf_type(cur, typeid, scope, prov) {
		Some((_, LeafKind::None)) => Some(Value::None),
		Some((typeid, LeafKind::Builtin)) => parse_builtin(cur, &typeid),
		Some((typeid, LeafKind::Fields(fields))) => parse_fields(cur, &typeid, fields),
		Some((typeid, LeafKind::Union(union))) => {
			_ = cur.eat(Dot);
			let Some(name) = cur.ident() else { return skip_value(cur) };
			let Some(var) = union.variant_by_name(name.val) else {
				let msg = format!(
					"union `{} doesnt contains \"{name}\" variant`",
					typeid.display(prov)
				);
				cur.error(msg, name.span);
				return skip_value(cur);
			};
			match var.body() {
				Some(Body::Tagged(inner)) => {
					parse_body(cur, &inner.resolve_params(typeid.params()), scope, prov)
				}
				Some(Body::Fields(fields)) => parse_fields(cur, &typeid, fields),
				None => Some(Value::None),
			}
			.map(|value| Value::variant(var.tag(), value))
		}
		Some((typeid, LeafKind::Rich(item))) => {
			if let Some(value) = parse_body(cur, &typeid, scope, prov) {
				Some(value)
			} else {
				fn resolve_rich() -> Option<Value> {
					todo!()
				}
				resolve_rich()
			}
		}
		None => skip_value(cur),
	}
}

fn parse_base(
	cur: &mut Cursor, typeid: &TypeId, only_builtin: bool, scope: &mut Scope,
	prov: &dyn DeclProv,
) -> Value {
	let metadata = directiveless_meta(cur, scope);
	let skip = cur.try_symbol(UnitComment);

	let specified =
		try_parse_typespec(cur, scope, true, &mut |_, _| Continue(Metadata::new()));
	let (typeid, ignore) = specified.as_ref().map_or((typeid, false), |(spec, span)| {
		if !spec.is(typeid) {
			let exp = typeid.display(prov);
			cur.error(format!("expected `{exp}`, got `{}`", spec.display(prov)), *span);
			(spec, true)
		} else {
			(spec, false)
		}
	});

	cur.skip_until(|cur| cur.test(Comma) || cur.test(ParenClose) || cur.test(BraceClose));
	Value::None
}
