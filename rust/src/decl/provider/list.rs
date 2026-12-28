use core::{
	cell::{RefCell, UnsafeCell},
	fmt::Debug,
	ops::Deref,
};

use alloc_crate::{boxed::Box, vec::Vec};
use compact_str::CompactString;
use hashbrown::hash_map::Entry;

use crate::{
	decl::{
		DeclFile, DeclFileBox, DeclNs, DeclProv,
		provider::{AddError, ImportError, ImportResult},
	},
	utils::HashMap,
	value::Value,
};

#[derive(Debug, Clone, Default)]
pub struct List {
	files: Vec<DeclFileBox>,
	name_index: HashMap<CompactString, usize>,
	ns_index: HashMap<DeclNs, usize>,
}
impl List {
	pub fn new() -> List {
		Self::default()
	}
	pub fn add(&mut self, file: DeclFileBox) -> Result<(), AddError> {
		let Entry::Vacant(name_entry) = self.name_index.entry(file.path.clone()) else {
			return Err(AddError::DuplicateName);
		};
		let Entry::Vacant(ns_entry) = self.ns_index.entry(file.ns()) else {
			return Err(AddError::AddedBefore);
		};
		name_entry.insert_entry(self.files.len());
		ns_entry.insert_entry(self.files.len());
		self.files.push(file);
		Ok(())
	}
	pub fn add_multiple(
		&mut self, files: impl IntoIterator<Item = DeclFileBox>,
	) -> Result<(), AddError> {
		for file in files {
			self.add(file)?;
		}
		Ok(())
	}
	pub fn files(&self) -> &[DeclFileBox] {
		&self.files
	}
	pub fn files_iter(&self) -> core::slice::Iter<'_, DeclFileBox> {
		self.files.iter()
	}
}
impl DeclProv for List {
	fn import_file<'file>(
		&'file self, path: &str, _meta: Option<&Value>,
	) -> ImportResult<'file> {
		match self.name_index.get(path) {
			Some(&index) => ImportResult::Ok(self.files[index].clone()),
			None => ImportResult::Err(ImportError::NotFound),
		}
	}
	fn get_file(&self, ns: DeclNs) -> Option<&DeclFile> {
		self.ns_index.get(&ns).map(|&index| self.files[index].deref())
	}
	fn get_file_box(&self, ns: DeclNs) -> Option<DeclFileBox> {
		self.ns_index.get(&ns).map(|&index| self.files[index].clone())
	}
}

#[derive(Debug, Default, Clone)]
struct ListIndex {
	name_index: HashMap<CompactString, usize>,
	ns_index: HashMap<DeclNs, usize>,
}

