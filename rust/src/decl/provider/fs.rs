use core::cell::RefCell;

use alloc_crate::{
	fs::{canonicalize, read_to_string},
	io::Error as IoError,
	io::ErrorKind,
	path::{Path, PathBuf},
	string::ToString,
	vec::Vec,
};
use compact_str::CompactString;

use crate::{
	decl::{
		DeclFile, DeclFileBox, DeclNs, DeclProv,
		provider::{GListFiles, GrowableList, ImportError, ImportResult},
	},
	parse::{ParseOptions, parse_decl_file},
	value::Value,
};

#[derive(Debug, Clone)]
pub struct FsProv {
	root: PathBuf,
	parsing: RefCell<Vec<CompactString>>,
	list: GrowableList,
}
impl FsProv {
	pub fn new(root: impl AsRef<Path>) -> Result<FsProv, IoError> {
		let root = canonicalize(root)?;
		Ok(Self { root, list: GrowableList::new(), parsing: RefCell::new(Vec::new()) })
	}
	pub fn root(&self) -> &Path {
		&self.root
	}
	pub fn files(&self) -> GListFiles<'_> {
		self.list.files()
	}
	pub fn files_count(&self) -> usize {
		self.list.file_count()
	}
}
impl DeclProv for FsProv {
	fn import_file<'file>(
		&'file self, path: &str, _meta: Option<&Value>,
	) -> ImportResult<'file> {
		let path = self.root.join(path);
		let Some(path_str) = path.to_str() else {
			return ImportResult::Err(ImportError::Other("path is not utf8".into()));
		};
		if let ImportResult::Ok(file) = self.list.import_file(path_str, None) {
			return ImportResult::Ok(file);
		}

		let path = match canonicalize(&path) {
			Ok(path) => path,
			Err(err) if err.kind() == ErrorKind::NotFound => {
				return ImportResult::Err(ImportError::NotFound);
			}
			Err(err) => {
				return ImportResult::Err(ImportError::Other(err.to_string().into()));
			}
		};

		if !path.starts_with(&self.root) {
			return ImportResult::Err(ImportError::Other(
				"path is outside the root".into(),
			));
		}

		if self.parsing.borrow().iter().any(|path| path == path_str) {
			return ImportResult::Err(ImportError::Other(
				"detected circular import".into(),
			));
		}

		let src = match read_to_string(&path) {
			Ok(src) => src,
			Err(err) => {
				return ImportResult::Err(ImportError::Other(err.to_string().into()));
			}
		};
		self.parsing.borrow_mut().push(path_str.into());
		let res =
			parse_decl_file(&src, path_str, ParseOptions::default(), self).into_result();
		self.parsing.borrow_mut().pop();
		let file = match res {
			Ok(src) => src.finalize().unwrap(),
			Err(err) => return ImportResult::Err(ImportError::Parse(err)),
		};

		_ = self.list.add(file.clone());
		ImportResult::Ok(file)
	}
	fn get_file_box(&self, ns: DeclNs) -> Option<DeclFileBox> {
		self.list.get_file_box(ns)
	}
	fn get_file(&self, ns: DeclNs) -> Option<&DeclFile> {
		self.list.get_file(ns)
	}
}
