use core::{
	hash::{BuildHasher, Hash},
	ops::{Index, IndexMut},
};

use alloc_crate::boxed::Box;

use crate::{utils::Hasher, value::Value};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Map(Box<MapRep>);
#[cfg(not(feature = "indexmap"))]
type MapRep = HashMap<Value, Value>;
#[cfg(feature = "indexmap")]
type MapRep = indexmap::IndexMap<Value, Value, Hasher>;
impl Map {
	pub fn new() -> Self {
		Self(Box::new(MapRep::default()))
	}
	pub fn with_capacity(capacity: usize) -> Self {
		Self(Box::new(MapRep::with_capacity_and_hasher(capacity, Hasher::default())))
	}
	pub fn len(&self) -> usize {
		self.0.len()
	}
	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
	pub fn get(&self, key: &Value) -> Option<&Value> {
		self.0.get(key)
	}
	pub fn get_mut(&mut self, key: &Value) -> Option<&mut Value> {
		self.0.get_mut(key)
	}
	pub fn contains_key(&self, key: &Value) -> bool {
		self.0.contains_key(key)
	}
	pub fn insert(&mut self, key: Value, value: Value) -> Option<Value> {
		self.0.insert(key, value)
	}
	pub fn remove(&mut self, key: &Value) -> Option<Value> {
		#[cfg(not(feature = "indexmap"))]
		return self.0.remove(key);
		#[cfg(feature = "indexmap")]
		return self.0.swap_remove(key);
	}
	#[cfg(feature = "indexmap")]
	pub fn remove_preserve_order(&mut self, key: &Value) -> Option<Value> {
		self.0.shift_remove(key)
	}
	pub fn clear(&mut self) {
		self.0.clear()
	}
	pub fn keys(&self) -> Keys<'_> {
		Keys(self.0.keys())
	}
	pub fn values(&self) -> Values<'_> {
		Values(self.0.values())
	}
	pub fn values_mut(&mut self) -> ValuesMut<'_> {
		ValuesMut(self.0.values_mut())
	}
	pub fn iter(&self) -> Iter<'_> {
		Iter(self.0.iter())
	}
	pub fn iter_mut(&mut self) -> IterMut<'_> {
		IterMut(self.0.iter_mut())
	}
	pub fn into_iter(self) -> IntoIter {
		IntoIter(self.0.into_iter())
	}
}
impl Index<&Value> for Map {
	type Output = Value;
	fn index(&self, index: &Value) -> &Self::Output {
		self.0.index(index)
	}
}
impl IndexMut<&Value> for Map {
	fn index_mut(&mut self, index: &Value) -> &mut Self::Output {
		self.0.index_mut(index)
	}
}
impl Hash for Map {
	fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
		#[cfg(all(feature = "hardened", feature = "std"))]
		let build = {
			static S: alloc_crate::sync::OnceLock<
				foldhash::quality::SeedableRandomState,
			> = alloc_crate::sync::OnceLock::new();
			S.get_or_init(foldhash::quality::SeedableRandomState::random)
		};
		#[cfg(not(all(feature = "hardened", feature = "std")))]
		let build = foldhash::quality::FixedState::with_seed(0);

		let mut combined: u64 = 0;
		for (key, value) in self.iter() {
			combined = combined.wrapping_add(build.hash_one((key, value)));
		}
		state.write_usize(self.len());
		state.write_u64(combined);
	}
}
macro_rules! map_iters {
	 [$($name:ident $(<$life:lifetime>)? ($iter:ident, $item:ty)),*] => {
		$(#[cfg(not(feature = "indexmap"))]
		#[derive(Debug)]
		pub struct $name$(<$life>)?(hashbrown::hash_map::$iter<$($life,)? Value, Value>);
		#[cfg(feature = "indexmap")]
		#[derive(Debug)]
		pub struct $name$(<$life>)?(indexmap::map::$iter<$($life,)? Value, Value>);
		impl$(<$life>)? Iterator for $name $(<$life>)? {
			type Item = $item;
			fn next(&mut self) -> Option<Self::Item> {
				self.0.next()
			}
			fn size_hint(&self) -> (usize, Option<usize>) {
				self.0.size_hint()
			}
		}
		impl$(<$life>)? ExactSizeIterator for $name $(<$life>)? {
			fn len(&self) -> usize {
				self.0.len()
			}
		})*
	}
}
map_iters![
	Keys<'a>(Keys, &'a Value),
	Values<'a>(Values, &'a Value),
	ValuesMut<'a>(ValuesMut, &'a mut Value),
	Iter<'a>(Iter, (&'a Value, &'a Value)),
	IterMut<'a>(IterMut, (&'a Value, &'a mut Value)),
	IntoIter(IntoIter, (Value, Value))
];

impl FromIterator<(Value, Value)> for Map {
	fn from_iter<I: IntoIterator<Item = (Value, Value)>>(iter: I) -> Self {
		Self(Box::new(MapRep::from_iter(iter)))
	}
}
impl Extend<(Value, Value)> for Map {
	fn extend<I: IntoIterator<Item = (Value, Value)>>(&mut self, iter: I) {
		self.0.extend(iter);
	}
}
