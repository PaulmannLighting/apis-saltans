//! Command for configuring a device to receive attribute reports.

use le_stream::{FromLeStream, ToLeStream};
use zb_core::Direction;

use super::record::{ConfigurationRecords, configuration_records, read_configuration_records};
use super::{ConfigurationRecord, EmptyConfiguration, ReportingDirection, Response};
use crate::macros::zcl_command;
use crate::storage::Records;

const DIRECTION: Direction = Direction::ServerToClient;

/// Configuration for an attribute report that the target device shall receive.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "ConfigurationFields")
)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct AttributeReportingConfiguration {
    direction: u8,
    attribute_id: u16,
    timeout_period: u16,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
pub(super) struct ConfigurationFields {
    pub(super) direction: u8,
    pub(super) attribute_id: u16,
    pub(super) timeout_period: u16,
}

#[cfg(feature = "serde")]
impl TryFrom<ConfigurationFields> for AttributeReportingConfiguration {
    type Error = &'static str;

    fn try_from(fields: ConfigurationFields) -> Result<Self, Self::Error> {
        if fields.direction != ReportingDirection::Receive as u8 {
            return Err("expected Configure Reporting receive direction");
        }
        Ok(Self::new(fields.attribute_id, fields.timeout_period))
    }
}

impl AttributeReportingConfiguration {
    /// Creates a configuration for an attribute report that the target device shall receive.
    #[must_use]
    pub const fn new(attribute_id: u16, timeout_period: u16) -> Self {
        Self {
            direction: ReportingDirection::Receive as u8,
            attribute_id,
            timeout_period,
        }
    }

    /// Returns the attribute ID.
    #[must_use]
    pub const fn attribute_id(self) -> u16 {
        self.attribute_id
    }

    /// Returns the timeout period.
    #[must_use]
    pub const fn timeout_period(self) -> u16 {
        self.timeout_period
    }
}

impl AttributeReportingConfiguration {
    pub(super) fn read_fields<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let attribute_id = u16::from_le_stream(&mut bytes)?;
        let timeout_period = u16::from_le_stream(bytes)?;
        Some(Self::new(attribute_id, timeout_period))
    }
}

impl FromLeStream for AttributeReportingConfiguration {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        (bytes.next()? == ReportingDirection::Receive as u8).then_some(())?;
        Self::read_fields(bytes)
    }
}

zcl_command! {
    /// Command that configures the target to receive attribute reports.
    Command {
        Global;
        command_id: super::COMMAND_ID;
        direction: DIRECTION;
        response: Response;
        => crate::global::ConfigureReportingReceive;
        fields {
            attributes: ConfigurationRecords,
        }

        constructor {
            /// Creates a command from configurations of this direction.
            ///
            /// # Panics
            /// Panics if the list is empty. Use [`Self::try_new`] for unchecked input.
            #[must_use]
            #[track_caller]
            pub fn new(attributes: Records<AttributeReportingConfiguration>) -> Self {
                Self::try_new(attributes).expect("a Configure Reporting request needs attributes")
            }

            /// Creates a command from one or more configurations of this direction.
            ///
            /// # Errors
            /// Returns [`EmptyConfiguration`] if the list is empty.
            pub fn try_new(attributes: Records<AttributeReportingConfiguration>) -> Result<Self, EmptyConfiguration> {
                Self::try_from_records(configuration_records(attributes))
            }

            /// Reads a request containing flat or tagged records from a self-describing format such as JSON.
            ///
            /// # Errors
            /// Returns a deserialization error for an invalid record or request.
            #[cfg(feature = "serde")]
            pub fn deserialize_compatible<'de, D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                super::record::deserialize_compatible(deserializer).map(|attributes| Self { attributes })
            }

            /// Creates a command permitting both record directions.
            ///
            /// # Panics
            /// Panics if the list is empty. Use [`Self::try_from_records`] for unchecked input.
            #[must_use]
            #[track_caller]
            pub fn from_records(attributes: Records<ConfigurationRecord>) -> Self {
                Self::try_from_records(attributes).expect("a Configure Reporting request needs attributes")
            }

            /// Creates a command from one or more records of either direction.
            ///
            /// # Errors
            /// Returns [`EmptyConfiguration`] if the list is empty.
            pub fn try_from_records(attributes: Records<ConfigurationRecord>) -> Result<Self, EmptyConfiguration> {
                ConfigurationRecords::try_new(attributes).map(|attributes| Self { attributes })
            }
        }

        getters {
            /// Returns the configurations in wire order.
            #[must_use]
            pub fn attributes(&self) -> &[ConfigurationRecord] {
                self.attributes.as_slice()
            }

            /// Iterates over receive configurations in wire order.
            pub fn configurations(&self) -> impl Iterator<Item = &AttributeReportingConfiguration> {
                self.attributes.as_slice().iter().filter_map(|record| match record {
                    ConfigurationRecord::Receive(configuration) => Some(configuration),
                    ConfigurationRecord::Send(_) => None,
                })
            }
        }

        from_le_stream {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                read_configuration_records(bytes).map(|attributes| Self { attributes })
            }
        }

        to_le_stream {
            type Iter = <Records<ConfigurationRecord> as ToLeStream>::Iter;

            fn to_le_stream(self) -> Self::Iter {
                self.attributes.into_records().to_le_stream()
            }
        }
    }
}
