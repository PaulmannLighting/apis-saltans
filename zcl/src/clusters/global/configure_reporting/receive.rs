//! Command for configuring a device to receive attribute reports.

use le_stream::{FromLeStream, ToLeStream};
use zb_core::Direction;

use super::record::{configuration_records, read_configuration_records};
use super::{ConfigurationRecord, ReportingDirection, Response};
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
            attributes: Records<ConfigurationRecord>,
        }

        constructor {
            /// Create a command from configurations of this direction.
            #[must_use]
            pub fn new(attributes: Records<AttributeReportingConfiguration>) -> Self {
                Self::from_records(configuration_records(attributes))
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
                super::record::deserialize_compatible(deserializer).map(Self::from_records)
            }

            /// Create a command permitting both record directions.
            #[must_use]
            pub const fn from_records(attributes: Records<ConfigurationRecord>) -> Self {
                Self { attributes }
            }
        }

        getters {
            /// Returns the configurations in wire order.
            #[must_use]
            pub fn attributes(&self) -> &[ConfigurationRecord] {
                &self.attributes
            }

            /// Iterates over receive configurations in wire order.
            pub fn configurations(&self) -> impl Iterator<Item = &AttributeReportingConfiguration> {
                self.attributes.iter().filter_map(|record| match record {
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
                read_configuration_records(bytes).map(Self::from_records)
            }
        }
    }
}
