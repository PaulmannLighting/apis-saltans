//! Node Descriptor request processing helpers.

use le_stream::ToLeStream;
use zb_core::IeeeAddress;
use zb_core::node::{Descriptor, Flags, LogicalType};
use zb_core::short_id::{Device, ShortId};
use zb_core::types::tlv::{FragmentationOptions, FragmentationParameters, Global, Tlv};
use zb_zdp::Status;
use zb_zdp::tlv::{CommandTlvs, LocalTlv};

const SELECTED_KEY_NEGOTIATION_TAG: u8 = 0;
const LEGACY_KEY_NEGOTIATION_METHOD: u8 = 0;
const ANONYMOUS_WELL_KNOWN_SECRET: u8 = u8::MAX;
const KEY_NEGOTIATION_VALUE_BYTES: usize = 10;

/// Processing selected for an incoming Node Descriptor request.
pub(super) enum Action {
    /// Return the descriptor advertised by the local device.
    RespondWithLocalDescriptor,

    /// Resolve a nonlocal address against the NCP's known children.
    ResolveChild(Device),

    /// Send a response containing the specified error status.
    RespondWithError(Status),
}

/// Select Node Descriptor processing from the local device type and requested address.
pub(super) fn action(logical_type: LogicalType, nwk_addr_of_interest: u16) -> Action {
    if nwk_addr_of_interest == ShortId::Coordinator.as_u16() {
        return Action::RespondWithLocalDescriptor;
    }

    if logical_type == LogicalType::EndDevice {
        return Action::RespondWithError(Status::InvalidRequestType);
    }

    Device::try_from(nwk_addr_of_interest).map_or(
        Action::RespondWithError(Status::InvalidRequestType),
        Action::ResolveChild,
    )
}

/// Return the status for a child whose node descriptor is unavailable.
pub(super) const fn unavailable_child_status(child_is_known: bool) -> Status {
    if child_is_known {
        Status::NoDescriptor
    } else {
        Status::DeviceNotFound
    }
}

/// Build the TLVs advertising the coordinator's own capabilities.
pub(super) fn response_tlvs(
    descriptor: &Descriptor,
    ieee_address: IeeeAddress,
) -> Option<CommandTlvs<0x8002>> {
    let mut options = FragmentationOptions::empty();
    options.set(
        FragmentationOptions::FRAGMENTATION_SUPPORTED,
        descriptor.flags().contains(Flags::FRAGMENTATION_SUPPORTED),
    );
    let fragmentation = FragmentationParameters::new(
        ShortId::Coordinator.as_u16(),
        Some(options),
        Some(descriptor.maximum_incoming_transfer_size()),
    );
    let mut selected = [0; KEY_NEGOTIATION_VALUE_BYTES];
    let [method, secret, address @ ..] = &mut selected;
    *method = LEGACY_KEY_NEGOTIATION_METHOD;
    *secret = ANONYMOUS_WELL_KNOWN_SECRET;
    for (destination, byte) in address.iter_mut().zip(ieee_address.to_le_stream()) {
        *destination = byte;
    }
    CommandTlvs::try_from_iter([
        Tlv::Local(LocalTlv::new(SELECTED_KEY_NEGOTIATION_TAG, &selected)?),
        Tlv::Global(Global::FragmentationParameters(fragmentation)),
    ])
    .ok()
}

#[cfg(test)]
mod tests {
    use le_stream::ToLeStream;
    use zb_core::IeeeAddress;
    use zb_core::node::{Descriptor, LogicalType};
    use zb_zdp::Status;

    use super::{Action, action, unavailable_child_status};

    const LOCAL_NWK_ADDRESS: u16 = 0x0000;
    const REMOTE_NWK_ADDRESS: u16 = 0x1234;

    #[test]
    fn selects_local_descriptor_for_the_coordinator_address() {
        assert!(matches!(
            action(LogicalType::Coordinator, LOCAL_NWK_ADDRESS),
            Action::RespondWithLocalDescriptor
        ));
    }

    #[test]
    fn rejects_a_nonlocal_request_received_by_an_end_device() {
        assert!(matches!(
            action(LogicalType::EndDevice, REMOTE_NWK_ADDRESS),
            Action::RespondWithError(Status::InvalidRequestType)
        ));
    }

    #[test]
    fn resolves_a_nonlocal_request_received_by_a_router_or_coordinator() {
        assert!(matches!(
            action(LogicalType::Coordinator, REMOTE_NWK_ADDRESS),
            Action::ResolveChild(address) if address.as_u16() == REMOTE_NWK_ADDRESS
        ));
        assert!(matches!(
            action(LogicalType::Router, REMOTE_NWK_ADDRESS),
            Action::ResolveChild(address) if address.as_u16() == REMOTE_NWK_ADDRESS
        ));
    }

    #[test]
    fn reports_the_status_for_an_unavailable_child_descriptor() {
        assert_eq!(unavailable_child_status(false), Status::DeviceNotFound);
        assert_eq!(unavailable_child_status(true), Status::NoDescriptor);
    }

    #[test]
    fn response_advertises_coordinator_fragmentation_and_ieee_address() {
        let ieee = IeeeAddress::new(1, 2, 3, 4, 5, 6, 7, 8);
        let tlvs = super::response_tlvs(&Descriptor::default(), ieee).expect("response TLVs");
        let expected = [0, 9, 0, 0xff, 8, 7, 6, 5, 4, 3, 2, 1, 71, 4, 0, 0, 0, 0, 0];
        assert_eq!(tlvs.to_le_stream().collect::<Vec<_>>(), expected);
    }
}
