use core::fmt::{self, Debug, Formatter};

use le_stream::FromLeStream;
use zb_core::types::Type;

/// An actual attribute value carried by a foundation command.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "Type", into = "Type")
)]
#[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct AttributeValue(Type);

impl AttributeValue {
    pub(super) const fn new(value: Type) -> Self {
        assert!(
            !matches!(value, Type::Unknown),
            "Unknown cannot be an attribute value"
        );
        Self(value)
    }

    pub(super) const fn as_type(&self) -> &Type {
        &self.0
    }
}

impl TryFrom<Type> for AttributeValue {
    type Error = &'static str;

    fn try_from(value: Type) -> Result<Self, Self::Error> {
        match value {
            Type::Unknown => Err("Unknown cannot be an attribute value"),
            _ => Ok(Self(value)),
        }
    }
}

impl From<AttributeValue> for Type {
    fn from(value: AttributeValue) -> Self {
        value.0
    }
}

impl Debug for AttributeValue {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromLeStream for AttributeValue {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(Type::from_le_stream(bytes)?).ok()
    }
}
