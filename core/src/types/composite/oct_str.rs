use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};

use crate::constants::U8_CAPACITY;
use crate::types::Type;

const NON_VALUE_LENGTH: u8 = u8::MAX;
type Octets<const CAPACITY: usize> = heapless::Vec<u8, CAPACITY, u8>;

/// An octet string with a maximum size of [`OctStr::CAPACITY`] bytes.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct OctStr<const CAPACITY: usize = U8_CAPACITY>(
    #[cfg_attr(feature = "serde", serde(deserialize_with = "deserialize_octets"))]
    Option<Octets<CAPACITY>>,
);

impl<const CAPACITY: usize> OctStr<CAPACITY> {
    /// The maximum size of an `OctStr` in bytes.
    pub const CAPACITY: usize = if CAPACITY < U8_CAPACITY {
        CAPACITY
    } else {
        U8_CAPACITY
    };

    /// The ZCL non-value, encoded with length byte `0xff`.
    pub const NON_VALUE: Self = Self(None);

    /// Returns whether the string is the ZCL non-value.
    #[must_use]
    pub const fn is_non_value(&self) -> bool {
        self.0.is_none()
    }

    /// Returns the octets, or `None` for the non-value.
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        self.0.as_ref().map(heapless::vec::VecInner::as_slice)
    }

    /// Return the length in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_ref().len()
    }

    /// Determine whether the string is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_bytes().is_some_and(<[u8]>::is_empty)
    }

    /// Change the capacity while preserving every byte of the string.
    ///
    /// # Errors
    ///
    /// Returns the original string unchanged if its contents exceed the new capacity.
    pub fn try_resize_capacity<const NEW_CAPACITY: usize>(
        self,
    ) -> Result<OctStr<NEW_CAPACITY>, Self> {
        if self.len() <= NEW_CAPACITY {
            Ok(OctStr(self.0.map(|bytes| bytes.into_iter().collect())))
        } else {
            Err(self)
        }
    }

    /// Compatibility alias for [`Self::try_resize_capacity`].
    ///
    /// This method preserves all bytes; it does not truncate the contents.
    ///
    /// # Errors
    ///
    /// Returns the original string unchanged if its contents exceed the new capacity.
    pub fn truncate<const NEW_CAPACITY: usize>(self) -> Result<OctStr<NEW_CAPACITY>, Self> {
        self.try_resize_capacity()
    }

    /// Attempt to widen a string to a new, larger capacity.
    #[must_use]
    pub fn widen<const NEW_CAPACITY: usize>(self) -> OctStr<NEW_CAPACITY> {
        const {
            assert!(CAPACITY <= NEW_CAPACITY);
        }
        OctStr(self.0.map(|bytes| bytes.into_iter().collect()))
    }
}

impl<const CAPACITY: usize> AsRef<[u8]> for OctStr<CAPACITY> {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes().unwrap_or_default()
    }
}

impl<const CAPACITY: usize> AsMut<[u8]> for OctStr<CAPACITY> {
    fn as_mut(&mut self) -> &mut [u8] {
        self.0
            .as_mut()
            .map(heapless::vec::VecInner::as_mut_slice)
            .unwrap_or_default()
    }
}

impl<const CAPACITY: usize> From<heapless::Vec<u8, CAPACITY, u8>> for OctStr<CAPACITY> {
    fn from(bytes: heapless::Vec<u8, CAPACITY, u8>) -> Self {
        const {
            assert!(
                CAPACITY <= U8_CAPACITY,
                "short strings have at most 254 octets"
            );
        }
        Self(Some(bytes))
    }
}

impl<const CAPACITY: usize> From<heapless::String<CAPACITY, u8>> for OctStr<CAPACITY> {
    fn from(string: heapless::String<CAPACITY, u8>) -> Self {
        Self::from(string.into_bytes())
    }
}

impl<const CAPACITY: usize> From<OctStr<CAPACITY>> for Type {
    fn from(value: OctStr<CAPACITY>) -> Self {
        Self::OctetString(value.widen())
    }
}

