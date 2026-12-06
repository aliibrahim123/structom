use alloc_crate::{vec, vec::Vec};

use crate::value::macro_dump::{from_impl, try_from_impl};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Inst {
	pub secs: i64,
	pub nanos: u32,
}
impl Inst {
	pub fn new(secs: i64, nanos: u32) -> Option<Self> {
		if nanos >= 1_000_000_000 {
			return None;
		}
		Some(Self { secs, nanos })
	}
}
#[cfg(feature = "std")]
from_impl!(alloc_crate::time::SystemTime => Inst, |value| {
	let (secs, nanos) = match value.duration_since(alloc_crate::time::UNIX_EPOCH) {
		Ok(dur) => (dur.as_secs() as i64, dur.subsec_nanos()),
		Err(err) => {
			let dur = err.duration();
			let (secs, nanos) = (dur.as_secs() as i64, dur.subsec_nanos());
			if nanos == 0 { (-secs, 0) } else { (-secs - 1, 1_000_000_000 - nanos) }
		}
	};
	Inst { secs, nanos }
});
#[cfg(feature = "integ-chrono")]
from_impl!(@[TZ: chrono::TimeZone] chrono::DateTime<TZ> => Inst, |value| {
	let value = value.to_utc();
	Inst { secs: value.timestamp(), nanos: value.timestamp_subsec_nanos() }
});
#[cfg(feature = "integ-chrono")]
from_impl!(Inst => chrono::DateTime<chrono::Utc>, |value| {
	chrono::DateTime::from_timestamp(value.secs, value.nanos).unwrap()
});
#[cfg(feature = "integ-jiff")]
from_impl!(jiff::Timestamp => Inst, |value| {
	let (secs, nanos) = (value.as_second(), value.subsec_nanosecond());
	if nanos < 0 {
		Inst{ secs: secs - 1, nanos: (nanos + 1_000_000_000) as u32 }
	} else {
		Inst { secs, nanos: nanos as u32 }
	}
});
#[cfg(feature = "integ-jiff")]
from_impl!(jiff::ZonedDateTime => Inst, |value| value.timestamp().into());
#[cfg(feature = "integ-jiff")]
from_impl!(Inst => jiff::Timestamp, |value| {
	jiff::Timestamp::new(value.secs, value.nanos as i32).unwrap()
});
#[cfg(feature = "integ-jiff")]
from_impl!(Inst => jiff::ZonedDateTime, |value| {
	jiff::Timestamp::from(value).to_zoned_datetime(jiff::tz::TimeZone::UTC)
});

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dur {
	pub secs: i64,
	pub nanos: u32,
}
impl Dur {
	pub fn new(secs: i64, nanos: u32) -> Option<Self> {
		if nanos >= 1_000_000_000 {
			return None;
		}
		Some(Self { secs, nanos })
	}
}
try_from_impl!(core::time::Duration => Dur, |value| {
	let secs = i64::try_from(value.as_secs()).map_err(|_| ())?;
	Ok(Dur { secs, nanos: value.subsec_nanos() })
});
try_from_impl!(Dur => core::time::Duration, |value| {
	let secs = u64::try_from(value.secs).map_err(|_| ())?;
	Ok(core::time::Duration::new(secs, value.nanos))
});
#[cfg(feature = "integ-chrono")]
from_impl!(chrono::TimeDelta => Dur, |value| {
	let (secs, nanos) = (value.num_seconds(), value.subsec_nanos());
	if nanos < 0 {
		Dur { secs: secs - 1, nanos: (nanos + 1_000_000_000) as u32 }
	} else {
		Dur { secs, nanos: nanos as u32 }
	}
});
#[cfg(feature = "integ-chrono")]
try_from_impl!(Dur => chrono::TimeDelta, |value| {
	chrono::TimeDelta::new(value.secs, value.nanos).ok_or(())
});
#[cfg(feature = "integ-jiff")]
from_impl!(jiff::SignedDuration => Dur, |value| {
	let (secs, nanos) = (value.as_secs(), value.subsec_nanos());
	if nanos < 0 {
		Dur { secs: secs - 1, nanos: (nanos + 1_000_000_000) as u32 }
	} else {
		Dur { secs, nanos: nanos as u32 }
	}
});
#[cfg(feature = "integ-jiff")]
from_impl!(Dur => jiff::SignedDuration, |value| {
	jiff::SignedDuration::new(value.secs, value.nanos as i32)
});

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bint(pub Vec<u8>);
impl Default for Bint {
	fn default() -> Self {
		Bint(vec![0])
	}
}
from_impl!(Vec<u8> => Bint, |value| Bint(value));
from_impl!(Bint => Vec<u8>, |value| value.0);
#[cfg(feature = "integ-num-bigint")]
from_impl!(num_bigint::BigInt => Bint, |value| Bint(value.to_signed_bytes_le()));
#[cfg(feature = "integ-num-bigint")]
from_impl!(Bint => num_bigint::BigInt, |value| {
	num_bigint::BigInt::from_signed_bytes_le(&value.0)
});

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Dec {
	pub exp: i32,
	pub mant: Bint,
}
impl Default for Dec {
	fn default() -> Self {
		Self { exp: 0, mant: Bint::default() }
	}
}
#[cfg(feature = "integ-bigdecimal")]
try_from_impl!(bigdecimal::BigDecimal => Dec, |value| {
	let (int, scale) = value.into_bigint_and_exponent();
	let exp = scale.checked_neg().and_then(|e| i32::try_from(e).ok()).ok_or(())?;
	Ok(Dec { exp, mant: Bint(int.to_signed_bytes_le()) })
});
#[cfg(feature = "integ-bigdecimal")]
from_impl!(Dec => bigdecimal::BigDecimal, |value| {
	bigdecimal::BigDecimal::new(
		bigdecimal::num_bigint::BigInt::from_signed_bytes_le(&value.mant.0),
		-(value.exp as i64)
	)
});

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(pub [u8; 16]);
from_impl!([u8; 16] => Uuid, |value| Uuid(value));
from_impl!(Uuid => [u8; 16], |value| value.0);
from_impl!(u128 => Uuid, |value| Uuid(value.to_be_bytes()));
from_impl!(Uuid => u128, |value| u128::from_be_bytes(value.0));
#[cfg(feature = "integ-uuid")]
from_impl!(uuid::Uuid => Uuid, |value| Uuid(value.into_bytes()));
#[cfg(feature = "integ-uuid")]
from_impl!(Uuid => uuid::Uuid, |value| uuid::Uuid::from_bytes(value.0));

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Color {
	pub r: u8,
	pub g: u8,
	pub b: u8,
	pub a: u8,
}
impl Color {
	pub fn rgb(r: u8, g: u8, b: u8) -> Self {
		Self { r, g, b, a: 255 }
	}
	pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
		Self { r, g, b, a }
	}
	pub fn from_rgba_u32(value: u32) -> Self {
		Self {
			r: (value >> 24) as u8,
			g: ((value >> 16) & 0xff) as u8,
			b: ((value >> 8) & 0xff) as u8,
			a: (value & 0xff) as u8,
		}
	}
	pub fn as_rgba_u32(self) -> u32 {
		(self.r as u32) << 24
			| (self.g as u32) << 16
			| (self.b as u32) << 8
			| self.a as u32
	}
}
