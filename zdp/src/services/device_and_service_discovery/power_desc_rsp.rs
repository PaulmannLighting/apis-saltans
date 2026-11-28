use le_stream::{FromLeStream, ToLeStream};

use crate::Status;

const NIBBLE_MASK: u16 = 0x0f;
const AVAILABLE_SOURCES_SHIFT: u32 = 4;
const CURRENT_SOURCE_SHIFT: u32 = 8;
const CHARGE_LEVEL_SHIFT: u32 = 12;
const RESERVED_SOURCE_BIT: u16 = 0x08;

/// A two-octet node power descriptor with valid field values.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, ToLeStream)]
pub struct PowerDescriptor(u16);

impl PowerDescriptor {
    /// Return the encoded descriptor value.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }
}

impl TryFrom<u16> for PowerDescriptor {
    type Error = u16;

    fn try_from(bits: u16) -> Result<Self, Self::Error> {
        let mode = bits & NIBBLE_MASK;
        let available = (bits >> AVAILABLE_SOURCES_SHIFT) & NIBBLE_MASK;
        let current = (bits >> CURRENT_SOURCE_SHIFT) & NIBBLE_MASK;
        let charge = bits >> CHARGE_LEVEL_SHIFT;

        if !matches!(mode, 0..=2)
            || available & RESERVED_SOURCE_BIT != 0
            || !matches!(current, 1 | 2 | 4)
            || !matches!(charge, 0 | 4 | 8 | 12)
        {
            return Err(bits);
        }

        Ok(Self(bits))
    }
}

impl FromLeStream for PowerDescriptor {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(u16::from_le_stream(bytes)?).ok()
    }
}

crate::zdp_command! {
    /// Power Descriptor Response.
    derive { Copy }
    PowerDescRsp => Power_Desc_rsp;
    cluster_id: 0x8003;
    group: DeviceAndServiceDiscovery;
    fields {
        status: u8,
        nwk_addr_of_interest: u16,
        power_descriptor: Option<PowerDescriptor>,
    }
    constructor {
        /// Create a power descriptor response.
        ///
        /// Returns `None` when success is supplied as an error status.
        #[must_use]
        pub fn new(nwk_addr_of_interest: u16, power_descriptor: Result<PowerDescriptor, Status>) -> Option<Self> {
            match power_descriptor {
                Ok(power_descriptor) => Some(Self {
                    status: Status::Success as u8,
                    nwk_addr_of_interest,
                    power_descriptor: Some(power_descriptor),
                }),
                Err(status) if status != Status::Success => Some(Self {
                    status: status as u8,
                    nwk_addr_of_interest,
                    power_descriptor: None,
                }),
                Err(_) => None,
            }
        }
    }
    getters {
        /// Return the power descriptor when the request succeeded.
        #[must_use]
        pub const fn power_descriptor(&self) -> Option<PowerDescriptor> {
            self.power_descriptor
        }

        /// Return the status of the response.
        ///
        /// # Errors
        ///
        /// Returns the raw status code if the conversion to a [`Status`] fails.
        pub fn status(&self) -> Result<Status, u8> {
            self.status.try_into()
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let status = bytes.next()?;
                let nwk_addr_of_interest = u16::from_le_stream(&mut bytes)?;
                let power_descriptor = if status == u8::from(Status::Success) {
                    Some(PowerDescriptor::from_le_stream(&mut bytes)?)
                } else {
                    None
                };
                crate::tlv::skip_extensions(bytes).map(|()| Self { status, nwk_addr_of_interest, power_descriptor })
            }
        }
    }
}
