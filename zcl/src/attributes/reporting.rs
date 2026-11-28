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
#[cfg(not(feature = "alloc"))]
use crate::storage::CapacityError;

/// Result of constructing a reporting record; bounded mode can exhaust storage.
#[cfg(feature = "alloc")]
pub type ConfigurationResult = AttributeReportingConfiguration;
/// Result of constructing a bounded reporting record.
#[cfg(not(feature = "alloc"))]
pub type ConfigurationResult = Result<AttributeReportingConfiguration, CapacityError>;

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
    /// Without `alloc`, returns a capacity error if the reportable change is too large.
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
        let record = AttributeReportingConfiguration::discrete(attribute_id, &self);
        #[cfg(feature = "alloc")]
        {
            record
        }
        #[cfg(not(feature = "alloc"))]
        {
            Ok(record)
        }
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
