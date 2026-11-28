use core::iter::once;

use either::Either;
use le_stream::{FromLeStream, ToLeStream};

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
