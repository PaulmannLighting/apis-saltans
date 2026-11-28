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

/// Result of validating and constructing a reporting record.
pub type ConfigurationResult = Result<AttributeReportingConfiguration, ConfigurationError>;

#[cfg(feature = "alloc")]
type TypedConfigurationResult = AttributeReportingConfiguration;
#[cfg(not(feature = "alloc"))]
type TypedConfigurationResult = Result<AttributeReportingConfiguration, CapacityError>;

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

/// Adapts the generic validation result for the generated typed reporting APIs.
pub fn into_typed_configuration(result: ConfigurationResult) -> TypedConfigurationResult {
    match result {
        #[cfg(feature = "alloc")]
        Ok(record) => record,
        #[cfg(not(feature = "alloc"))]
        Ok(record) => Ok(record),
        #[cfg(not(feature = "alloc"))]
        Err(ConfigurationError::Capacity(error)) => Err(error),
        // The crate's generated configurations pair known datatypes and their wire codecs.
        Err(error) => unreachable!("invalid typed reporting configuration: {error}"),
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
    /// Build the record for the supplied attribute identifier.
    ///
    /// # Errors
    /// Returns an error for an incompatible datatype or threshold width, or if
    /// bounded storage cannot hold the threshold.
    fn into_configuration(self, attribute_id: u16) -> ConfigurationResult;
}

impl<T> ReportingConfiguration for Analog<T>
where
    T: TypeId + ToLeStream,
{
    fn into_configuration(self, attribute_id: u16) -> ConfigurationResult {
        AttributeReportingConfiguration::analog(attribute_id, self)
    }
}

impl<T> ReportingConfiguration for Discrete<T>
where
    T: TypeId,
{
    fn into_configuration(self, attribute_id: u16) -> ConfigurationResult {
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
