use zb_core::IeeeAddress;

pub use self::response::IeeeAddrRspResponse;
use super::address_response::{AddressResponse, AddressResponseFailure, AssociatedDevicePage};
use crate::storage::unpack;
use crate::{RequestType, Status};

mod response;

crate::zdp_command! {
    /// IEEE Address Response.
    IeeeAddrRsp => IEEE_addr_rsp;
    cluster_id: 0x8001;
    group: DeviceAndServiceDiscovery;
    fields {
        payload: AddressResponse,
    }
    constructor {
        /// Creates a new IEEE Address Response.
        #[must_use]
        pub fn new(response: Result<IeeeAddrRspResponse, AddressResponseFailure>) -> Self {
            let payload = match response {
                Ok(IeeeAddrRspResponse::Single { ieee_addr_remote_dev, nwk_addr_remote_dev }) =>
                    AddressResponse::single(ieee_addr_remote_dev, nwk_addr_remote_dev),
                Ok(IeeeAddrRspResponse::Extended {
                    ieee_addr_remote_dev, nwk_addr_remote_dev, start_index, nwk_addr_assoc_dev_list,
                }) => AddressResponse::extended(
                    ieee_addr_remote_dev, nwk_addr_remote_dev, start_index, unpack(nwk_addr_assoc_dev_list),
                ),
                Err(status) => AddressResponse::failure(status),
            };
            Self { payload }
        }
    }
    getters {
        /// Decode a response using the originating request type to resolve optional fields.
        #[must_use]
        pub fn decode_for_request<I>(request: RequestType, bytes: I) -> Option<Self>
        where
            I: Iterator<Item = u8>,
        {
            AddressResponse::decode(bytes, Some(request)).map(|payload| Self { payload })
        }

        /// Return the IEEE and network addresses included in the response.
        #[must_use]
        pub const fn addresses(&self) -> (IeeeAddress, u16) {
            self.payload.addresses()
        }


        /// Return the associated-device page if this is a successful extended response.
        #[must_use]
        pub fn associated_devices(&self) -> Option<AssociatedDevicePage<'_>> {
            self.payload.associated_devices()
        }

        /// Return the status of the response.
        ///
        /// # Errors
        ///
        /// Returns the raw status code if the conversion to a [`Status`] fails.
        pub fn status(&self) -> Result<Status, u8> {
            self.payload.status()
        }
    }
    le_stream {
        from {
            fn from_le_stream<T>(bytes: T) -> Option<Self>
            where
                T: Iterator<Item = u8>,
            {
                AddressResponse::from_le_stream(bytes).map(|payload| Self { payload })
            }
        }
        to {
            type Iter = alloc::vec::IntoIter<u8>;

            fn to_le_stream(self) -> Self::Iter {
                self.payload.to_le_stream()
            }
        }
    }
}