#[derive(Default)]
pub struct GrowableList {
	files: UnsafeCell<Vec<DeclFileBox>>,
	index: RefCell<ListIndex>,
}
impl Clone for GrowableList {
	fn clone(&self) -> Self {
		Self {
			files: UnsafeCell::new(unsafe { (*self.files.get()).clone() }),
			index: self.index.clone(),
		}
	}
}
impl GrowableList {
	pub fn new() -> GrowableList {
		Self::default()
	}
	pub fn add(&self, file: DeclFileBox) -> Result<(), AddError> {
		let index = &mut *self.index.borrow_mut();
		let Entry::Vacant(name_entry) = index.name_index.entry(file.path.clone()) else {
			return Err(AddError::DuplicateName);
		};
		let Entry::Vacant(ns_entry) = index.ns_index.entry(file.ns()) else {
			return Err(AddError::AddedBefore);
		};
		let len = unsafe { (*self.files.get()).len() };
		name_entry.insert_entry(len);
		ns_entry.insert_entry(len);
		unsafe { (*self.files.get()).push(file) }
		Ok(())
	}
	pub fn add_multiple(
		&self, files: impl IntoIterator<Item = DeclFileBox>,
	) -> Result<(), AddError> {
		for file in files {
			self.add(file)?;
		}
		Ok(())
	}
	fn index_file(&self, ind: usize) -> Option<&DeclFileBox> {
		unsafe { (&*self.files.get()).get(ind) }
	}
	pub fn files(&self) -> GListFiles<'_> {
		GListFiles { list: self, ind: 0, end: self.file_count() }
	}
	pub fn file_count(&self) -> usize {
		unsafe { (&*self.files.get()).len() }
	}
}
impl DeclProv for GrowableList {
	fn import_file<'file>(
		&'file self, path: &str, _value: Option<&Value>,
	) -> ImportResult<'file> {
		match self.index.borrow().name_index.get(path) {
			Some(&index) => ImportResult::Ok(self.index_file(index).unwrap().clone()),
			None => ImportResult::Err(ImportError::NotFound),
		}
	}
	fn get_file(&self, ns: DeclNs) -> Option<&DeclFile> {
		let ns_index = &self.index.borrow().ns_index;
		ns_index.get(&ns).map(|&index| self.index_file(index).unwrap().deref())
	}
	fn get_file_box(&self, ns: DeclNs) -> Option<DeclFileBox> {
		let ns_index = &self.index.borrow().ns_index;
		ns_index.get(&ns).map(|&index| self.index_file(index).unwrap().clone())
	}
}
impl Debug for GrowableList {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		f.debug_struct("GrowableList")
			.field("files", &unsafe { &*self.files.get() })
			.field("index", &*self.index.borrow())
			.finish()
	}
}
#[derive(Debug, Clone)]
pub struct GListFiles<'a> {
	list: &'a GrowableList,
	ind: usize,
	end: usize,
}
impl<'a> Iterator for GListFiles<'a> {
	type Item = &'a DeclFile;
	fn next(&mut self) -> Option<Self::Item> {
		if self.ind >= self.end {
			return None;
		}
		let file = self.list.index_file(self.ind).unwrap().deref();
		self.ind += 1;
		Some(file)
	}
}
impl<'a> ExactSizeIterator for GListFiles<'a> {
	fn len(&self) -> usize {
		self.end - self.ind
	}
}
impl<'a> DoubleEndedIterator for GListFiles<'a> {
	fn next_back(&mut self) -> Option<Self::Item> {
		if self.ind >= self.end {
			return None;
		}
		let file = self.list.index_file(self.end - 1).unwrap().deref();
		self.end -= 1;
		Some(file)
	}
}

#[derive(Debug, Clone)]
pub struct BatchList {
	start: u64,
	files: Box<[DeclFileBox]>,
	name_index: HashMap<CompactString, usize>,
}
impl BatchList {
	pub fn new(files: impl IntoIterator<Item = DeclFileBox>) -> Result<Self, AddError> {
		let files = Box::from_iter(files);
		let start = files.get(0).map_or(0u64, |file| file.ns().value());
		if files.iter().enumerate().any(|(ind, f)| f.ns().value() != start + ind as u64) {
			return Err(AddError::NonContiguous);
		}
		let name_index =
			files.iter().map(|f| (f.path.clone(), (f.ns.value() - start) as _)).collect();
		Ok(Self { start, files, name_index })
	}
	pub fn start(&self) -> DeclNs {
		DeclNs(self.start as _)
	}
	pub fn files(&self) -> &[DeclFileBox] {
		&self.files
	}
	pub fn files_iter(&self) -> core::slice::Iter<'_, DeclFileBox> {
		self.files.iter()
	}
}
impl DeclProv for BatchList {
	fn import_file<'file>(
		&'file self, path: &str, _value: Option<&Value>,
	) -> ImportResult<'file> {
		match self.name_index.get(path) {
			Some(&index) => ImportResult::Ok(self.files[index].clone()),
			None => ImportResult::Err(ImportError::NotFound),
		}
	}
	fn get_file(&self, ns: DeclNs) -> Option<&DeclFile> {
		self.files.get(ns.0.checked_sub(self.start as _)? as usize).map(|f| f.deref())
	}
	fn get_file_box(&self, ns: DeclNs) -> Option<DeclFileBox> {
		self.files.get(ns.0.checked_sub(self.start as _)? as usize).map(|f| f.clone())
	}
}
