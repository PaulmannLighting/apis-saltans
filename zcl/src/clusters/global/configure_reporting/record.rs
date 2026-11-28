use core::iter::once;

use either::Either;
use le_stream::{FromLeStream, ToLeStream};
#[cfg(feature = "serde")]
use serde::ser::SerializeSeq;
#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ReportingDirection, receive, send};
use crate::storage::Records;

/// A record in a Configure Reporting request, selected by its own direction byte.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    not(feature = "alloc"),
    allow(
        variant_size_differences,
        reason = "bounded reportable-change bytes are stored inline"
    )
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ConfigurationRecord {
    /// Configure a device to send reports of one of its attributes.
    Send(send::AttributeReportingConfiguration),

    /// Configure a device to expect reports of an attribute from its peer.
    Receive(receive::AttributeReportingConfiguration),
}

impl ConfigurationRecord {
    /// Returns the direction of the reporting record.
    #[must_use]
    pub const fn direction(&self) -> ReportingDirection {
        match self {
            Self::Send(_) => ReportingDirection::Send,
            Self::Receive(_) => ReportingDirection::Receive,
        }
    }
}

impl From<send::AttributeReportingConfiguration> for ConfigurationRecord {
    fn from(record: send::AttributeReportingConfiguration) -> Self {
        Self::Send(record)
    }
}

impl From<receive::AttributeReportingConfiguration> for ConfigurationRecord {
    fn from(record: receive::AttributeReportingConfiguration) -> Self {
        Self::Receive(record)
    }
}

impl FromLeStream for ConfigurationRecord {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        match ReportingDirection::try_from(bytes.next()?).ok()? {
            ReportingDirection::Send => {
                send::AttributeReportingConfiguration::read_fields(bytes).map(Self::Send)
            }
            ReportingDirection::Receive => {
                receive::AttributeReportingConfiguration::read_fields(bytes).map(Self::Receive)
            }
        }
    }
}

impl ToLeStream for ConfigurationRecord {
    type Iter = Either<
        <send::AttributeReportingConfiguration as ToLeStream>::Iter,
        <receive::AttributeReportingConfiguration as ToLeStream>::Iter,
    >;

    fn to_le_stream(self) -> Self::Iter {
        match self {
            Self::Send(record) => Either::Left(record.to_le_stream()),
            Self::Receive(record) => Either::Right(record.to_le_stream()),
        }
    }
}

pub(super) fn configuration_records<T>(records: Records<T>) -> Records<ConfigurationRecord>
where
    T: Into<ConfigurationRecord>,
{
    let records = records.into_iter().map(Into::into);
    #[cfg(feature = "alloc")]
    return records.collect();
    #[cfg(not(feature = "alloc"))]
    Records::try_from_iter(records).expect("mapping preserves the number of records")
}

pub(super) fn read_configuration_records<I>(mut bytes: I) -> Option<Records<ConfigurationRecord>>
where
    I: Iterator<Item = u8>,
{
    let first = bytes.next()?;
    crate::storage::read_records(once(first).chain(bytes))
}

#[cfg(feature = "serde")]
#[derive(Deserialize)]
#[serde(try_from = "ReadableFields")]
struct ReadableRecord(ConfigurationRecord);

#[cfg(feature = "serde")]
#[derive(Deserialize)]
struct ReadableFields {
    #[serde(rename = "Send")]
    send: Option<send::AttributeReportingConfiguration>,
    #[serde(rename = "Receive")]
    receive: Option<receive::AttributeReportingConfiguration>,
    direction: Option<u8>,
    attribute_id: Option<u16>,
    attribute_data_type: Option<u8>,
    minimum_reporting_interval: Option<u16>,
    maximum_reporting_interval: Option<u16>,
    reportable_change: Option<crate::storage::ReportableChange>,
    timeout_period: Option<u16>,
}

#[cfg(feature = "serde")]
impl TryFrom<ReadableFields> for ReadableRecord {
    type Error = &'static str;

    fn try_from(fields: ReadableFields) -> Result<Self, Self::Error> {
        const MISSING_FIELD: &str = "missing Configure Reporting field";
        let record = match (fields.send, fields.receive, fields.direction) {
            (Some(record), None, None) => record.into(),
            (None, Some(record), None) => record.into(),
            (None, None, Some(direction)) => {
                let attribute_id = fields.attribute_id.ok_or(MISSING_FIELD)?;
                match ReportingDirection::try_from(direction) {
                    Ok(ReportingDirection::Send) => {
                        send::AttributeReportingConfiguration::try_from(
                            send::ConfigurationFields {
                                direction,
                                attribute_id,
                                attribute_data_type: fields
                                    .attribute_data_type
                                    .ok_or(MISSING_FIELD)?,
                                minimum_reporting_interval: fields
                                    .minimum_reporting_interval
                                    .ok_or(MISSING_FIELD)?,
                                maximum_reporting_interval: fields
                                    .maximum_reporting_interval
                                    .ok_or(MISSING_FIELD)?,
                                reportable_change: fields.reportable_change.ok_or(MISSING_FIELD)?,
                            },
                        )?
                        .into()
                    }
                    Ok(ReportingDirection::Receive) => {
                        receive::AttributeReportingConfiguration::try_from(
                            receive::ConfigurationFields {
                                direction,
                                attribute_id,
                                timeout_period: fields.timeout_period.ok_or(MISSING_FIELD)?,
                            },
                        )?
                        .into()
                    }
                    Err(_) => return Err("invalid Configure Reporting direction"),
                }
            }
            _ => return Err("invalid Configure Reporting record"),
        };
        Ok(Self(record))
    }
}

#[cfg(feature = "serde")]
impl From<ReadableRecord> for ConfigurationRecord {
    fn from(record: ReadableRecord) -> Self {
        record.0
    }
}

#[cfg(feature = "serde")]
pub(super) fn deserialize_records<'de, D>(
    deserializer: D,
) -> Result<Records<ConfigurationRecord>, D::Error>
where
    D: Deserializer<'de>,
{
    if deserializer.is_human_readable() {
        Records::<ReadableRecord>::deserialize(deserializer).map(configuration_records)
    } else {
        Records::deserialize(deserializer)
    }
}

#[cfg(feature = "serde")]
fn serialize_records<S>(
    records: &[ConfigurationRecord],
    direction: ReportingDirection,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    if serializer.is_human_readable()
        && records.iter().all(|record| record.direction() == direction)
    {
        let mut seq = serializer.serialize_seq(Some(records.len()))?;
        for record in records {
            match record {
                ConfigurationRecord::Send(record) => seq.serialize_element(record)?,
                ConfigurationRecord::Receive(record) => seq.serialize_element(record)?,
            }
        }
        seq.end()
    } else {
        records.serialize(serializer)
    }
}

#[cfg(feature = "serde")]
pub(super) fn serialize_send_records<S>(
    records: &[ConfigurationRecord],
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serialize_records(records, ReportingDirection::Send, serializer)
}

#[cfg(feature = "serde")]
pub(super) fn serialize_receive_records<S>(
    records: &[ConfigurationRecord],
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serialize_records(records, ReportingDirection::Receive, serializer)
}
