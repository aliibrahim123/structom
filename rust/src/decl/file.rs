use core::{mem, ops::Deref};

use alloc_crate::{sync::Arc, vec::Vec};
use compact_str::CompactString;
use thin_vec::ThinVec;

use crate::decl::{
	AssignError, DeclNs,
	id::ItemStore,
	item::{Item, ItemKind},
	items::{ItemId, SoftMut, TypeId, TypeIdError},
	rich::Metadata,
};

#[derive(Debug)]
pub struct DeclFile {
	pub(crate) ns: DeclNs,
	pub(crate) path: CompactString,
	items: ItemStore<Item, { u16::MAX as u32 }, false>,
	metadata: Metadata,
}
impl DeclFile {
	pub fn ns(&self) -> DeclNs {
		self.ns
	}
	pub fn path(&self) -> &str {
		&self.path
	}
	pub fn item_by_name(&self, name: &str) -> Option<&Item> {
		self.items.get_by_name(name)
	}
	pub fn item_by_id(&self, id: ItemId) -> Option<&Item> {
		self.items.get_by_id(id.0 as u32)
	}
	pub fn item_typeid(
		&self, id: ItemId, params: impl IntoIterator<Item = TypeId>,
	) -> Result<TypeId, TypeIdError> {
		let item = self.item_by_id(id).ok_or(TypeIdError::UnknownItem)?;
		if matches!(item.kind(), ItemKind::Reserved) {
			return Err(TypeIdError::Reserved);
		}
		let params = ThinVec::from_iter(params);
		if params.len() != item.generic_params().len() {
			return Err(TypeIdError::MismatchParams);
		}
		let mut typeid = TypeId::new_unchecked(self.ns, id);
		typeid.params = params;
		Ok(typeid)
	}
	pub fn items(&self) -> &[Item] {
		&self.items.items
	}
	pub fn iter(&self) -> impl Iterator<Item = &Item> + ExactSizeIterator {
		self.items.items.iter()
	}
	pub fn metadata(&self) -> &Metadata {
		&self.metadata
	}
}

#[derive(Debug)]
pub struct DeclFileBuilder(DeclFile);
impl DeclFileBuilder {
	fn new_with_id(ns: DeclNs, path: &str) -> Self {
		Self(DeclFile {
			ns,
			path: path.into(),
			items: ItemStore::new(),
			metadata: Metadata::new(),
		})
	}
	pub fn new(path: &str) -> Self {
		Self::new_with_id(DeclNs::new(), path)
	}
	pub fn new_batch<'path>(paths: impl IntoIterator<Item = &'path str>) -> Vec<Self> {
		let paths = Vec::from_iter(paths);
		let start = DeclNs::new_n(paths.len() as u64);
		let paths = paths.into_iter().enumerate().map(|(ind, path)| {
			return Self::new_with_id(DeclNs((start + ind as u64) as _), path);
		});
		paths.collect()
	}
	pub fn add_item(&mut self, item: Item) -> Result<ItemId, (Item, AssignError)> {
		self.0.items.add(item.name.clone(), item).map(|(item, id)| {
			item.id = ItemId(id as u16);
			item.id
		})
	}
	pub fn add_item_at(
		&mut self, item: Item, id: u16,
	) -> Result<ItemId, (Item, AssignError)> {
		self.0.items.add_at(item.name.clone(), item, id as usize).map(|(item, id)| {
			item.id = ItemId(id as u16);
			item.id
		})
	}
	pub fn reserve<'params>(
		&mut self, name: Option<&str>, id: Option<u16>,
		generic_params: impl IntoIterator<Item = &'params str>,
	) -> Result<ItemId, AssignError> {
		let mut item = Item::new_compact(
			CompactString::from(name.unwrap_or("_")),
			ItemKind::Reserved,
		);
		for param in generic_params {
			item.generic_params_mut().add(param)?;
		}
		match id {
			Some(id) => self.add_item_at(item, id).map_err(|(_, err)| err),
			None => self.add_item(item).map_err(|(_, err)| err),
		}
	}
	pub fn define_reserved(
		&mut self, id: ItemId, mut item: Item,
	) -> Result<(), AssignError> {
		let Some(index) = self.0.items.get_index(id.0 as u32) else {
			return Err(AssignError::UnassignedId);
		};
		let slot = self.0.items.items.get_mut(index as usize).unwrap();
		if !matches!(slot.kind, ItemKind::Reserved) {
			return Err(AssignError::UsedId);
		}
		item.id = id;
		mem::swap(&mut item.name, &mut slot.name);
		mem::swap(&mut item.generic_params, &mut slot.generic_params);
		*slot = item;
		Ok(())
	}
	pub fn soft_mut_item<'a>(&'a mut self, id: ItemId) -> Option<SoftMut<'a, Item>> {
		self.0.items.get_by_id_mut(id.0 as u32).map(SoftMut)
	}
	pub fn metadata_mut(&mut self) -> &mut Metadata {
		&mut self.0.metadata
	}
	pub fn finalize(self) -> Result<DeclFileBox, (Self, AssignError)> {
		if self.0.items.items.iter().any(|item| {
			return matches!(item.kind, ItemKind::Reserved) && item.name != "_";
		}) {
			return Err((self, AssignError::UnassignedId));
		}
		Ok(DeclFileBox(Arc::new(self.0)))
	}
}
impl Deref for DeclFileBuilder {
	type Target = DeclFile;
	fn deref(&self) -> &Self::Target {
		&self.0
	}
}

#[derive(Debug, Clone)]
pub struct DeclFileBox(pub(crate) Arc<DeclFile>);
impl Deref for DeclFileBox {
	type Target = DeclFile;
	fn deref(&self) -> &Self::Target {
		&self.0
	}
}
