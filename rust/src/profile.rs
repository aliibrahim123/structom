use core::{
	fmt::{Display, Write},
	ops::{BitAnd, BitOr, BitOrAssign, Not},
};

use crate::utils::bit_flag;

bit_flag! { Profile(u16) {
	NONE,
	OBJ(has_obj),
	BIN(has_bin),
	BIN_SEG(has_bin_seg),
	DECL(has_decl),
	DECL_GEN(has_decl_gen),
	RICH(has_rich),
	RICH_UUID(has_rich_uuid),
	RICH_INST(has_rich_inst),
	RICH_DUR(has_rich_dur),
	RICH_BINT(has_rich_bint),
	RICH_DEC(has_rich_dec),
	RICH_COLOR(has_rich_color),
	RICH_BITFIELD(has_rich_bitfield),
	RICH_UNITFIELD(has_rich_unitfield)
}}

impl Profile {
	const OBJ_GRP: u16 = Self::OBJ.0;
	const BIN_GRP: u16 = Self::BIN.0 | Self::BIN_SEG.0;
	const DECL_GRP: u16 = Self::DECL.0 | Self::DECL_GEN.0;
	const RICH_GRP: u16 = Self::RICH.0
		| Self::RICH_UUID.0
		| Self::RICH_INST.0
		| Self::RICH_DUR.0
		| Self::RICH_BINT.0
		| Self::RICH_DEC.0
		| Self::RICH_COLOR.0
		| Self::RICH_BITFIELD.0
		| Self::RICH_UNITFIELD.0;

	pub fn new() -> Self {
		Self::default()
	}

	pub const fn supported() -> Self {
		let value = if cfg!(feature = "parse") { Self::OBJ.0 } else { 0 }
			| if cfg!(feature = "bin") { Self::BIN.0 | Self::BIN_SEG.0 } else { 0 }
			| (Self::DECL.0 | Self::DECL_GEN.0 | Self::RICH.0)
			| (Self::RICH_UUID.0 | Self::RICH_INST.0 | Self::RICH_DUR.0)
			| (Self::RICH_BINT.0 | Self::RICH_DEC.0 | Self::RICH_COLOR.0)
			| if cfg!(feature = "rich-bitfield") { Self::RICH_BITFIELD.0 } else { 0 }
			| if cfg!(feature = "rich-unitfield") { Self::RICH_UNITFIELD.0 } else { 0 };
		Self(value)
	}

	pub fn supports(self, required: Profile) -> bool {
		(self & required) == required
	}

	pub fn obj(self) -> Option<Obj> {
		self.has_obj().then_some(Obj(self.0 & Self::OBJ_GRP))
	}
	pub fn bin(self) -> Option<Bin> {
		self.has_bin().then_some(Bin(self.0 & Self::BIN_GRP))
	}
	pub fn decl(self) -> Option<Decl> {
		self.has_decl().then_some(Decl(self.0 & Self::DECL_GRP))
	}
	pub fn rich(self) -> Option<Rich> {
		self.has_rich().then_some(Rich(self.0 & Self::RICH_GRP))
	}

	pub fn with_obj(mut self, obj: Option<Obj>) -> Self {
		self.0 = (self.0 & !Self::OBJ_GRP) | obj.map_or(0, |o| o.0);
		self
	}
	pub fn with_bin(mut self, bin: Option<Bin>) -> Self {
		self.0 = (self.0 & !Self::BIN_GRP) | bin.map_or(0, |b| b.0);
		self
	}
	pub fn with_decl(mut self, decl: Option<Decl>) -> Self {
		self.0 = (self.0 & !Self::DECL_GRP) | decl.map_or(0, |d| d.0);
		self
	}
	pub fn with_rich(mut self, rich: Option<Rich>) -> Self {
		self.0 = (self.0 & !Self::RICH_GRP) | rich.map_or(0, |r| r.0);
		self
	}
}

impl Display for Profile {
	fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
		let mut is_first = true;
		write_group(f, self.obj(), &mut is_first)?;
		write_group(f, self.bin(), &mut is_first)?;
		write_group(f, self.decl(), &mut is_first)?;
		write_group(f, self.rich(), &mut is_first)?;
		Ok(())
	}
}
fn write_group(
	f: &mut core::fmt::Formatter<'_>, group: Option<impl Display>, is_first: &mut bool,
) -> core::fmt::Result {
	if let Some(group) = group {
		if !*is_first {
			f.write_char('_')?;
		}
		Display::fmt(&group, f)?;
		*is_first = false;
	}
	Ok(())
}

