use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::Type;

use super::super::attribute_value::AttributeValue;
use crate::Status;

type ReadResult = Result<AttributeValue, Result<Status, u8>>;

/// Read Attributes Status Record.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "StatusFields")
)]
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ReadAttributesStatus {
    attribute_id: u16,
    data: ReadResult,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "ReadAttributesStatus")]
struct StatusFields {
    attribute_id: u16,
    data: ReadResult,
}

impl ReadAttributesStatus {
    /// Return the attribute identifier.
    #[must_use]
    pub const fn attribute_id(&self) -> u16 {
        self.attribute_id
    }

    /// Return the attribute identifier and the value or failure status.
    pub fn into_parts(self) -> (u16, Result<Type, Result<Status, u8>>) {
        (self.attribute_id, self.data.map(Type::from))
    }
}

#[cfg(feature = "serde")]
impl TryFrom<StatusFields> for ReadAttributesStatus {
    type Error = &'static str;

    fn try_from(fields: StatusFields) -> Result<Self, Self::Error> {
        const SUCCESS: u8 = Status::Success as u8;
        if matches!(fields.data, Err(Ok(Status::Success) | Err(SUCCESS))) {
            return Err("a successful Read Attributes status requires an attribute value");
        }
        Ok(Self {
            attribute_id: fields.attribute_id,
            data: fields.data,
        })
    }
}

impl FromLeStream for ReadAttributesStatus {
    fn from_le_stream<T>(mut bytes: T) -> Option<Self>
    where
        T: Iterator<Item = u8>,
    {
        let attribute_id = u16::from_le_stream(&mut bytes)?;
        let status = Status::try_from(u8::from_le_stream(&mut bytes)?);

        let data = if Ok(Status::Success) == status {
            Ok(AttributeValue::from_le_stream(bytes)?)
        } else {
            Err(status)
        };

        Some(Self { attribute_id, data })
    }
}

impl ToLeStream for ReadAttributesStatus {
    type Iter = Chain<
        Chain<<u16 as ToLeStream>::Iter, <u8 as ToLeStream>::Iter>,
        <Option<Type> as ToLeStream>::Iter,
    >;

    fn to_le_stream(self) -> Self::Iter {
        let (status, data) = match self.data {
            Ok(typ) => (Status::Success.into(), Some(Type::from(typ))),
            Err(error) => match error {
                Ok(status) => (status.into(), None),
                Err(status) => (status, None),
            },
        };

        self.attribute_id
            .to_le_stream()
            .chain(status.to_le_stream())
            .chain(data.to_le_stream())
    }
}

#[cfg(all(test, feature = "serde"))]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::ReadAttributesStatus;
    use crate::Status;

    #[test]
    fn serde_read_status_requires_a_value_for_success() {
        const ID: u16 = 0x1234;
        const RAW_FAILURE: u8 = 0xfe;
        let success = serde_json::json!({"attribute_id": ID, "data": {"Ok": "NoData"}});
        let record = serde_json::from_value::<ReadAttributesStatus>(success.clone()).unwrap();
        assert_eq!(serde_json::to_value(&record).unwrap(), success);
        assert!(record.to_le_stream().eq([0x34, 0x12, 0x00, 0x00]));

        for success in [
            serde_json::json!({"Ok": "Success"}),
            serde_json::json!({"Err": Status::Success as u8}),
        ] {
            let json = serde_json::json!({"attribute_id": ID, "data": {"Err": success}});
            assert!(serde_json::from_value::<ReadAttributesStatus>(json).is_err());
        }
        for (failure, status) in [
            (
                serde_json::json!({"Ok": "UnsupportedAttribute"}),
                Status::UnsupportedAttribute as u8,
            ),
            (serde_json::json!({"Err": RAW_FAILURE}), RAW_FAILURE),
        ] {
            let json = serde_json::json!({"attribute_id": ID, "data": {"Err": failure}});
            let record = serde_json::from_value::<ReadAttributesStatus>(json.clone()).unwrap();
            assert_eq!(serde_json::to_value(&record).unwrap(), json);
            assert_eq!(
                ReadAttributesStatus::from_le_stream_exact([0x34, 0x12, status].into_iter()),
                Ok(record.clone())
            );
            assert!(record.to_le_stream().eq([0x34, 0x12, status]));
        }
    }
}
