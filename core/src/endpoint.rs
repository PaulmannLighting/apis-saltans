use core::fmt::UpperHex;
use core::str::FromStr;

use le_stream::{FromLeStream, ToLeStream};
use thiserror::Error;

pub use self::application::{Application, ParseApplicationError};
pub use self::reserved::Reserved;

mod application;
mod reserved;

const DATA: u8 = 0x00;
const GREEN_POWER: u8 = 0xf2;
const BROADCAST: u8 = 0xff;

/// A Zigbee endpoint ID.
///
/// Endpoints can be parsed from the exact `Data`, `GreenPower`, or `Broadcast` variant name, a decimal endpoint
/// ID, or a hexadecimal endpoint ID with a `0x` prefix. Numeric application endpoint IDs produce
/// [`Endpoint::Application`]; reserved IDs are rejected.
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize, serde::Serialize),
    serde(try_from = "u8", into = "u8")
)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialOrd, PartialEq)]
pub enum Endpoint {
    /// Data interface of the Zigbee Device Object (ZDO).
    Data,

    /// Application-specific endpoint.
    Application(Application),

    /// Endpoint assigned to the Zigbee Green Power cluster.
    GreenPower,

    /// Data interface broadcast endpoint.
    Broadcast,
}

impl Endpoint {
    /// Create a new `Endpoint` from a raw value.
    ///
    /// # Errors
    ///
    /// Returns [`Reserved`] when `value` is in the reserved endpoint range.
    pub const fn try_new(value: u8) -> Result<Self, Reserved> {
        match value {
            DATA => Ok(Self::Data),
            Application::MIN_ID..=Application::MAX_ID => Ok(Self::Application(Application(value))),
            GREEN_POWER => Ok(Self::GreenPower),
            Reserved::MIN_ID..=Reserved::MAX_ID => Err(Reserved(value)),
            BROADCAST => Ok(Self::Broadcast),
        }
    }

    /// Return the raw endpoint ID.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Data => DATA,
            Self::Application(application) => application.as_u8(),
            Self::GreenPower => GREEN_POWER,
            Self::Broadcast => BROADCAST,
        }
    }
}

impl Default for Endpoint {
    fn default() -> Self {
        Application::default().into()
    }
}

impl_display_and_hex_via_value!(Endpoint, u8, |value| value.as_u8(), |value, formatter| {
    match *value {
        Self::Data => formatter.write_str("Data (0x00)"),
        Self::Application(application) => {
            formatter.write_str("Application (")?;
            <Application as UpperHex>::fmt(&application, formatter)?;
            formatter.write_str(")")
        }
        Self::GreenPower => formatter.write_str("GreenPower (0xf2)"),
        Self::Broadcast => formatter.write_str("Broadcast (0xff)"),
    }
});

impl From<Application> for Endpoint {
    fn from(application: Application) -> Self {
        Self::Application(application)
    }
}

impl FromStr for Endpoint {
    type Err = ParseEndpointError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "Data" => Ok(Self::Data),
            "GreenPower" => Ok(Self::GreenPower),
            "Broadcast" => Ok(Self::Broadcast),
            _ => Self::try_from(parse_endpoint_id(value)?).map_err(|_| ParseEndpointError),
        }
    }
}

impl From<Endpoint> for u8 {
    fn from(endpoint: Endpoint) -> Self {
        endpoint.as_u8()
    }
}

impl TryFrom<u8> for Endpoint {
    type Error = Reserved;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl FromLeStream for Endpoint {
    fn from_le_stream<T>(bytes: T) -> Option<Self>
    where
        T: Iterator<Item = u8>,
    {
        u8::from_le_stream(bytes).and_then(|value| Self::try_new(value).ok())
    }
}

impl ToLeStream for Endpoint {
    type Iter = <u8 as ToLeStream>::Iter;

    fn to_le_stream(self) -> Self::Iter {
        self.as_u8().to_le_stream()
    }
}

/// Error returned when parsing an unknown, malformed, or reserved Zigbee endpoint.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("invalid Zigbee endpoint")]
pub struct ParseEndpointError;

fn parse_endpoint_id(value: &str) -> Result<u8, ParseEndpointError> {
    value.strip_prefix("0x").map_or_else(
        || value.parse().map_err(|_| ParseEndpointError),
        |value| u8::from_str_radix(value, 16).map_err(|_| ParseEndpointError),
    )
}

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::string::ToString;

    use super::{Application, Endpoint, GREEN_POWER, ParseEndpointError, Reserved};

    const APPLICATION_ID: u8 = 10;
    const APPLICATION_HEX: &str = "0x0A";

    #[test]
    fn green_power_is_an_assigned_endpoint() {
        assert_eq!("GreenPower".parse(), Ok(Endpoint::GreenPower));
        assert_eq!(Endpoint::try_new(GREEN_POWER), Ok(Endpoint::GreenPower));
        assert_eq!(Endpoint::GreenPower.as_u8(), GREEN_POWER);
    }

    #[test]
    fn parses_variant_names() {
        assert_eq!("Data".parse(), Ok(Endpoint::Data));
        assert_eq!("Broadcast".parse(), Ok(Endpoint::Broadcast));
    }

    #[test]
    fn parses_decimal_application_id() {
        assert_eq!(
            APPLICATION_ID.to_string().parse(),
            Ok(Endpoint::Application(
                Application::new(APPLICATION_ID).unwrap()
            ))
        );
    }

    #[test]
    fn parses_hexadecimal_application_id() {
        assert_eq!(
            APPLICATION_HEX.parse(),
            Ok(Endpoint::Application(
                Application::new(APPLICATION_ID).unwrap()
            ))
        );
    }

    #[test]
    fn parses_numeric_data_and_broadcast_ids() {
        assert_eq!("0".parse(), Ok(Endpoint::Data));
        assert_eq!("0xff".parse(), Ok(Endpoint::Broadcast));
    }

    #[test]
    fn rejects_reserved_ids_without_losing_the_raw_value() {
        assert_eq!(
            Endpoint::try_from(Reserved::MIN_ID),
            Err(Reserved(Reserved::MIN_ID))
        );
        assert_eq!(
            Endpoint::try_from(Reserved::MAX_ID),
            Err(Reserved(Reserved::MAX_ID))
        );
        assert_eq!(
            Reserved::MIN_ID.to_string().parse::<Endpoint>(),
            Err(ParseEndpointError)
        );
    }

    #[test]
    fn rejects_unsupported_representations() {
        assert_eq!("Application".parse::<Endpoint>(), Err(ParseEndpointError));
        assert_eq!("Data (0x00)".parse::<Endpoint>(), Err(ParseEndpointError));
        assert_eq!("0X0A".parse::<Endpoint>(), Err(ParseEndpointError));
    }
}
