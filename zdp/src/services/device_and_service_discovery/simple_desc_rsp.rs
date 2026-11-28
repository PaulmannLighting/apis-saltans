use core::fmt::Formatter;

use le_stream::{Consume, ToLeStream};
use zb_core::ByteSizedVec;

use crate::{SimpleDescriptor, Status};

// apscMaxDescriptorSize, Zigbee R23.2 Table 2-23.
const MAX_DESCRIPTOR_SIZE: usize = 64;

crate::zdp_command! {
    /// Simple Descriptor Response.
    SimpleDescRsp => Simple_Desc_rsp;
    cluster_id: 0x8004;
    group: DeviceAndServiceDiscovery;
    fields {
        status: u8,
        nwk_addr_of_interest: u16,
        descriptor: ByteSizedVec<u8>,
    }
    constructor {
        /// Create a response with an optional simple descriptor.
        ///
        /// Returns `None` if the descriptor exceeds the 64-byte on-air limit or
        /// if success is supplied as an error status.
        #[must_use]
        pub fn new(
            nwk_addr_of_interest: u16,
            descriptor: Result<SimpleDescriptor, Status>,
        ) -> Option<Self> {
            let (status, descriptor) = match descriptor {
                Ok(descriptor) => {
                    let bytes: ByteSizedVec<_> =
                        descriptor.to_le_stream().take(MAX_DESCRIPTOR_SIZE + 1).collect();
                    if bytes.len() > MAX_DESCRIPTOR_SIZE {
                        return None;
                    }
                    (Status::Success, bytes)
                },
                Err(Status::Success) => return None,
                Err(status) => (status, ByteSizedVec::new()),
            };
            Some(Self { status: status.into(), nwk_addr_of_interest, descriptor })
        }
    }
    getters {
        /// Return the status of the response.
        ///
        /// # Errors
        ///
        /// Returns the raw status code if the conversion to a [`Status`] fails.
        pub fn status(&self) -> Result<Status, u8> {
            self.status.try_into()
        }

        /// Return the network address of interest.
        #[must_use]
        pub const fn nwk_addr_of_interest(&self) -> u16 {
            self.nwk_addr_of_interest
        }

        /// Return the descriptors.
        #[must_use]
        pub fn descriptor(&self) -> &[u8] {
            &self.descriptor
        }

        /// Return the descriptor object, consuming the `SimpleDescRsp`.
        ///
        /// Returns `None` if the descriptor bytes cannot be parsed into a `SimpleDescriptor`.
        pub fn into_descriptor(self) -> Option<SimpleDescriptor> {
            self.descriptor.into_iter().consume().map_err(drop).ok()
        }
    }

    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(
                f,
                "{} {{ status: {:#04X}, nwk_addr_of_interest: {:#06X}, descriptor: {:?} }}",
                Self::NAME,
                self.status,
                self.nwk_addr_of_interest,
                self.descriptor
            )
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
                let descriptor = ByteSizedVec::<u8>::from_le_stream(&mut bytes)?;
                if status == u8::from(Status::Success) {
                    SimpleDescriptor::from_le_stream_exact(descriptor.iter().copied()).ok()?;
                } else if !descriptor.is_empty() {
                    return None;
                }
                crate::tlv::skip_extensions(bytes).map(|()| Self { status, nwk_addr_of_interest, descriptor })
            }
        }
    }
}
