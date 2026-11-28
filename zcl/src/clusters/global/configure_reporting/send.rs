//! Command for configuring a device to send attribute reports.

use le_stream::{FromLeStream, ToLeStream};
use zb_core::{Direction, TypeId};

use super::record::{configuration_records, read_configuration_records};
use super::{ConfigurationRecord, ReportingDirection, Response};
use crate::attributes::{Analog, Discrete};
use crate::macros::zcl_command;
use crate::storage::{Records, ReportableChange};

const DIRECTION: Direction = Direction::ClientToServer;

/// Configuration for an attribute that the target device shall report.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct AttributeReportingConfiguration {
    direction: u8,
    attribute_id: u16,
    attribute_data_type: u8,
    minimum_reporting_interval: u16,
    maximum_reporting_interval: u16,
    reportable_change: ReportableChange,
}

impl AttributeReportingConfiguration {
    /// Creates a reporting configuration for an analog attribute.
    #[cfg_attr(feature = "alloc", must_use)]
    #[cfg_attr(
        feature = "alloc",
        expect(
            clippy::use_self,
            reason = "the shared result alias is fallible without allocation"
        )
    )]
    pub(crate) fn analog<T>(attribute_id: u16, analog: Analog<T>) -> crate::ConfigurationResult
    where
        T: TypeId + ToLeStream,
    {
        #[cfg(feature = "alloc")]
        let reportable_change = analog.reportable_change.to_le_stream().collect();
        #[cfg(not(feature = "alloc"))]
        let reportable_change =
            ReportableChange::try_from_iter(analog.reportable_change.to_le_stream())?;
        let record = Self {
            direction: ReportingDirection::Send as u8,
            attribute_id,
            attribute_data_type: T::ID,
            minimum_reporting_interval: analog.minimum_reporting_interval,
            maximum_reporting_interval: analog.maximum_reporting_interval,
            reportable_change,
        };
        #[cfg(feature = "alloc")]
        {
            record
        }
        #[cfg(not(feature = "alloc"))]
        {
            Ok(record)
        }
    }

    /// Creates a reporting configuration for a discrete attribute.
    #[must_use]
    pub(crate) const fn discrete<T>(attribute_id: u16, discrete: &Discrete<T>) -> Self
    where
        T: TypeId,
    {
        Self {
            direction: ReportingDirection::Send as u8,
            attribute_id,
            attribute_data_type: T::ID,
            minimum_reporting_interval: discrete.minimum_reporting_interval,
            maximum_reporting_interval: discrete.maximum_reporting_interval,
            reportable_change: ReportableChange::new(),
        }
    }
}

impl AttributeReportingConfiguration {
    pub(super) fn read_fields<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let attribute_id = u16::from_le_stream(&mut bytes)?;
        let attribute_data_type = u8::from_le_stream(&mut bytes)?;
        let minimum_reporting_interval = u16::from_le_stream(&mut bytes)?;
        let maximum_reporting_interval = u16::from_le_stream(&mut bytes)?;
        let width = super::super::reportable_change_width(attribute_data_type)?;
        let reportable_change = ReportableChange::from_le_stream((&mut bytes).take(width))?;
        if reportable_change.len() != width {
            return None;
        }
        Some(Self {
            direction: ReportingDirection::Send as u8,
            attribute_id,
            attribute_data_type,
            minimum_reporting_interval,
            maximum_reporting_interval,
            reportable_change,
        })
    }

    /// Returns the attribute identifier.
    #[must_use]
    pub const fn attribute_id(&self) -> u16 {
        self.attribute_id
    }
}

impl FromLeStream for AttributeReportingConfiguration {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        (bytes.next()? == ReportingDirection::Send as u8).then_some(())?;
        Self::read_fields(bytes)
    }
}

zcl_command! {
    /// Command that configures the target to send attribute reports to its bindings.
    Command {
        Global;
        command_id: super::COMMAND_ID;
        direction: DIRECTION;
        response: Response;
        => crate::global::ConfigureReportingSend;
        fields {
            attributes: Records<ConfigurationRecord>,
        }

        constructor {
            /// Create a command from configurations of this direction.
            #[must_use]
            pub fn new(attributes: Records<AttributeReportingConfiguration>) -> Self {
                Self::from_records(configuration_records(attributes))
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