impl<const CAPACITY: usize> TryFrom<&[u8]> for OctStr<CAPACITY> {
    type Error = ();

    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        if value.len() > Self::CAPACITY {
            return Err(());
        }

        Ok(Self(Some(value.iter().copied().collect())))
    }
}

impl<const CAPACITY: usize> TryFrom<Type> for OctStr<CAPACITY> {
    type Error = Type;

    fn try_from(typ: Type) -> Result<Self, Self::Error> {
        if let Type::OctetString(string) = typ {
            string.try_resize_capacity().map_err(Type::OctetString)
        } else {
            Err(typ)
        }
    }
}

impl<const CAPACITY: usize> Default for OctStr<CAPACITY> {
    fn default() -> Self {
        Self(Some(Octets::new()))
    }
}

impl<const CAPACITY: usize> FromLeStream for OctStr<CAPACITY> {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let size = u8::from_le_stream(&mut bytes)?;
        if size == NON_VALUE_LENGTH {
            return Some(Self::NON_VALUE);
        }
        if usize::from(size) > Self::CAPACITY {
            return None;
        }

        let mut octets = Octets::new();
        for _ in 0..size {
            octets.push(bytes.next()?).ok()?;
        }
        Some(Self(Some(octets)))
    }
}

impl<const CAPACITY: usize> ToLeStream for OctStr<CAPACITY> {
    type Iter = Chain<<u8 as ToLeStream>::Iter, <Octets<CAPACITY> as IntoIterator>::IntoIter>;

    fn to_le_stream(self) -> Self::Iter {
        let size = self.0.as_ref().map_or(NON_VALUE_LENGTH, |bytes| {
            u8::try_from(bytes.len()).expect("valid short string length")
        });
        size.to_le_stream().chain(self.0.unwrap_or_default())
    }
}

#[cfg(feature = "serde")]
fn deserialize_octets<'de, D, const CAPACITY: usize>(
    deserializer: D,
) -> Result<Option<Octets<CAPACITY>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;

    let octets = Option::<Octets<CAPACITY>>::deserialize(deserializer)?;
    if octets
        .as_ref()
        .is_some_and(|bytes| bytes.len() > OctStr::<CAPACITY>::CAPACITY)
    {
        return Err(serde::de::Error::custom(
            "short string exceeds its wire capacity",
        ));
    }
    Ok(octets)
}

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::vec::Vec;

    use le_stream::{FromLeStream, ToLeStream};

    use super::OctStr;
    use crate::types::String;

    #[test]
    fn distinguishes_empty_and_non_value_short_strings() {
        let mut bytes = [0xff, 0x00, 0x01, b'A'].into_iter();
        let non_value = OctStr::<1>::from_le_stream(&mut bytes).unwrap();
        let empty = OctStr::<1>::from_le_stream(&mut bytes).unwrap();
        let character = String::<1>::from_le_stream(&mut bytes).unwrap();
        assert_ne!(non_value, empty);
        assert_eq!(non_value.as_bytes(), None);
        assert_eq!(empty.as_bytes(), Some([].as_slice()));
        assert_eq!(character.as_bytes(), Some(b"A".as_slice()));
        assert_eq!(
            non_value.widen::<2>().to_le_stream().collect::<Vec<_>>(),
            [0xff]
        );
        assert_eq!(empty.to_le_stream().collect::<Vec<_>>(), [0x00]);
        assert_eq!(
            String::<2>::NON_VALUE.to_le_stream().collect::<Vec<_>>(),
            [0xff]
        );
    }

    #[test]
    fn rejects_oversized_and_truncated_short_strings() {
        assert!(OctStr::<1>::from_le_stream([2, 1, 2].into_iter()).is_none());
        assert!(String::<1>::from_le_stream([2, b'A', b'B'].into_iter()).is_none());
        assert!(OctStr::<2>::from_le_stream([2, 1].into_iter()).is_none());
        assert!(OctStr::<255>::try_from([0; 255].as_slice()).is_err());
    }
}
