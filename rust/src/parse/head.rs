use core::ops::{BitAnd, BitOrAssign};

use alloc_crate::{format, vec::Vec};
use compact_str::CompactString;
use hashbrown::hash_map::Entry;

use crate::{
	decl::{
		DeclFileBox, DeclNs, DeclProv,
		items::{ItemId, TypeId},
		provider::{ImportError, ImportResult, Void},
		rich::Metadata,
	},
	parse::{
		Span,
		lex::{
			literal::Str,
			str_cursor::{Ident, StrCursor},
			token_cursor::*,
			tokens::Block,
		},
		meta::{Directive, MetaContext, meta_loop},
		value::parse_value,
	},
	profile::{Bin, Decl, Profile, Rich},
	utils::{HashMap, OnceBox},
	value::Value,
};

#[derive(Debug)]
struct Import<'src> {
	path: Str<'src>,
	ns: Option<Ident<'src>>,
	items: Option<Vec<Ident<'src>>>,
	meta: Option<Value>,
}

fn parse_import<'src>(
	cur: &mut Cursor<'src, '_>, scope: &mut Scope,
) -> Option<Import<'src>> {
	cur.delim(Block::Paren, |cur| {
		let path = cur.str()?;
		cur.comma_unless_end();

		let second_param_start = cur.off;
		let (ns, items) = if cur.try_ident_kw("as") {
			(cur.ident(), None)
		} else {
			let imports = cur.try_delim_list(Block::Bracket, |cur| {
				let skip = cur.try_symbol(UnitComment);
				cur.ident().filter(|_| !skip)
			});
			(None, imports)
		};
		if second_param_start != cur.off {
			cur.comma_unless_end();
		}

		let meta = cur.test(BraceOpen).then(|| {
			parse_value(cur, &TypeId::map(TypeId::ANY, TypeId::ANY), scope, &Void)
		});
		Some(Import { path, ns, items, meta })
	})
}

enum UnknownFeat<'_ref> {
	Ignore,
	Error,
	Collect(&'_ref mut HashMap<CompactString, UnresolvedKind>),
}
fn unkown_feat<'src>(
	unkown: &mut UnknownFeat, feat: &Ident, group_ident: &Ident, cur: &mut StrCursor,
) -> bool {
	match unkown {
		UnknownFeat::Ignore => false,
		UnknownFeat::Error => {
			cur.error(
				format!("profile feature \"{group_ident}.{feat}\" is not supported"),
				feat.span,
			);
			true
		}
		UnknownFeat::Collect(set) => {
			set.insert(feat.val.into(), UnresolvedKind::Rich);
			false
		}
	}
}
fn parse_group<'src, G: Default + BitOrAssign + BitAnd<Output = G> + PartialEq + Copy>(
	cur: &mut StrCursor, group_ident: &Ident, group: &mut Option<G>,
	features: &[(&str, G)], unknown: &mut UnknownFeat,
) -> bool {
	if group.is_some() {
		cur.error(format!("duplicate profile group \"{group_ident}\""), group_ident.span);
	}
	let group = group.get_or_insert_default();
	let mut unsupported = false;
	if cur.try_char('{') {
		while !cur.test('}') && !cur.is_end() {
			let Some(feat) = cur.eat_ident() else {
				cur.skip();
				continue;
			};
			if let Some(&(name, feat_on)) = features.iter().find(|(n, _)| feat == n) {
				if *group & feat_on == feat_on {
					cur.error(
						format!("profile feature \"{group_ident}.{name}\" is duplicated"),
						feat.span,
					);
				}
				*group |= feat_on;
			} else {
				unsupported |= unkown_feat(unknown, &feat, group_ident, cur)
			}
			if !cur.try_char(',') && !cur.test('}') {
				cur.expected("`,`");
			}
		}
		_ = cur.eat('}');
	}
	unsupported
}

