use either::Either;
use le_stream::{FromLeStream, ToLeStream};
#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer};

use super::{ReportingDirection, receive, send};
use crate::storage::Records;

/// A record in a Configure Reporting request, selected by its own direction byte.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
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

/// A Configure Reporting request needs at least one attribute.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("Configure Reporting requires at least one attribute")]
pub struct EmptyConfiguration;

#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(transparent))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct ConfigurationRecords(Records<ConfigurationRecord>);

impl ConfigurationRecords {
    pub(super) fn try_new(
        records: Records<ConfigurationRecord>,
    ) -> Result<Self, EmptyConfiguration> {
        if records.is_empty() {
            return Err(EmptyConfiguration);
        }
        Ok(Self(records))
    }

    pub(super) fn as_slice(&self) -> &[ConfigurationRecord] {
        &self.0
    }

    pub(super) fn into_records(self) -> Records<ConfigurationRecord> {
        self.0
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for ConfigurationRecords {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::try_new(Records::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

pub(super) fn configuration_records<T>(records: Records<T>) -> Records<ConfigurationRecord>
where
    T: Into<ConfigurationRecord>,
{
    let records = records.into_iter().map(Into::into);
    records.collect()
}

pub(super) fn read_configuration_records<I>(bytes: I) -> Option<ConfigurationRecords>
where
    I: Iterator<Item = u8>,
{
    ConfigurationRecords::try_new(crate::storage::read_records(bytes)?).ok()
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
        let has_send_fields = fields.attribute_data_type.is_some()
            || fields.minimum_reporting_interval.is_some()
            || fields.maximum_reporting_interval.is_some()
            || fields.reportable_change.is_some();
        let has_flat_fields =
            fields.attribute_id.is_some() || has_send_fields || fields.timeout_period.is_some();
        let record = match (fields.send, fields.receive, fields.direction) {
            (Some(record), None, None) if !has_flat_fields => record.into(),
            (None, Some(record), None) if !has_flat_fields => record.into(),
            (None, None, Some(direction)) => {
                let attribute_id = fields.attribute_id.ok_or(MISSING_FIELD)?;
                match ReportingDirection::try_from(direction) {
                    Ok(ReportingDirection::Send) if fields.timeout_period.is_none() => {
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
                    Ok(ReportingDirection::Receive) if !has_send_fields => {
                        receive::AttributeReportingConfiguration::try_from(
                            receive::ConfigurationFields {
                                direction,
                                attribute_id,
                                timeout_period: fields.timeout_period.ok_or(MISSING_FIELD)?,
                            },
                        )?
                        .into()
                    }
                    _ => return Err("inconsistent Configure Reporting fields and direction"),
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
#[derive(Deserialize)]
struct ReadableRequest {
    attributes: Records<ReadableRecord>,
}

#[cfg(feature = "serde")]
pub(super) fn deserialize_compatible<'de, D>(
    deserializer: D,
) -> Result<ConfigurationRecords, D::Error>
where
    D: Deserializer<'de>,
{
    let request = ReadableRequest::deserialize(deserializer)?;
    ConfigurationRecords::try_new(configuration_records(request.attributes))
        .map_err(serde::de::Error::custom)
}
