use core::num::NonZeroU16;

use alloc_crate::vec::Vec;
use thin_vec::ThinVec;

pub trait StrExt {
	fn char_at(&self, ind: usize) -> Option<char>;
}

impl StrExt for str {
	fn char_at(&self, ind: usize) -> Option<char> {
		self.get(ind..)?.chars().next()
	}
}

pub trait BoolExt {
	fn and_then<T>(self, fun: impl FnOnce() -> Option<T>) -> Option<T>;
}
impl BoolExt for bool {
	fn and_then<T>(self, fun: impl FnOnce() -> Option<T>) -> Option<T> {
		match self {
			true => fun(),
			false => None,
		}
	}
}

#[cfg(all(feature = "hardened", feature = "std"))]
pub type Hasher = alloc_crate::hash::RandomState;

#[cfg(not(all(feature = "hardened", feature = "std")))]
pub type Hasher = foldhash::fast::RandomState;

pub type HashMap<K, V> = hashbrown::HashMap<K, V, Hasher>;

pub trait VecLike<T> {
	fn push(&mut self, val: T);
}
impl<T> VecLike<T> for Vec<T> {
	fn push(&mut self, val: T) {
		self.push(val)
	}
}
impl<T> VecLike<T> for ThinVec<T> {
	fn push(&mut self, val: T) {
		self.push(val)
	}
}
impl<T> VecLike<T> for () {
	fn push(&mut self, _val: T) {}
}