const BIN_FEATS: &[(&str, Bin)] = &[("seg", Bin::SEG)];
const DECL_FEATS: &[(&str, Decl)] = &[("gen", Decl::GEN)];
const RICH_FEATS: &[(&str, Rich)] = &[
	("inst", Rich::INST),
	("dur", Rich::DUR),
	("uuid", Rich::UUID),
	("bint", Rich::BINT),
	("dec", Rich::DEC),
	("color", Rich::COLOR),
	("bitfield", Rich::BITFIELD),
	("unitfield", Rich::UNITFIELD),
];

pub(crate) fn parse_profile(
	cur: &mut StrCursor, scope: Option<&mut Scope>, emit_unsupported: bool,
) -> (Profile, bool) {
	let (mut obj, mut bin, mut decl, mut rich) = (None, None, None, None);
	let (mut unkown_normal, mut unknown_rich) = if emit_unsupported {
		(UnknownFeat::Error, UnknownFeat::Collect(&mut scope.unwrap().unresolved))
	} else {
		(UnknownFeat::Ignore, UnknownFeat::Ignore)
	};
	let mut unsupported = false;
	while !cur.is_end() {
		let Some(group) = cur.eat_ident() else {
			cur.skip();
			continue;
		};
		unsupported |= match group.val {
			"obj" => parse_group(cur, &group, &mut obj, &[], &mut unkown_normal),
			"bin" => parse_group(cur, &group, &mut bin, BIN_FEATS, &mut unkown_normal),
			"decl" => parse_group(cur, &group, &mut decl, DECL_FEATS, &mut unkown_normal),
			"rich" => parse_group(cur, &group, &mut rich, RICH_FEATS, &mut unknown_rich),
			name => {
				if emit_unsupported {
					cur.error(format!("invalid profile group \"{name}\""), group.span);
				}
				emit_unsupported
			}
		};
		if !cur.try_char(',') && !cur.is_end() {
			cur.expected("`,`");
		}
	}
	let profile =
		Profile::new().with_obj(obj).with_bin(bin).with_decl(decl).with_rich(rich);
	(profile, unsupported)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnresolvedKind {
	NameSpace,
	Import,
	Item,
	Rich,
}

#[derive(Debug, Default)]
pub(crate) struct Scope<'src> {
	pub(crate) namespaces: HashMap<&'src str, DeclFileBox>,
	pub(crate) unnamespaced: Vec<DeclFileBox>,
	pub(crate) top: HashMap<CompactString, (DeclNs, ItemId, u16)>,

	pub(crate) generics: Vec<&'src str>,

	pub(crate) unresolved: HashMap<CompactString, UnresolvedKind>,
	pub(crate) profile: Profile,
}
impl Scope<'_> {
	pub(crate) fn new(profile: Profile) -> Self {
		Self { profile, ..Default::default() }
	}
	pub(crate) fn builtin() -> &'static Self {
		static SCOPE: OnceBox<Scope> = OnceBox::new();
		SCOPE.get_or_init(|| Self::default())
	}
}

fn parse_head<'src>(
	cur: &mut Cursor<'src, '_>, do_meta: bool, scope: &mut Scope<'src>,
) -> Result<(Metadata, Vec<Import<'src>>), ()> {
	let mut imports = Vec::new();
	let mut metadata = Metadata::new();
	while let Some((directive, span)) =
		meta_loop(cur, MetaContext::Root, do_meta.then_some(&mut metadata), scope)
	{
		match directive {
			Directive::Import => {
				if let Some(import) = parse_import(cur, scope) {
					imports.push(import);
				}
			}
			Directive::Profile => {
				if cur.delim(Block::Paren, |cur| {
					let str = cur.str()?;
					let (request, unsuported) =
						parse_profile(&mut cur.enter_str(&str), Some(scope), true);
					let request = request.with_bin(None);
					let supported = cur.options.allowed_profile;
					scope.profile |= request;
					if !supported.supports(request) {
						cur.error(format!("unsupported profile \"{str}\""), str.span);
					}
					Some(unsuported | !supported.supports(request))
				}) == Some(true)
				{
					return Err(());
				}
			}
			_ => directive.invalid_place(cur, span, true),
		}
	}
	Ok((metadata, imports))
}

