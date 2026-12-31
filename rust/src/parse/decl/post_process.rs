use core::num::NonZeroU16;
use core::{iter::repeat_n, mem, num::NonZeroUsize, ops::ControlFlow::Continue};

#[cfg(feature = "rich-unitfield")]
use alloc_crate::prelude::v1::println;
use alloc_crate::{
	format,
	string::{String, ToString},
	vec::Vec,
};
use gramex::Matcher;

#[cfg(feature = "rich-bitfield")]
use crate::decl::rich::{BitField, BitFieldType};
#[cfg(feature = "rich-unitfield")]
use crate::decl::{
	private::unit_def_typeid,
	rich::{Unit, UnitField},
};
#[cfg(feature = "rich-bitfield")]
use crate::parse::typespec;
use crate::{
	decl::{
		AssignError, DeclProv,
		items::{DeclFileBuilder, FieldId, Fields, ItemId, SoftMut, TypeId, VariantTag},
		provider::{LocalScope, Void},
		rich::{NotationError, RichNotation},
	},
	parse::{
		Span,
		decl::directives::PostRichDirectives,
		head::Scope,
		lex::{str_cursor::Ident, token_cursor::*, tokens::Block},
		meta::{Directive, directiveless_meta},
		value::{parse_value, parse_value_local},
	},
	value::Value,
};

#[derive(Debug)]
pub(super) struct FieldDefault {
	pub(super) id: FieldId,
	pub(super) offset: usize,
	pub(super) value: Value,
}

#[derive(Debug)]
pub(super) struct VarPostProc {
	pub(super) tag: VariantTag,
	pub(super) rich: PostRichDirectives,
	pub(super) fields_defaults: Vec<FieldDefault>,
}

#[derive(Debug)]
pub(super) struct PostProcess {
	pub(super) id: ItemId,
	pub(super) default: Option<(usize, Value)>,
	pub(super) rich: PostRichDirectives,
	pub(super) fields_defaults: Vec<FieldDefault>,
	pub(super) variants_procs: Vec<VarPostProc>,
}
impl PostProcess {
	pub(super) fn is_some(&self) -> bool {
		self.default.is_some()
			|| self.rich.is_some()
			|| !self.fields_defaults.is_empty()
			|| !self.variants_procs.is_empty()
	}
}

#[derive(Clone, Copy)]
enum RichOwner {
	Item(ItemId),
	Variant(ItemId, VariantTag),
}

fn rich_notation(file: &mut DeclFileBuilder, owner: RichOwner) -> &mut RichNotation {
	match owner {
		RichOwner::Item(id) => file.soft_mut_item(id).unwrap().rich_notation_mut(),
		RichOwner::Variant(id, tag) => {
			let u = file.soft_mut_item(id).unwrap().as_union().unwrap();
			u.variant_mut(tag).unwrap().rich_notation_mut()
		}
	}
}

#[cfg(feature = "rich-bitfield")]
fn report_bitfield_field_error(
	cur: &mut Cursor, err: AssignError, name: &Ident, typespec_span: Span,
	bitfield_span: Span,
) {
	match err {
		AssignError::DuplicateName => {
			cur.error(format!("multiple fields with the same name \"{name}\""), name.span)
		}
		AssignError::FullCapacity => {
			cur.error("all bitfield size has been used".into(), bitfield_span)
		}
		AssignError::InvalidType | AssignError::UnresolvedType => {
			let ty = cur.src.source_of(typespec_span);
			cur.error(format!("type \"{ty}\" is not a bitfield"), typespec_span)
		}
		_ => unreachable!(),
	}
}

#[cfg(feature = "rich-bitfield")]
fn parse_bitfield_field(
	cur: &mut Cursor, bitfield: &mut BitField, span: Span, file: &mut DeclFileBuilder,
	scope: &mut Scope, prov: &dyn DeclProv,
) -> Option<()> {
	let skip = cur.try_symbol(UnitComment);
	let Some(name) = cur.ident() else { return None };
	_ = cur.eat(Colon);

	let (type_, type_span) =
		if let Some((val, _, _)) = cur.try_int(&"bitfield field size", 1, 64) {
			(BitFieldType::Atomic(NonZeroU16::new(val as u16).unwrap()), Span::EMPTY)
		} else {
			typespec::parse_typespec(cur, scope, false, &mut |cur, _| {
				Continue(directiveless_meta(cur, cur.options.decl_annot.metadata()))
			})
			.map(|(ty, span)| (BitFieldType::Typed(ty), span))?
		};

	if !skip {
		match bitfield.add(name.val, type_, &LocalScope::new_build(&file, prov)) {
			Ok(_) => {}
			Err(err) => report_bitfield_field_error(cur, err, &name, type_span, span),
		}
	}

	Some(())
}