macro_rules! group {
	(struct $name:ident, $display_name:literal, $flag_field:ident, $group_field:ident,
		[$(($feat:ident, $feat_flag:ident, $feat_const:ident)),*]
	) => {
		#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
		pub struct $name(u16);
		impl $name {
			pub fn new() -> Self {
				Self::default()
			}

			$(pub const $feat_const: Self = Self(Profile::$feat_flag.0 | Profile::$flag_field.0);)*
			$(pub fn $feat(self) -> bool {
				self.0 & Profile::$feat_flag.0 != 0
			})*
		}
		impl Default for $name {
			fn default() -> Self {
				Self(Profile::$flag_field.0)
			}
		}
		impl Not for $name {
			type Output = Self;
			fn not(self) -> Self::Output {
				Self(!self.0 & Profile::$group_field | Profile::$flag_field.0)
			}
		}
		impl BitOr for $name {
			type Output = Self;
			fn bitor(self, rhs: Self) -> Self::Output {
				Self(self.0 | rhs.0)
			}
		}
		impl BitOrAssign for $name {
			fn bitor_assign(&mut self, rhs: $name) {
				self.0 |= rhs.0
			}
		}
		impl BitOr<$name> for Profile {
			type Output = Profile;
			fn bitor(self, rhs: $name) -> Profile { Profile(self.0 | rhs.0) }
		}
		impl BitOrAssign<$name> for Profile {
			fn bitor_assign(&mut self, rhs: $name) {
				self.0 |= rhs.0
			}
		}
		impl BitAnd for $name {
			type Output = Self;
			fn bitand(self, rhs: Self) -> Self::Output {
				Self(self.0 & rhs.0)
			}
		}
		impl From<$name> for Profile {
			fn from(value: $name) -> Self {
				Self(value.0)
			}
		}
		impl Display for $name {
			#[allow(unused)]
			fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
				f.write_str($display_name)?;
				if self.0 != Profile::$flag_field.0 {
					f.write_char('{')?;
					let mut first = true;
					$(write_feat(f, stringify!($feat_display), self.$feat(), &mut first)?;)*
					f.write_char('}')?;
				}
				Ok(())
			}
		}
	};
}

fn write_feat(
	f: &mut core::fmt::Formatter<'_>, feat: &str, enabled: bool, is_first: &mut bool,
) -> core::fmt::Result {
	if enabled {
		if !*is_first {
			f.write_char(',')?;
		}
		f.write_str(feat)?;
		*is_first = false;
	}
	Ok(())
}

group!(struct Obj, "obj", OBJ, OBJ_GRP, []);

group!(struct Bin, "bin", BIN, BIN_GRP, [(segments, BIN_SEG, SEG)]);

group!(struct Decl, "decl", DECL, DECL_GRP, [(generics, DECL_GEN, GEN)]);

group!(struct Rich, "rich", RICH, RICH_GRP, [
	(uuid, RICH_UUID, UUID),
	(inst, RICH_INST, INST),
	(dur, RICH_DUR, DUR),
	(bint, RICH_BINT, BINT),
	(dec, RICH_DEC, DEC),
	(color, RICH_COLOR, COLOR),
	(bitfield, RICH_BITFIELD, BITFIELD),
	(unitfield, RICH_UNITFIELD, UNITFIELD)
]);

#[cfg(feature = "parse")]
mod parse {
	use core::str::FromStr;

	use alloc_crate::vec::Vec;

	use crate::parse::{
		ParseError,
		head::parse_profile,
		lex::{str_cursor::StrCursor, tokens::Source},
	};

	use super::*;
	impl FromStr for Profile {
		type Err = Vec<ParseError>;
		fn from_str(s: &str) -> Result<Self, Self::Err> {
			let mut errors = Vec::new();
			let source = Source::new(s, "input");
			let mut cur = StrCursor::new(&source, None, &mut errors);
			let profile = parse_profile(&mut cur, None, false).0;
			match errors.is_empty() {
				true => Ok(profile),
				false => Err(errors),
			}
		}
	}
}
