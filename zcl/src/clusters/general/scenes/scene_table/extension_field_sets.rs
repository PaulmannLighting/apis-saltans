use core::mem::discriminant;

use heapless::Vec;
use le_stream::{FromLeStream, ToLeStream};
#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer, Serialize};

use super::SceneTableExtension;
use super::scene_table_extension::SCENE_FIELD_SETS;
use crate::storage::{CapacityError, Extensions};

const MAX_FIELD_SET_LENGTH: usize = 13;
const MAX_ENCODED_LENGTH: usize =
    3 * SCENE_FIELD_SETS.len() + 1 + 1 + 1 + 2 + 1 + 5 + MAX_FIELD_SET_LENGTH;

/// An error constructing scene extension field sets.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ExtensionFieldSetsError {
    /// The bounded build cannot store all the supplied attributes.
    #[error(transparent)]
    Capacity(#[from] CapacityError),

    /// An attribute was supplied after an omitted attribute in the same cluster.
    #[error("scene extension for cluster {cluster_id:#06x} is missing field at index {index}")]
    MissingField {
        /// The ZCL cluster identifier.
        cluster_id: u16,

        /// The zero-based position of the first missing attribute in the cluster's field order.
        index: usize,
    },
}

/// Scene attributes encoded as one length-delimited field set per cluster.
///
/// Attributes for a cluster must form a prefix of its ZCL field order. For example,
/// a Color Control field set with a Y coordinate must also include the X coordinate.
#[cfg_attr(feature = "serde", derive(Serialize), serde(transparent))]
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ExtensionFieldSets(Extensions);

impl ExtensionFieldSets {
    /// Collects scene attributes. If a field appears more than once, its last value is encoded.
    /// # Errors
    /// Returns an error if an attribute follows an omitted attribute in its cluster's field order
    /// or if the bounded build cannot store all the supplied fields.
    pub fn try_from_iter<I>(fields: I) -> Result<Self, ExtensionFieldSetsError>
    where
        I: IntoIterator<Item = SceneTableExtension>,
    {
        #[cfg(feature = "alloc")]
        let fields = fields.into_iter().collect::<Extensions>();
        #[cfg(not(feature = "alloc"))]
        let fields = Extensions::try_from_iter(fields)?;
        Self::try_from(fields)
    }

    /// Returns the stored attributes, including all decoded values for known fields.
    #[must_use]
    pub fn as_slice(&self) -> &[SceneTableExtension] {
        &self.0
    }

    fn field_for_slot(&self, slot: SceneTableExtension) -> Option<SceneTableExtension> {
        let slot = discriminant(&slot);
        self.0
            .iter()
            .rev()
            .find(|field| discriminant(*field) == slot)
            .copied()
    }
}

impl TryFrom<Extensions> for ExtensionFieldSets {
    type Error = ExtensionFieldSetsError;

    fn try_from(fields: Extensions) -> Result<Self, Self::Error> {
        let sets = Self(fields);
        for &(cluster_id, layout) in SCENE_FIELD_SETS {
            let mut present = layout
                .iter()
                .copied()
                .map(|slot| sets.field_for_slot(slot).is_some());
            let index = present.by_ref().take_while(|&present| present).count();
            if present.any(core::convert::identity) {
                return Err(ExtensionFieldSetsError::MissingField { cluster_id, index });
            }
        }
        Ok(sets)
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for ExtensionFieldSets {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::try_from(Extensions::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl FromLeStream for ExtensionFieldSets {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let mut fields = Extensions::default();
        let mut seen = [false; SCENE_FIELD_SETS.len()];
        while let Some(cluster_low) = bytes.next() {
            let cluster = u16::from_le_bytes([cluster_low, bytes.next()?]);
            let length = usize::from(bytes.next()?);
            let mut data = [0; u8::MAX as usize];
            let data = data.get_mut(..length)?;
            for byte in data.iter_mut() {
                *byte = bytes.next()?;
            }

            let Some(index) = SCENE_FIELD_SETS.iter().position(|(id, _)| *id == cluster) else {
                continue;
            };
            if seen[index] {
                return None;
            }
            seen[index] = true;
            let mut data = data.iter().copied().peekable();
            for &slot in SCENE_FIELD_SETS[index].1 {
                if data.peek().is_none() {
                    break;
                }
                let field = slot.read_value(&mut data)?;
                #[cfg(feature = "alloc")]
                fields.push(field);
                #[cfg(not(feature = "alloc"))]
                fields.push(field).ok()?;
            }
        }
        Some(Self(fields))
    }
}

impl ToLeStream for ExtensionFieldSets {
    type Iter = <Vec<u8, MAX_ENCODED_LENGTH> as IntoIterator>::IntoIter;

    fn to_le_stream(self) -> Self::Iter {
        let mut bytes = Vec::<u8, MAX_ENCODED_LENGTH>::new();
        for &(cluster, layout) in SCENE_FIELD_SETS {
            let mut data = Vec::<u8, MAX_FIELD_SET_LENGTH>::new();
            for field in layout
                .iter()
                .copied()
                .map_while(|slot| self.field_for_slot(slot))
            {
                field.write_value(&mut data);
            }
            if data.is_empty() {
                continue;
            }
            bytes.extend(cluster.to_le_bytes());
            bytes
                .push(u8::try_from(data.len()).expect("field set length fits in one byte"))
                .expect("scene extension buffer fits all supported field sets");
            bytes.extend(data);
        }
        bytes.into_iter()
    }
}
