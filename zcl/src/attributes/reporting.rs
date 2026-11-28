//! Type-directed selection of attribute reporting parameters.

use core::fmt::Debug;
use core::hash::Hash;

use le_stream::ToLeStream;
use zb_core::types::{
    Bool, Date, DoublePrecision, Int8, Int16, Int24, Int32, Int40, Int48, Int56, Int64, LongOctStr,
    LongString, Map16, Map24, Map32, Map40, Map48, Map56, OctStr, SemiPrecision, SinglePrecision,
    String, TimeOfDay, Uint8, Uint16, Uint24, Uint32, Uint40, Uint48, Uint56, Uint64, UtcTime,
};
use zb_core::units::Mireds;
use zb_core::{IeeeAddress, TypeId};

use super::{Analog, Discrete};
use crate::global::configure_reporting::send::AttributeReportingConfiguration;
use crate::storage::CapacityError;

/// An encoded record in allocating builds.
#[cfg(feature = "alloc")]
pub type ConfigurationResult = AttributeReportingConfiguration;

/// An encoded record or a storage error in bounded builds.
#[cfg(not(feature = "alloc"))]
pub type ConfigurationResult = Result<AttributeReportingConfiguration, CapacityError>;

/// Result of validating and constructing a reporting record.
pub type CheckedConfigurationResult = Result<AttributeReportingConfiguration, ConfigurationError>;

/// Failure to construct a valid reporting record.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ConfigurationError {
    /// The parameter kind disagrees with the ZCL datatype.
    #[error("invalid reporting parameters for ZCL datatype {0:#04x}")]
    InvalidDatatype(u8),

    /// The encoded threshold disagrees with the datatype's width.
    #[error("reportable change must contain {expected} bytes")]
    InvalidChangeWidth {
        /// Required number of threshold bytes.
        expected: usize,
    },

    /// The reportable change exceeds the configured bounded capacity.
    #[error(transparent)]
    Capacity(#[from] CapacityError),
}

#[cfg_attr(
    not(feature = "alloc"),
    expect(
        clippy::panic_in_result_fn,
        reason = "the legacy error only represents capacity; public callers can use try_into_configuration"
    )
)]
#[track_caller]
fn into_configuration(result: CheckedConfigurationResult) -> ConfigurationResult {
    match result {
        #[cfg(feature = "alloc")]
        Ok(record) => record,
        #[cfg(not(feature = "alloc"))]
        Ok(record) => Ok(record),
        #[cfg(not(feature = "alloc"))]
        Err(ConfigurationError::Capacity(error)) => Err(error),
        Err(error) => panic!("invalid typed reporting configuration: {error}"),
    }
}

/// Reporting parameters associated with an attribute value type.
///
/// Aliases inherit their underlying type's reporting behavior. New attribute types must
/// explicitly choose their parameters instead of relying on their spelling in a macro.
pub trait ReportingType: TypeId {
    /// Parameters used to configure this attribute's reports.
    type Configuration: ReportingConfiguration + Clone + Debug + Eq + Ord + Hash;
}

/// Convert typed reporting parameters into a wire configuration record.
pub trait ReportingConfiguration {
    /// Builds a record from parameters known to match the ZCL datatype.
    ///
    /// # Errors
    /// Bounded builds return an error if the threshold exceeds storage capacity.
    ///
    /// # Panics
    /// Panics when generic analog or discrete parameters disagree with their datatype
    /// or the encoded threshold has the wrong width. Use `try_into_configuration` for
    /// parameters whose validity is unknown.
    fn into_configuration(self, attribute_id: u16) -> ConfigurationResult;

    /// Validates and builds a reporting record.
    ///
    /// # Errors
    /// Returns an error for an incompatible datatype or threshold width, or if
    /// bounded storage cannot hold the threshold.
    fn try_into_configuration(self, attribute_id: u16) -> CheckedConfigurationResult
    where
        Self: Sized,
    {
        #[cfg(feature = "alloc")]
        {
            Ok(self.into_configuration(attribute_id))
        }
        #[cfg(not(feature = "alloc"))]
        {
            self.into_configuration(attribute_id)
                .map_err(ConfigurationError::from)
        }
    }
}

impl<T> ReportingConfiguration for Analog<T>
where
    T: TypeId + ToLeStream,
{
    #[track_caller]
    fn into_configuration(self, attribute_id: u16) -> ConfigurationResult {
        into_configuration(self.try_into_configuration(attribute_id))
    }

    fn try_into_configuration(self, attribute_id: u16) -> CheckedConfigurationResult {
        AttributeReportingConfiguration::analog(attribute_id, self)
    }
}

impl<T> ReportingConfiguration for Discrete<T>
where
    T: TypeId,
{
    #[track_caller]
    fn into_configuration(self, attribute_id: u16) -> ConfigurationResult {
        into_configuration(self.try_into_configuration(attribute_id))
    }

    fn try_into_configuration(self, attribute_id: u16) -> CheckedConfigurationResult {
        AttributeReportingConfiguration::discrete(attribute_id, &self)
    }
}

macro_rules! analog_types {
    ($($ty:ty),* $(,)?) => { $(impl ReportingType for $ty {
        type Configuration = Analog<Self>;
    })* };
}

analog_types!(
    Uint8,
    Uint16,
    Uint24,
    Uint32,
    Uint40,
    Uint48,
    Uint56,
    Uint64,
    Int8,
    Int16,
    Int24,
    Int32,
    Int40,
    Int48,
    Int56,
    Int64,
    SemiPrecision,
    SinglePrecision,
    DoublePrecision,
    Date,
    TimeOfDay,
    UtcTime
);

macro_rules! discrete_types {
    ($($ty:ty),* $(,)?) => { $(impl ReportingType for $ty {
        type Configuration = Discrete<Self>;
    })* };
}

discrete_types!(
    Bool,
    IeeeAddress,
    u8,
    Map16,
    Map24,
    Map32,
    Map40,
    Map48,
    Map56,
    u64
);

impl ReportingType for Mireds {
    type Configuration = Analog<Self>;
}
impl<const N: usize> ReportingType for String<N> {
    type Configuration = Discrete<Self>;
}
impl<const N: usize> ReportingType for OctStr<N> {
    type Configuration = Discrete<Self>;
}

impl ReportingType for LongOctStr {
    type Configuration = Discrete<Self>;
}

impl ReportingType for LongString {
    type Configuration = Discrete<Self>;
}
