//! Command for configuring a device to send attribute reports.

use core::iter::repeat_n;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::{Direction, TypeId};

use super::record::{configuration_records, read_configuration_records};
use super::{ConfigurationRecord, ReportingDirection, Response};
use crate::attributes::{Analog, CheckedConfigurationResult, ConfigurationError, Discrete};
use crate::macros::zcl_command;
use crate::storage::{Records, ReportableChange};

const DIRECTION: Direction = Direction::ClientToServer;
const SPECIAL_REPORTING_INTERVAL: u16 = u16::MAX;
const NO_PERIODIC_REPORTING: u16 = 0;

/// Configuration for an attribute that the target device shall report.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "ConfigurationFields")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct AttributeReportingConfiguration {
    direction: u8,
    attribute_id: u16,
    attribute_data_type: u8,
    minimum_reporting_interval: u16,
    maximum_reporting_interval: u16,
    reportable_change: ReportableChange,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
pub(super) struct ConfigurationFields {
    pub(super) direction: u8,
    pub(super) attribute_id: u16,
    pub(super) attribute_data_type: u8,
    pub(super) minimum_reporting_interval: u16,
    pub(super) maximum_reporting_interval: u16,
    pub(super) reportable_change: ReportableChange,
}

#[cfg(feature = "serde")]
impl TryFrom<ConfigurationFields> for AttributeReportingConfiguration {
    type Error = &'static str;

    fn try_from(fields: ConfigurationFields) -> Result<Self, Self::Error> {
        if fields.direction != ReportingDirection::Send as u8 {
            return Err("expected Configure Reporting send direction");
        }
        if configuration_change_width(fields.attribute_data_type)
            != Some(fields.reportable_change.len())
        {
            return Err("invalid Configure Reporting reportable change");
        }
        Ok(Self {
            direction: fields.direction,
            attribute_id: fields.attribute_id,
            attribute_data_type: fields.attribute_data_type,
            minimum_reporting_interval: fields.minimum_reporting_interval,
            maximum_reporting_interval: fields.maximum_reporting_interval,
            reportable_change: fields.reportable_change,
        }
        .zero_ignored_change())
    }
}

impl AttributeReportingConfiguration {
    /// Creates a reporting configuration for an analog attribute.
    pub(crate) fn analog<T>(attribute_id: u16, analog: Analog<T>) -> CheckedConfigurationResult
    where
        T: TypeId + ToLeStream,
    {
        let width = super::super::reportable_change_width(T::ID)
            .filter(|width| *width != 0)
            .ok_or(ConfigurationError::InvalidDatatype(T::ID))?;
        let bytes = analog.reportable_change.to_le_stream().take(width + 1);
        #[cfg(feature = "alloc")]
        let reportable_change: ReportableChange = bytes.collect();
        #[cfg(not(feature = "alloc"))]
        let reportable_change = ReportableChange::try_from_iter(bytes)?;
        if reportable_change.len() != width {
            return Err(ConfigurationError::InvalidChangeWidth { expected: width });
        }
        Ok(Self {
            direction: ReportingDirection::Send as u8,
            attribute_id,
            attribute_data_type: T::ID,
            minimum_reporting_interval: analog.minimum_reporting_interval,
            maximum_reporting_interval: analog.maximum_reporting_interval,
            reportable_change,
        }
        .zero_ignored_change())
    }

    /// Creates a reporting configuration for a discrete attribute.
    pub(crate) const fn discrete<T>(
        attribute_id: u16,
        discrete: &Discrete<T>,
    ) -> CheckedConfigurationResult
    where
        T: TypeId,
    {
        if !matches!(super::super::reportable_change_width(T::ID), Some(0)) {
            return Err(ConfigurationError::InvalidDatatype(T::ID));
        }
        Ok(Self {
            direction: ReportingDirection::Send as u8,
            attribute_id,
            attribute_data_type: T::ID,
            minimum_reporting_interval: discrete.minimum_reporting_interval,
            maximum_reporting_interval: discrete.maximum_reporting_interval,
            reportable_change: ReportableChange::new(),
        })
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
        let width = configuration_change_width(attribute_data_type)?;
        let reportable_change = ReportableChange::from_le_stream((&mut bytes).take(width))?;
        if reportable_change.len() != width {
            return None;
        }
        Some(
            Self {
                direction: ReportingDirection::Send as u8,
                attribute_id,
                attribute_data_type,
                minimum_reporting_interval,
                maximum_reporting_interval,
                reportable_change,
            }
            .zero_ignored_change(),
        )
    }

    fn zero_ignored_change(mut self) -> Self {
        let ignores_change = self.maximum_reporting_interval == SPECIAL_REPORTING_INTERVAL
            || (self.maximum_reporting_interval == NO_PERIODIC_REPORTING
                && self.minimum_reporting_interval == SPECIAL_REPORTING_INTERVAL);
        if ignores_change && self.reportable_change.iter().any(|&byte| byte != 0) {
            let zeroes = repeat_n(0, self.reportable_change.len());
            #[cfg(feature = "alloc")]
            {
                self.reportable_change = zeroes.collect();
            }
            #[cfg(not(feature = "alloc"))]
            {
                self.reportable_change = ReportableChange::try_from_iter(zeroes)
                    .expect("existing threshold length fits");
            }
        }
        self
    }

    /// Returns the requested attribute datatype, including unreportable composite types.
    #[must_use]
    pub const fn attribute_data_type(&self) -> u8 {
        self.attribute_data_type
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

// Composite types carry no change field. The receiver can reject just the record
// with UNREPORTABLE_ATTRIBUTE after checking whether the attribute is implemented.
const fn configuration_change_width(datatype: u8) -> Option<usize> {
    match datatype {
        0x48 | 0x4c | 0x50 | 0x51 => Some(0),
        _ => super::super::reportable_change_width(datatype),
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

            /// Iterates over send configurations in wire order.
            pub fn configurations(&self) -> impl Iterator<Item = &AttributeReportingConfiguration> {
                self.attributes.iter().filter_map(|record| match record {
                    ConfigurationRecord::Send(configuration) => Some(configuration),
                    ConfigurationRecord::Receive(_) => None,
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
