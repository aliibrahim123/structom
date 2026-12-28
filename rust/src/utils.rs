use core::ops::{BitAnd, BitOr, Shl, Shr};

use alloc_crate::{borrow::Cow, vec::Vec};
use thin_vec::ThinVec;

pub trait StrExt {
	fn char_at(&self, ind: usize) -> Option<char>;
	fn remove_all(&self, remove: &str, hint: bool) -> Cow<str>;
}

impl StrExt for str {
	fn char_at(&self, ind: usize) -> Option<char> {
		self.get(ind..)?.chars().next()
	}
	fn remove_all(&self, remove: &str, hint: bool) -> Cow<str> {
		if hint { Cow::Owned(self.replace(remove, "")) } else { Cow::Borrowed(self) }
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

use core::{
	marker::PhantomData,
	ptr,
	sync::atomic::{AtomicPtr, Ordering},
};

use alloc_crate::boxed::Box;

#[derive(Debug)]
pub struct OnceBox<T> {
	ptr: AtomicPtr<T>,
	_owns: PhantomData<Option<Box<T>>>,
}

unsafe impl<T: Send + Sync> Sync for OnceBox<T> {}

impl<T> OnceBox<T> {
	pub const fn new() -> Self {
		Self { ptr: AtomicPtr::new(ptr::null_mut()), _owns: PhantomData }
	}

	pub fn get_or_init(&self, init: impl FnOnce() -> T) -> &T {
		let mut current = self.ptr.load(Ordering::Acquire);
		if current.is_null() {
			let new = Box::into_raw(Box::new(init()));
			current = match self.ptr.compare_exchange(
				ptr::null_mut(),
				new,
				Ordering::AcqRel,
				Ordering::Acquire,
			) {
				Ok(_) => new,
				Err(winner) => {
					drop(unsafe { Box::from_raw(new) });
					winner
				}
			};
		}
		unsafe { &*current }
	}
}

impl<T> Drop for OnceBox<T> {
	fn drop(&mut self) {
		let ptr = *self.ptr.get_mut();
		if !ptr.is_null() {
			drop(unsafe { Box::from_raw(ptr) });
		}
	}
}
