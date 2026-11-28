use core::fmt::{Display, Formatter};

use le_stream::{FromLeStream, ToLeStream};
use zb_core::Endpoint;
use zb_core::endpoint::Application;

const MIN_BINDING_ENDPOINT: u8 = 0x01;
const MAX_BINDING_ENDPOINT: u8 = 0xfe;

/// An endpoint in a Bind or Unbind request, including Alliance-assigned endpoints.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, ToLeStream)]
pub struct BindingEndpoint(u8);

impl BindingEndpoint {
    /// Return the endpoint ID.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for BindingEndpoint {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            MIN_BINDING_ENDPOINT..=MAX_BINDING_ENDPOINT => Ok(Self(value)),
            _ => Err(value),
        }
    }
}

impl TryFrom<Endpoint> for BindingEndpoint {
    type Error = u8;

    fn try_from(endpoint: Endpoint) -> Result<Self, Self::Error> {
        endpoint.as_u8().try_into()
    }
}

impl From<Application> for BindingEndpoint {
    fn from(endpoint: Application) -> Self {
        Self(Endpoint::from(endpoint).as_u8())
    }
}

impl FromLeStream for BindingEndpoint {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(u8::from_le_stream(bytes)?).ok()
    }
}

impl Display for BindingEndpoint {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:#04X}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::Endpoint;

    use super::BindingEndpoint;
    use crate::{BindReq, UnbindReq};

    #[test]
    fn binding_endpoints_exclude_data_and_broadcast() {
        assert!(BindingEndpoint::try_from(Endpoint::Data).is_err());
        assert!(BindingEndpoint::try_from(Endpoint::Broadcast).is_err());
        assert_eq!(
            BindingEndpoint::try_from(Endpoint::GreenPower)
                .unwrap()
                .as_u8(),
            0xf2
        );
        assert!(BindingEndpoint::try_from(0xfe).is_ok());
    }

    #[test]
    fn both_bind_codecs_validate_the_source_and_unicast_destination() {
        let wire = [
            1, 2, 3, 4, 5, 6, 7, 8, 1, 6, 0, 3, 8, 7, 6, 5, 4, 3, 2, 1, 0xf2,
        ];
        assert!(
            BindReq::from_le_stream(wire.into_iter())
                .unwrap()
                .to_le_stream()
                .eq(wire)
        );
        assert!(
            UnbindReq::from_le_stream(wire.into_iter())
                .unwrap()
                .to_le_stream()
                .eq(wire)
        );
        for offset in [8, 20] {
            for reserved in [0, 0xff] {
                let mut invalid = wire;
                invalid[offset] = reserved;
                assert!(BindReq::from_le_stream(invalid.into_iter()).is_none());
                assert!(UnbindReq::from_le_stream(invalid.into_iter()).is_none());
            }
        }
    }
}