fn import_res_into_file(
	res: Result<DeclFileBox, ImportError>, path: &Str, cur: &mut Cursor,
) -> Result<DeclFileBox, ()> {
	match res {
		Ok(file) => Ok(file),
		Err(ImportError::NotFound) => {
			cur.error(format!("file \"{path}\" not found"), path.span);
			Err(())
		}
		Err(ImportError::Parse(errors)) => {
			cur.errors.extend(errors);
			Err(())
		}
		Err(ImportError::Other(msg)) => {
			cur.error(format!("while importing \"{path}\": {msg}"), path.span);
			Err(())
		}
	}
}
fn add_specified_imports(
	items: &[Ident], file: Result<DeclFileBox, ()>, scope: &mut Scope, cur: &mut Cursor,
) {
	for item in items {
		let Entry::Vacant(entry) = scope.top.entry(item.val.into()) else {
			cur.error(
				format!("multiple imported items with the same name \"{item}\"",),
				item.span,
			);
			continue;
		};
		if scope.namespaces.contains_key(item.val) {
			cur.error(
				format!("imported item \"{item}\" conflict with a namespace"),
				item.span,
			)
		}
		if let Ok(file) = &file {
			let Some(def) = file.item_by_name(&item.val) else {
				cur.error(format!("importing undefined item \"{item}\""), item.span);
				scope.unresolved.insert(item.val.into(), UnresolvedKind::Import);
				continue;
			};
			entry.insert_entry((file.ns(), def.id, def.generic_params().len() as u16));
		} else {
			scope.unresolved.insert(item.val.into(), UnresolvedKind::Import);
		}
	}
}
fn add_import<'src>(
	res: Result<DeclFileBox, ImportError>, import: &Import<'src>,
	scope: &mut Scope<'src>, cur: &mut Cursor,
) {
	let Import { path, ns, items, .. } = import;
	let file = import_res_into_file(res, path, cur);

	if let Some(ns) = ns {
		let Entry::Vacant(entry) = scope.namespaces.entry(&ns.val) else {
			cur.error(
				format!("multiple imports into the same namespace \"{ns}\""),
				ns.span,
			);
			return;
		};
		if scope.top.contains_key(ns.val) {
			cur.error(
				format!("namescape \"{ns}\" conflict with an imported item"),
				ns.span,
			);
		}
		if let Ok(file) = file {
			entry.insert_entry(file);
		} else {
			scope.unresolved.insert(ns.val.into(), UnresolvedKind::NameSpace);
		}
	} else if let Some(items) = items {
		add_specified_imports(items, file, scope, cur);
	} else if let Ok(file) = file {
		scope.unnamespaced.push(file)
	}
}

pub(crate) fn resolve_head<'src>(
	cur: &mut Cursor<'src, '_>, do_meta: bool, scope: &mut Scope<'src>,
	prov: &dyn DeclProv,
) -> Result<Metadata, ()> {
	let (metadata, imports) = parse_head(cur, do_meta, scope)?;
	for import in imports {
		match prov.import_file(&import.path.val, import.meta.as_ref()) {
			ImportResult::Ok(file) => add_import(Ok(file), &import, scope, cur),
			ImportResult::Err(err) => add_import(Err(err), &import, scope, cur),
			ImportResult::Future(_) => cur.error(
				"async imports are not supported in non async parse functions".into(),
				Span::EMPTY,
			),
		};
	}
	Ok(metadata)
}

pub(crate) async fn resolve_head_async<'src>(
	cur: &mut Cursor<'src, '_>, do_meta: bool, scope: &mut Scope<'src>,
	prov: &(dyn DeclProv + Sync),
) -> Result<Metadata, ()> {
	let (metadata, imports) = parse_head(cur, do_meta, scope)?;
	for import in imports {
		match prov.import_file(&import.path.val, import.meta.as_ref()) {
			ImportResult::Ok(file) => add_import(Ok(file), &import, scope, cur),
			ImportResult::Err(err) => add_import(Err(err), &import, scope, cur),
			ImportResult::Future(future) => add_import(future.await, &import, scope, cur),
		};
	}
	Ok(metadata)
}
