use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::Type;

/// Attribute report.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "ReportFields")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct AttributeReport {
    attribute_id: u16,
    data: Type,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct ReportFields {
    attribute_id: u16,
    data: Type,
}

impl AttributeReport {
    /// Creates an attribute report. The datatype must match the attribute definition.
    ///
    /// # Panics
    /// Panics if the data is invalid as an attribute value or its datatype cannot be reported.
    #[must_use]
    #[track_caller]
    pub const fn new(attribute_id: u16, data: Type) -> Self {
        assert!(
            Self::is_reportable(&data),
            "invalid value for an attribute report"
        );
        Self { attribute_id, data }
    }

    /// Creates a report if `data` is valid and its datatype is reportable.
    #[must_use]
    pub fn try_new(attribute_id: u16, data: Type) -> Option<Self> {
        Self::is_reportable(&data).then_some(Self { attribute_id, data })
    }

    const fn is_reportable(data: &Type) -> bool {
        data.is_valid_attribute_value()
            && !matches!(
                data,
                Type::Array(_) | Type::Structure(_) | Type::Set(_) | Type::Bag(_)
            )
    }

    /// Return the attribute ID.
    #[must_use]
    pub const fn attribute_id(&self) -> u16 {
        self.attribute_id
    }

    /// Return the data.
    #[must_use]
    pub const fn data(&self) -> &Type {
        &self.data
    }

    /// Return the data.
    #[must_use]
    pub fn into_data(self) -> Type {
        self.data
    }

    /// Returns the attribute ID.
    #[must_use]
    pub fn into_parts(self) -> (u16, Type) {
        (self.attribute_id, self.data)
    }
}

impl FromLeStream for AttributeReport {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let attribute_id = u16::from_le_stream(&mut bytes)?;
        Self::try_new(attribute_id, Type::from_le_stream(bytes)?)
    }
}

#[cfg(feature = "serde")]
impl TryFrom<ReportFields> for AttributeReport {
    type Error = &'static str;

    fn try_from(fields: ReportFields) -> Result<Self, Self::Error> {
        Self::try_new(fields.attribute_id, fields.data)
            .ok_or("invalid value for an attribute report")
    }
}
