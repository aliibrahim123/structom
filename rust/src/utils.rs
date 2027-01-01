use core::{
	marker::PhantomData,
	ptr,
	sync::atomic::{AtomicPtr, Ordering},
};

use alloc_crate::{borrow::Cow, boxed::Box, vec::Vec};
use thin_vec::ThinVec;

pub(crate) trait StrExt {
	fn char_at(&self, ind: usize) -> Option<char>;
	fn remove_all(&self, remove: &str, hint: bool) -> Cow<'_, str>;
}

impl StrExt for str {
	fn char_at(&self, ind: usize) -> Option<char> {
		self.get(ind..)?.chars().next()
	}
	fn remove_all(&self, remove: &str, hint: bool) -> Cow<'_, str> {
		if hint { Cow::Owned(self.replace(remove, "")) } else { Cow::Borrowed(self) }
	}
}

#[cfg(all(feature = "hardened", feature = "std"))]
pub(crate) type Hasher = alloc_crate::hash::RandomState;

#[cfg(not(all(feature = "hardened", feature = "std")))]
pub(crate) type Hasher = foldhash::fast::RandomState;

pub(crate) type HashMap<K, V> = hashbrown::HashMap<K, V, Hasher>;

pub(crate) trait VecLike<T> {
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

macro_rules! bit_flag {
	($name:ident($word:ty){$NONE:ident, $($vis:vis $flag:ident($get:ident)),*}) => {
		#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
		pub struct $name($word);
		impl $name {
			pub const $NONE: Self = Self(0);
			const ALL: Self = Self($(Self::$flag.0)|*);
			bit_flag!(@first $($vis $flag($get))*);
		}
		impl core::ops::Not for $name {
			type Output = Self;
			fn not(self) -> Self::Output {
				Self(!self.0 & Self::ALL.0)
			}
		}
		impl core::ops::BitOr for $name {
			type Output = Self;
			fn bitor(self, rhs: Self) -> Self::Output {
				Self(self.0 | rhs.0)
			}
		}
		impl core::ops::BitOrAssign for $name {
			fn bitor_assign(&mut self, rhs: $name) {
				self.0 |= rhs.0
			}
		}
		impl core::ops::BitAnd for $name {
			type Output = Self;
			fn bitand(self, rhs: Self) -> Self::Output {
				Self(self.0 & rhs.0)
			}
		}
		impl core::ops::BitAndAssign for $name {
			fn bitand_assign(&mut self, rhs: $name) {
				self.0 &= rhs.0
			}
		}
		impl core::fmt::Debug for $name {
			fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
				if *self == Self::$NONE {
					return f.write_str(stringify!($NONE));
				}
				let mut is_first = true;
				$(if self.$get() {
					if !is_first { f.write_str(" | ")? }
					is_first = false;
					f.write_str(stringify!($flag))?;
				})*
				Ok(())
			}
		}
	};
	(@first $vis:vis $flag:ident($get:ident) $($($rest:tt)+)?) => {
		$vis const $flag: Self = Self(1);
		$vis fn $get(self) -> bool {
			self.0 & Self::$flag.0 != 0
		}
		$(bit_flag!(@rest $flag $($rest)* );)?
	};
	(@rest $prev:ident $vis:vis $flag:ident($get:ident) $($($rest:tt)+)?) => {
		$vis const $flag: Self = Self(Self::$prev.0 << 1);
		$vis fn $get(self) -> bool {
			self.0 & Self::$flag.0 != 0
		}
		$(bit_flag!(@rest $flag $($rest)* );)?
	}
}
pub(crate) use bit_flag;

#[derive(Debug)]
pub(crate) struct OnceBox<T> {
	ptr: AtomicPtr<T>,
	_owns: PhantomData<Option<Box<T>>>,
}

unsafe impl<T: Send + Sync> Sync for OnceBox<T> {}

impl<T> OnceBox<T> {
	pub(crate) const fn new() -> Self {
		Self { ptr: AtomicPtr::new(ptr::null_mut()), _owns: PhantomData }
	}

	pub(crate) fn get_or_init(&self, init: impl FnOnce() -> T) -> &T {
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