#[cfg(feature = "rich-bitfield")]
fn invalid_bitfield_error(file: &DeclFileBuilder, owner: RichOwner, size: u16) -> String {
	let word = match owner {
		RichOwner::Item(id) => {
			let item = file.item_by_id(id).unwrap();
			if let Some(body) = item.as_struct() {
				body.as_tagged().unwrap().display(&Void).to_string()
			} else {
				let tag_type = item.as_union().unwrap().tag_type();
				if tag_type.bits() as u16 >= size {
					return "the `bitfield` directive can not have fields on unions"
						.into();
				}
				tag_type.type_name().unwrap().into()
			}
		}
		RichOwner::Variant(id, tag) => {
			let union = file.item_by_id(id).unwrap().as_union().unwrap();
			let body = union.variant_by_tag(tag).unwrap().body().unwrap();
			body.as_tagged().unwrap().display(&Void).to_string()
		}
	};
	format!("`{word}` can not fit `{size}` bit bitfield")
}

#[cfg(feature = "rich-bitfield")]
fn resolve_bitfield(
	cur: &mut Cursor, body_off: NonZeroUsize, file: &mut DeclFileBuilder,
	scope: &mut Scope, span: Span, owner: RichOwner, prov: &dyn DeclProv,
) {
	cur.off = body_off.into();
	let Some((bitfield, has_size, size)) = cur.delim(Block::Paren, |cur| {
		let has_size = cur.test(Int);
		let size = match cur.try_int(&"bitfield size", 0, u16::MAX as u64) {
			Some((val, _, _)) => val as u16,
			None => rich_notation(file, owner).caps.bitfield_size,
		};
		if has_size {
			cur.comma_unless_end();
		}

		let mut bitfield = BitField::new(size);
		cur.try_delim_list::<(), ()>(Block::Brace, |cur| {
			parse_bitfield_field(cur, &mut bitfield, span, file, scope, prov)
		});

		Some((bitfield, has_size, size))
	}) else {
		unreachable!()
	};

	let rich_notation = rich_notation(file, owner);
	match rich_notation.add_bitfield(bitfield, !has_size) {
		Ok(_) => {}
		Err((_, NotationError::Existing)) => {
			cur.error("multiple rich notation on the same type".into(), span)
		}
		Err((_, NotationError::Disallowed)) => {
			Directive::Bitfield.invalid_place(cur, span, false)
		}
		Err((_, NotationError::Invalid)) => {
			cur.error(invalid_bitfield_error(file, owner, size), span)
		}
	}
}

#[cfg(feature = "rich-unitfield")]
fn resolve_unit_names<'a>(
	names: &'a Value, unitfield: &UnitField, cur: &mut Cursor, span: Span,
) -> Vec<&'a str> {
	let names_value = names.as_slice().unwrap();
	let mut names = Vec::with_capacity(names_value.len());
	for name in names_value {
		let name = name.as_str().unwrap();
		if unitfield.unit_by_name(name).is_some() {
			cur.error(format!("multiple units with the same name \"{name}\""), span);
			continue;
		}
		if names.contains(&name) {
			cur.error(format!("duplicate unit name \"{name}\""), span);
			continue;
		}
		names.push(name)
	}
	names
}

#[cfg(feature = "rich-unitfield")]
fn resolve_unitfield(
	cur: &mut Cursor, body: NonZeroUsize, file: &mut DeclFileBuilder, scope: &mut Scope,
	span: Span, owner: RichOwner,
) {
	let unitfield = match rich_notation(file, owner).add_unitfield() {
		Ok(unitfield) => unitfield,
		Err(NotationError::Existing) => {
			cur.error("multiple rich notation on the same type".into(), span);
			return;
		}
		Err(NotationError::Disallowed) => {
			Directive::Unitfield.invalid_place(cur, span, false);
			return;
		}
		Err(_) => unreachable!(),
	};

	cur.off = body.into();
	let typeid = TypeId::list(unit_def_typeid(unitfield.unit_type()));
	let units = cur.with_builtin_opts(|cur| {
		cur.delim(Block::Paren, |cur| Some(parse_value(cur, &typeid, scope, &Void)))
			.unwrap()
	});
	let Some(units) = units.into_list() else { return };
	for mut def in units {
		let Some(def) = def.as_struct_mut() else { continue };
		let Some(names) = def.take_field(FieldId(0)) else { continue };
		let names = resolve_unit_names(&names, &unitfield, cur, span);
		let Some(mult) = def.take_field(FieldId(1)) else { continue };
		let min = def.take_field(FieldId(2)).filter(|value| !value.is_none());
		let max = def.take_field(FieldId(3)).filter(|value| !value.is_none());
		let unit = Unit::with_bounds(names, mult, min, max);
		_ = unitfield.add(unit);
	}
}

