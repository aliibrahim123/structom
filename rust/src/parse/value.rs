use core::ops::ControlFlow::{Break, Continue};

use alloc_crate::{borrow::Cow, format, string::ToString, vec::Vec};

use crate::{
	decl::{
		DeclFile, DeclNs, DeclProv,
		items::{Body, DeclFileBuilder, Fields, ItemId, TypeId},
		provider::LocalScope,
		rich::Metadata,
	},
	parse::{
		Span,
		base::{directiveless_meta, try_parse_typespec},
		head::Scope,
		token_cursor::*,
	},
	utils::BoolExt,
	value::Value,
};

pub fn parse_value(
	cur: &mut Cursor, typeid: &TypeId, only_builtin: bool, scope: &mut Scope,
) -> Value {
	parse_value_base(cur, typeid, only_builtin, scope, scope.prov)
}
pub fn parse_value_local(
	cur: &mut Cursor, typeid: &TypeId, scope: &mut Scope, file: &DeclFileBuilder,
) -> Value {
	parse_value_base(cur, typeid, false, scope, &LocalScope::new_build(file, scope.prov))
}

#[derive(Debug)]
enum LeafType<'a> {
	None,
	Builtin(&'a TypeId),
	Fields(&'a Fields),
}

fn parse_typespec(
	cur: &mut Cursor, scope: &mut Scope, prov: &dyn DeclProv,
) -> Option<(TypeId, Span)> {
	//scope.prov = prov;
	try_parse_typespec(cur, scope, true, &mut |_, _| Continue(Metadata::new()))
}

const ANY: &TypeId = &TypeId::ANY;

fn normalize_item<'a>(typeid: &'a TypeId, base: &'a TypeId) -> (Cow<'a, TypeId>, bool) {
	if typeid.ns() == DeclNs::GENERIC_PARAMS {
		let param = base.params().get(typeid.item().0 as usize).unwrap_or(ANY);
		(Cow::Borrowed(param), true)
	} else {
		let mut list = None;
		for (index, param) in typeid.params().iter().enumerate() {
			let (param, norm) =
				normalize_item(param, base.params().get(index).unwrap_or(&TypeId::ANY));
			if norm {
				let list = list.get_or_insert_with(|| {
					let mut list = Vec::<TypeId>::with_capacity(typeid.params().len());
					list[..index].clone_from_slice(&typeid.params()[..index]);
					list
				});
			}
		}
		todo!()
	}
}

fn resolve_leaf_type<'a>(
	cur: &mut Cursor, mut typeid: &'a TypeId, scope: &mut Scope, prov: &'a dyn DeclProv,
	start: Span,
) -> Option<LeafType<'a>> {
	let mut typeid_box = None;
	loop {
		let span = start.join(cur.prev().span);
		let display = typeid.display(prov);
		if *typeid == TypeId::ANY {
			if let Some((new, _)) = parse_typespec(cur, scope, prov) {
				typeid_box = Some(new);
				typeid = typeid_box.as_mut().unwrap();
			} else {
				return None;
			}
		} else if *typeid == TypeId::NONE {
			return Some(LeafType::None);
		} else if typeid.item() == ItemId::FAR {
			typeid = &typeid.params()[0]
		} else if typeid.is_builtin() {
			return Some(LeafType::Builtin(typeid));
		} else {
			let Some(item) = prov
				.get_file(typeid.ns())
				.and_then(|file| file.item_by_id(typeid.item()))
			else {
				cur.error(format!("unresolved type `{display}`",), span);
				return None;
			};
			if let Some(body) = item.as_struct() {
				match body {
					Body::Fields(fields) => return Some(LeafType::Fields(fields)),
					Body::Tagged(inner) => typeid = inner,
				}
			} else if let Some(union) = item.as_union() {
				_ = cur.eat(Dot);
				let Some(var) = cur.ident() else {
					return None;
				};
				match union.variant_by_name(var.val).map(|var| var.body()) {
					Some(Some(Body::Fields(fields))) => {
						return Some(LeafType::Fields(fields));
					}
					Some(Some(Body::Tagged(inner))) => typeid = inner,
					Some(None) => return Some(LeafType::None),
					None => {
						cur.error(
							format!("the variant \"{var}\" doesnt exist in `{display}`"),
							span,
						);
						return None;
					}
				}
			} else {
				cur.error(format!("reserved item"), span);
				return None;
			}
		}
	}
}

pub fn parse_value_base(
	cur: &mut Cursor, typeid: &TypeId, only_builtin: bool, scope: &mut Scope,
	prov: &dyn DeclProv,
) -> Value {
	let metadata = directiveless_meta(cur, scope);
	let skip = cur.try_symbol(UnitComment);

	let specified =
		try_parse_typespec(cur, scope, true, &mut |_, _| Continue(Metadata::new()));
	let (typeid, ignore) = specified.as_ref().map_or((typeid, false), |(spec, span)| {
		let exp = if *typeid != TypeId::ANY && spec != typeid {
			format_args!("`{}`", typeid.display(prov))
		} else if *typeid == TypeId::ANY && only_builtin && !spec.is_builtin() {
			format_args!("builtin type")
		} else {
			return (spec, false);
		};
		cur.error(format!("expected {exp}, got {}", spec.display(prov)), *span);
		(spec, true)
	});

	if cur.try_symbol(Dot) {
		let var = cur.ident();
	}

	cur.skip_until(|cur| cur.test(Comma) || cur.test(ParenClose) || cur.test(BraceClose));
	Value::None
}
