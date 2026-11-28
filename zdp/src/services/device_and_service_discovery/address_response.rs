//! Common wire payload for Network Address and IEEE Address responses.

use alloc::vec::{IntoIter, Vec};

use le_stream::{FromLeStream, ToLeStream};
use zb_core::{ByteSizedVec, IeeeAddress};

use crate::storage::Addresses;
use crate::{RequestType, Status};

const NO_ASSOCIATED_DEVICES: u8 = 0;

/// A failed address lookup, including the mandatory remote addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct AddressResponseFailure {
    /// Non-success status of the lookup.
    pub status: Status,
    /// IEEE address reported for the lookup.
    pub ieee_addr_remote_dev: IeeeAddress,
    /// Network address reported for the lookup.
    pub nwk_addr_remote_dev: u16,
}

impl AddressResponseFailure {
    /// IEEE address used when an IEEE address lookup finds no entry.
    pub const UNKNOWN_IEEE_ADDRESS: IeeeAddress =
        IeeeAddress::new(0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff);

    /// Network address used when a network address lookup finds no entry.
    pub const UNKNOWN_NETWORK_ADDRESS: u16 = u16::MAX;
}

/// The associated-device page in a successful extended address response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssociatedDevicePage<'a> {
    start_index: Option<u8>,
    addresses: &'a [u16],
}

impl<'a> AssociatedDevicePage<'a> {
    /// Return the number of short addresses reported in this page.
    #[must_use]
    pub const fn count(self) -> usize {
        self.addresses.len()
    }

    /// Return the reported start index, which is absent for an empty page.
    #[must_use]
    pub const fn start_index(self) -> Option<u8> {
        self.start_index
    }

    /// Return the associated short addresses in their wire order.
    #[must_use]
    pub const fn addresses(self) -> &'a [u16] {
        self.addresses
    }
}

/// Address-response fields shared by the two discovery commands.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(super) struct AddressResponse {
    status: u8,
    ieee_addr_remote_dev: IeeeAddress,
    nwk_addr_remote_dev: u16,
    num_assoc_dev: Option<u8>,
    start_index: Option<u8>,
    nwk_addr_assoc_dev_list: Addresses,
}

impl AddressResponse {
    /// Create a successful response for one device.
    pub(super) fn single(ieee_addr_remote_dev: IeeeAddress, nwk_addr_remote_dev: u16) -> Self {
        Self {
            status: Status::Success.into(),
            ieee_addr_remote_dev,
            nwk_addr_remote_dev,
            num_assoc_dev: None,
            start_index: None,
            nwk_addr_assoc_dev_list: Addresses::default(),
        }
    }

    /// Create a successful response containing an associated-device page.
    pub(super) fn extended(
        ieee_addr_remote_dev: IeeeAddress,
        nwk_addr_remote_dev: u16,
        start_index: u8,
        nwk_addr_assoc_dev_list: ByteSizedVec<u16>,
    ) -> Self {
        Self {
            num_assoc_dev: Some(u8::try_from(nwk_addr_assoc_dev_list.len()).unwrap_or(u8::MAX)),
            start_index: if nwk_addr_assoc_dev_list.is_empty() {
                None
            } else {
                Some(start_index)
            },
            nwk_addr_assoc_dev_list: nwk_addr_assoc_dev_list.into_iter().collect(),
            ..Self::single(ieee_addr_remote_dev, nwk_addr_remote_dev)
        }
    }

    /// Create an error response with no associated-device fields.
    pub(super) fn failure(failure: AddressResponseFailure) -> Self {
        Self {
            status: failure.status.into(),
            ..Self::single(failure.ieee_addr_remote_dev, failure.nwk_addr_remote_dev)
        }
    }

    /// Return the mandatory address fields.
    pub(super) const fn addresses(&self) -> (IeeeAddress, u16) {
        (self.ieee_addr_remote_dev, self.nwk_addr_remote_dev)
    }

    /// Return the associated-device page if this was an extended response.
    pub(super) fn associated_devices(&self) -> Option<AssociatedDevicePage<'_>> {
        self.num_assoc_dev.map(|_| AssociatedDevicePage {
            start_index: self.start_index,
            addresses: &self.nwk_addr_assoc_dev_list,
        })
    }

    /// Decode the status, preserving unknown values as errors.
    pub(super) fn status(&self) -> Result<Status, u8> {
        self.status.try_into()
    }
}

impl AddressResponse {
    /// Decode with an optional originating request to disambiguate optional fields.
    pub(super) fn decode<I>(mut bytes: I, request: Option<RequestType>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let status = bytes.next()?;
        let ieee_addr_remote_dev = IeeeAddress::from_le_stream(&mut bytes)?;
        let nwk_addr_remote_dev = u16::from_le_stream(&mut bytes)?;
        let suffix: Vec<_> = bytes.collect();
        let single = || {
            crate::tlv::skip_extensions(suffix.iter().copied())?;
            Some(Self {
                status,
                ..Self::single(ieee_addr_remote_dev, nwk_addr_remote_dev)
            })
        };

        if status != u8::from(Status::Success) || request == Some(RequestType::SingleDeviceResponse)
        {
            return single();
        }

        let extended = || {
            let mut associated = suffix.iter().copied();
            let count = associated.next()?;
            let start_index = if count == NO_ASSOCIATED_DEVICES {
                None
            } else {
                Some(associated.next()?)
            };
            let list: Option<Vec<_>> = (0..count)
                .map(|_| u16::from_le_stream(&mut associated))
                .collect();
            let list = list?;
            crate::tlv::skip_extensions(associated)?;
            Some(Self {
                num_assoc_dev: Some(count),
                start_index,
                nwk_addr_assoc_dev_list: list.into_boxed_slice(),
                ..Self::single(ieee_addr_remote_dev, nwk_addr_remote_dev)
            })
        };

        if request == Some(RequestType::ExtendedResponse) {
            return extended();
        }
        match (extended(), single()) {
            (Some(response), None) | (None, Some(response)) => Some(response),
            // A short page count overlaps the unassigned local TLV range. Preserve the
            // context-free decoder's page interpretation in that case.
            (Some(response), Some(_))
                if suffix
                    .first()
                    .is_some_and(|byte| *byte < crate::tlv::FIRST_GLOBAL_TAG) =>
            {
                Some(response)
            }
            _ => None,
        }
    }
}

impl FromLeStream for AddressResponse {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::decode(bytes, None)
    }
}

impl ToLeStream for AddressResponse {
    type Iter = IntoIter<u8>;

    fn to_le_stream(self) -> Self::Iter {
        let mut bytes = Vec::new();

        bytes.extend(<u8 as ToLeStream>::to_le_stream(self.status));
        bytes.extend(self.ieee_addr_remote_dev.to_le_stream());
        bytes.extend(self.nwk_addr_remote_dev.to_le_stream());

        if let Some(num_assoc_dev) = self.num_assoc_dev {
            bytes.extend(<u8 as ToLeStream>::to_le_stream(num_assoc_dev));

            if num_assoc_dev > NO_ASSOCIATED_DEVICES {
                bytes.extend(<u8 as ToLeStream>::to_le_stream(
                    self.start_index.unwrap_or_default(),
                ));

                for nwk_addr_assoc_dev in self.nwk_addr_assoc_dev_list {
                    bytes.extend(<u16 as ToLeStream>::to_le_stream(nwk_addr_assoc_dev));
                }
            }
        }

        bytes.into_iter()
    }
}