fn resolve_rich(
	cur: &mut Cursor, dirs: &PostRichDirectives, owner: RichOwner,
	file: &mut DeclFileBuilder, scope: &mut Scope, prov: &dyn DeclProv,
) {
	#[cfg(feature = "rich-bitfield")]
	if let Some((span, body)) = dirs.bitfield {
		resolve_bitfield(cur, body, file, scope, span, owner, prov);
	}
	#[cfg(feature = "rich-unitfield")]
	if let Some((span, body)) = dirs.unitfield {
		resolve_unitfield(cur, body, file, scope, span, owner);
	}
}
pub(super) fn rich_post_process(
	cur: &mut Cursor, process: &PostProcess, file: &mut DeclFileBuilder,
	scope: &mut Scope, prov: &dyn DeclProv,
) {
	let id = process.id;
	resolve_rich(cur, &process.rich, RichOwner::Item(id), file, scope, prov);

	for VarPostProc { tag, rich, .. } in &process.variants_procs {
		resolve_rich(cur, rich, RichOwner::Variant(id, *tag), file, scope, prov);
	}
}
fn resolve_fields_defaults(
	cur: &mut Cursor, defaults: &mut [FieldDefault], fields: &Fields,
	file: &DeclFileBuilder, scope: &mut Scope, prov: &dyn DeclProv,
) {
	for FieldDefault { id, offset, value } in defaults {
		cur.rewind(*offset);
		let typeid = fields.field_by_id(*id).unwrap().typeid();
		*value = parse_value_local(cur, typeid, scope, file, prov);
		if !cur.test(Comma) && !cur.test(BraceClose) {
			cur.expected(Comma.expected())
		}
	}
}
pub(super) fn resolve_defaults(
	cur: &mut Cursor, process: &mut PostProcess, file: &mut DeclFileBuilder,
	scope: &mut Scope, prov: &dyn DeclProv,
) {
	let PostProcess { id: item_id, default, fields_defaults, variants_procs, .. } =
		process;
	let item = file.item_by_id(*item_id).unwrap();
	if let Some((body, value)) = default {
		let params = repeat_n(TypeId::ANY, item.generic_params().len());
		let typeid = TypeId::with_params_unchecked(file.ns(), *item_id, params);
		cur.off = *body;
		*value = cur
			.delim(Block::Paren, |cur| {
				Some(parse_value_local(cur, &typeid, scope, file, prov))
			})
			.unwrap_or_default();
	}
	if !fields_defaults.is_empty() {
		let fields = item.as_struct().unwrap().as_fields().unwrap();
		resolve_fields_defaults(cur, fields_defaults, fields, file, scope, prov)
	}
	for VarPostProc { tag, fields_defaults, .. } in variants_procs {
		if !fields_defaults.is_empty() {
			let var = item.as_union().unwrap().variant_by_tag(*tag).unwrap();
			let fields = var.body().unwrap().as_fields().unwrap();
			resolve_fields_defaults(cur, fields_defaults, fields, file, scope, prov)
		}
	}
}

fn commit_fields_defaults(defaults: &mut [FieldDefault], mut fields: SoftMut<Fields>) {
	for FieldDefault { id, value, .. } in defaults {
		fields.reborrow().field_mut(*id).unwrap().set_default_value(mem::take(value));
	}
}
pub(super) fn commit_defaults(process: &mut PostProcess, file: &mut DeclFileBuilder) {
	let PostProcess { id: item_id, default, fields_defaults, variants_procs, .. } =
		process;
	let mut item = file.soft_mut_item(*item_id).unwrap();
	if let Some((_, value)) = default {
		item.set_default_value(mem::take(value));
	}
	if !fields_defaults.is_empty() {
		let fields = item.reborrow().as_struct().unwrap().as_fields().unwrap();
		commit_fields_defaults(fields_defaults, fields)
	}
	if !variants_procs.is_empty() {
		let mut union = item.as_union().unwrap();
		for variant_proc in variants_procs {
			if !variant_proc.fields_defaults.is_empty() {
				let variant = union.reborrow().variant_mut(variant_proc.tag).unwrap();
				commit_fields_defaults(
					&mut variant_proc.fields_defaults,
					variant.body().unwrap().as_fields().unwrap(),
				);
			}
		}
	}
}
