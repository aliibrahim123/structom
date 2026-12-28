use core::{fmt::Debug, pin::Pin};

use alloc_crate::{boxed::Box, vec::Vec};

#[cfg(feature = "fs-provider")]
mod fs;
mod list;

#[cfg(feature = "fs-provider")]
pub use fs::FsProv;
pub use list::{BatchList, GListFiles, GrowableList, List};

use crate::{
	decl::{DeclFile, DeclFileBox, DeclNs, file::DeclFileBuilder},
	value::Value,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
	NotFound,
	#[cfg(feature = "parse")]
	Parse(Vec<crate::parse::ParseError>),
	Other(Box<str>),
}
#[cfg(feature = "parse")]
impl From<crate::parse::ParseError> for ImportError {
	fn from(value: crate::parse::ParseError) -> Self {
		use alloc_crate::vec;
		Self::Parse(vec![value])
	}
}

pub enum ImportResult<'prov> {
	Ok(DeclFileBox),
	Future(
		Pin<Box<dyn Future<Output = Result<DeclFileBox, ImportError>> + 'prov + Send>>,
	),
	Err(ImportError),
}
impl Debug for ImportResult<'_> {
	fn fmt(&self, f: &mut alloc_crate::fmt::Formatter<'_>) -> alloc_crate::fmt::Result {
		match self {
			ImportResult::Ok(file) => f.debug_tuple("Ok").field(file).finish(),
			ImportResult::Future(_) => {
				f.debug_tuple("Future").field(&"<future>").finish()
			}
			ImportResult::Err(err) => f.debug_tuple("Err").field(err).finish(),
		}
	}
}

pub trait DeclProv {
	fn import_file<'file>(
		&'file self, path: &str, meta: Option<&Value>,
	) -> ImportResult<'file>;
	fn get_file(&self, ns: DeclNs) -> Option<&DeclFile>;
	fn get_file_box(&self, ns: DeclNs) -> Option<DeclFileBox>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Void;
impl DeclProv for Void {
	fn import_file<'file>(
		&'file self, _path: &str, _value: Option<&Value>,
	) -> ImportResult<'file> {
		ImportResult::Err(ImportError::Other(
			"the `Void` provider doesnt provide anything".into(),
		))
	}
	fn get_file(&self, _ns: DeclNs) -> Option<&DeclFile> {
		None
	}
	fn get_file_box(&self, _ns: DeclNs) -> Option<DeclFileBox> {
		None
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddError {
	DuplicateName,
	AddedBefore,
	NonContiguous,
}

#[derive(Debug, Clone)]
enum LocalFile<'build> {
	Box(DeclFileBox),
	Build(&'build DeclFileBuilder),
}

#[derive(Clone)]
pub struct LocalScope<'files> {
	local: LocalFile<'files>,
	provider: &'files dyn DeclProv,
}
impl LocalScope<'_> {
	pub fn new_box<'files>(
		local: DeclFileBox, provider: &'files dyn DeclProv,
	) -> LocalScope<'files> {
		LocalScope { local: LocalFile::Box(local), provider }
	}
	pub fn new_build<'files>(
		local: &'files DeclFileBuilder, provider: &'files dyn DeclProv,
	) -> LocalScope<'files> {
		LocalScope { local: LocalFile::Build(local), provider }
	}
	pub fn local(&self) -> &DeclFile {
		match &self.local {
			LocalFile::Box(file) => file,
			LocalFile::Build(file) => file,
		}
	}
	pub fn provider(&self) -> &dyn DeclProv {
		self.provider
	}
}
impl DeclProv for LocalScope<'_> {
	fn import_file<'file>(
		&'file self, path: &str, meta: Option<&Value>,
	) -> ImportResult<'file> {
		self.provider.import_file(path, meta)
	}
	fn get_file(&self, ns: DeclNs) -> Option<&DeclFile> {
		let local = self.local();
		if local.ns() == ns { Some(local) } else { self.provider.get_file(ns) }
	}

	fn get_file_box(&self, ns: DeclNs) -> Option<DeclFileBox> {
		if let LocalFile::Box(local) = &self.local
			&& local.ns() == ns
		{
			Some(local.clone())
		} else {
			self.provider.get_file_box(ns)
		}
	}
}
impl Debug for LocalScope<'_> {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		f.debug_struct("LocalFile")
			.field("file", &self.local)
			.field("fallback", &"...")
			.finish()
	}
}
