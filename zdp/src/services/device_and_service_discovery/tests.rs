use alloc::vec::Vec;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::{ByteSizedVec, IeeeAddress};

use super::{IeeeAddrRsp, IeeeAddrRspResponse, NwkAddrRsp, NwkAddrRspResponse};
use crate::{AddressResponseFailure, Status};

const IEEE_ADDRESS: IeeeAddress = IeeeAddress::new(1, 1, 1, 1, 1, 1, 1, 1);
const NETWORK_ADDRESS: u16 = 0x1234;
const START_INDEX: u8 = 3;
const ASSOCIATED_ADDRESS: u16 = 0x5678;
const SINGLE: &[u8] = &[0, 1, 1, 1, 1, 1, 1, 1, 1, 0x34, 0x12];
const EMPTY_EXTENDED: &[u8] = &[0, 1, 1, 1, 1, 1, 1, 1, 1, 0x34, 0x12, 0];
const EXTENDED: &[u8] = &[0, 1, 1, 1, 1, 1, 1, 1, 1, 0x34, 0x12, 1, 3, 0x78, 0x56];
const MISSING_BYTES: usize = 1;
const UNKNOWN_STATUS: u8 = 0xff;
const NWK_FAILURE: &[u8] = &[0x81, 1, 1, 1, 1, 1, 1, 1, 1, 0xff, 0xff];
const IEEE_FAILURE: &[u8] = &[
    0x81, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x34, 0x12,
];
const UNKNOWN_FAILURE: &[u8] = &[UNKNOWN_STATUS, 1, 1, 1, 1, 1, 1, 1, 1, 0x34, 0x12];

#[test]
fn address_response_codecs_preserve_wire_examples() {
    for bytes in [SINGLE, EMPTY_EXTENDED, EXTENDED, UNKNOWN_FAILURE] {
        let nwk = NwkAddrRsp::from_le_stream(bytes.iter().copied()).expect("valid response");
        let ieee = IeeeAddrRsp::from_le_stream(bytes.iter().copied()).expect("valid response");
        assert_eq!(nwk.clone().to_le_stream().collect::<Vec<_>>(), bytes);
        assert_eq!(ieee.clone().to_le_stream().collect::<Vec<_>>(), bytes);
        if bytes == UNKNOWN_FAILURE {
            assert_eq!(nwk.status(), Err(UNKNOWN_STATUS));
            assert_eq!(ieee.status(), Err(UNKNOWN_STATUS));
        } else {
            assert_eq!(nwk.status(), Ok(Status::Success));
            assert_eq!(ieee.status(), Ok(Status::Success));
        }
    }
}

#[test]
fn address_response_codecs_reject_incomplete_required_fields() {
    for bytes in [
        &[][..],
        &[0],
        &[0x81],
        &SINGLE[..SINGLE.len() - MISSING_BYTES],
        &EXTENDED[..EXTENDED.len() - MISSING_BYTES],
    ] {
        assert!(NwkAddrRsp::from_le_stream(bytes.iter().copied()).is_none());
        assert!(IeeeAddrRsp::from_le_stream(bytes.iter().copied()).is_none());
    }
}

#[test]
fn single_and_error_constructors_preserve_wire_format() {
    let nwk = NwkAddrRsp::new(Ok(NwkAddrRspResponse::Single {
        ieee_addr_remote_dev: IEEE_ADDRESS,
        nwk_addr_remote_dev: NETWORK_ADDRESS,
    }));
    let ieee = IeeeAddrRsp::new(Ok(IeeeAddrRspResponse::Single {
        ieee_addr_remote_dev: IEEE_ADDRESS,
        nwk_addr_remote_dev: NETWORK_ADDRESS,
    }));
    assert_eq!(nwk.to_le_stream().collect::<Vec<_>>(), SINGLE);
    assert_eq!(ieee.to_le_stream().collect::<Vec<_>>(), SINGLE);

    let status = Status::DeviceNotFound;
    let nwk_failure = AddressResponseFailure {
        status,
        ieee_addr_remote_dev: IEEE_ADDRESS,
        nwk_addr_remote_dev: AddressResponseFailure::UNKNOWN_NETWORK_ADDRESS,
    };
    let ieee_failure = AddressResponseFailure {
        status,
        ieee_addr_remote_dev: AddressResponseFailure::UNKNOWN_IEEE_ADDRESS,
        nwk_addr_remote_dev: NETWORK_ADDRESS,
    };
    assert_eq!(
        NwkAddrRsp::new(Err(nwk_failure))
            .to_le_stream()
            .collect::<Vec<_>>(),
        NWK_FAILURE
    );
    assert_eq!(
        IeeeAddrRsp::new(Err(ieee_failure))
            .to_le_stream()
            .collect::<Vec<_>>(),
        IEEE_FAILURE
    );

    let nwk =
        NwkAddrRsp::from_le_stream(NWK_FAILURE.iter().copied()).expect("valid error response");
    let ieee =
        IeeeAddrRsp::from_le_stream(IEEE_FAILURE.iter().copied()).expect("valid error response");
    assert_eq!(
        nwk.addresses(),
        (
            IEEE_ADDRESS,
            AddressResponseFailure::UNKNOWN_NETWORK_ADDRESS
        )
    );
    assert_eq!(
        ieee.addresses(),
        (
            AddressResponseFailure::UNKNOWN_IEEE_ADDRESS,
            NETWORK_ADDRESS
        )
    );
    assert_eq!(nwk.status(), Ok(status));
    assert_eq!(ieee.status(), Ok(status));
}

#[test]
fn extended_constructors_preserve_empty_and_nonempty_lists() {
    for (addresses, expected) in [
        (&[][..], EMPTY_EXTENDED),
        (&[ASSOCIATED_ADDRESS][..], EXTENDED),
    ] {
        let list: ByteSizedVec<u16> = addresses.iter().copied().collect();
        let nwk = NwkAddrRsp::new(Ok(NwkAddrRspResponse::Extended {
            ieee_addr_remote_dev: IEEE_ADDRESS,
            nwk_addr_remote_dev: NETWORK_ADDRESS,
            start_index: START_INDEX,
            nwk_addr_assoc_dev_list: crate::storage::own(list.clone()),
        }));
        let ieee = IeeeAddrRsp::new(Ok(IeeeAddrRspResponse::Extended {
            ieee_addr_remote_dev: IEEE_ADDRESS,
            nwk_addr_remote_dev: NETWORK_ADDRESS,
            start_index: START_INDEX,
            nwk_addr_assoc_dev_list: crate::storage::own(list),
        }));
        assert_eq!(nwk.to_le_stream().collect::<Vec<_>>(), expected);
        assert_eq!(ieee.to_le_stream().collect::<Vec<_>>(), expected);
    }
}

#[test]
fn address_failures_reject_associated_device_fields() {
    assert!(NwkAddrRsp::from_le_stream(NWK_FAILURE.iter().copied().chain([0])).is_none());
    assert!(IeeeAddrRsp::from_le_stream(IEEE_FAILURE.iter().copied().chain([0])).is_none());
}

#[test]
fn node_descriptor_request_distinguishes_target_and_sender() {
    use zb_core::types::tlv::FragmentationParameters;

    let request = super::NodeDescReq::with_fragmentation(
        NETWORK_ADDRESS,
        FragmentationParameters::new(0, None, None),
    );
    let expected = [0x34, 0x12, 71, 1, 0, 0];
    assert_eq!(request.to_le_stream().collect::<Vec<_>>(), expected);
}

#[test]
fn node_descriptor_transmit_requires_both_tlvs_and_receive_accepts_legacy() {
    use crate::tlv::CommandTlvs;

    let status = Status::NoDescriptor;
    assert!(
        super::NodeDescRsp::new(NETWORK_ADDRESS, Err(status), CommandTlvs::default()).is_none()
    );
    let bytes = [
        0x89, 0x34, 0x12, 0, 9, 0, 0xff, 1, 2, 3, 4, 5, 6, 7, 8, 71, 4, 0, 0, 1, 0, 4,
    ];
    let response =
        super::NodeDescRsp::from_le_stream(bytes.into_iter()).expect("both required TLVs");
    assert_eq!(response.to_le_stream().collect::<Vec<_>>(), bytes);
    assert!(super::NodeDescRsp::from_le_stream(bytes[..3].iter().copied()).is_some());
    assert!(super::NodeDescRsp::from_le_stream(bytes[..15].iter().copied()).is_none());
}

#[test]
fn power_descriptor_follows_status_and_rejects_reserved_values() {
    use super::{PowerDescRsp, PowerDescriptor};

    let bytes = [0, 0x34, 0x12, 0x10, 0xc1];
    let response = PowerDescRsp::from_le_stream(bytes.into_iter()).expect("valid descriptor");
    assert_eq!(
        response.power_descriptor().map(PowerDescriptor::bits),
        Some(0xc110)
    );
    assert_eq!(response.to_le_stream().collect::<Vec<_>>(), bytes);
    for invalid in [
        &[0, 0x34, 0x12][..],
        &[0x89, 0x34, 0x12, 0x10, 0xc1],
        &[0, 0x34, 0x12, 0x13, 0xc1],
    ] {
        assert!(PowerDescRsp::from_le_stream(invalid.iter().copied()).is_none());
    }
    assert!(PowerDescRsp::from_le_stream([0x89, 0x34, 0x12].into_iter()).is_some());
}

#[test]
fn simple_descriptor_follows_status_and_respects_the_wire_length() {
    use zb_core::{Endpoint, Profile};

    use super::SimpleDescRsp;
    use crate::{AppFlags, SimpleDescriptor};

    let bytes = [0, 0x34, 0x12, 8, 1, 4, 1, 0, 0, 0, 0, 0];
    let response = SimpleDescRsp::from_le_stream(bytes.into_iter()).expect("valid descriptor");
    assert_eq!(response.to_le_stream().collect::<Vec<_>>(), bytes);
    assert!(SimpleDescRsp::from_le_stream([0, 0x34, 0x12, 0].into_iter()).is_none());
    assert!(SimpleDescRsp::from_le_stream([0x89, 0x34, 0x12, 0].into_iter()).is_some());
    assert!(
        SimpleDescRsp::from_le_stream([0x89].into_iter().chain(bytes[1..].iter().copied()))
            .is_none()
    );
    assert!(
        SimpleDescRsp::from_le_stream(
            [0, 0x34, 0x12, 9]
                .into_iter()
                .chain(bytes[4..].iter().copied())
                .chain([0])
        )
        .is_none()
    );

    let descriptor = |cluster_count| {
        SimpleDescriptor::new(
            Endpoint::default(),
            Profile::ZigbeeHomeAutomation,
            0,
            AppFlags::empty(),
            [0x0006].into_iter().cycle().take(cluster_count).collect(),
            ByteSizedVec::new(),
        )
    };
    let max_size = SimpleDescRsp::new(NETWORK_ADDRESS, Ok(descriptor(28))).unwrap();
    assert_eq!(max_size.descriptor().len(), 64);

    for count in [29, 124] {
        assert!(SimpleDescRsp::new(NETWORK_ADDRESS, Ok(descriptor(count))).is_none());
    }

    let legacy = [0, 0x34, 0x12, 66]
        .into_iter()
        .chain(descriptor(29).to_le_stream());
    let received = SimpleDescRsp::from_le_stream(legacy).expect("long peer descriptor is readable");
    assert_eq!(received.descriptor().len(), 66);
}

#[test]
fn discovery_exposes_green_power_as_a_typed_endpoint() {
    use zb_core::Endpoint;

    let active = super::ActiveEpRsp::from_le_stream([0, 0x34, 0x12, 1, 0xf2].into_iter()).unwrap();
    assert_eq!(active.active_eps().next(), Some(Ok(Endpoint::GreenPower)));
    let simple =
        crate::SimpleDescriptor::from_le_stream([0xf2, 4, 1, 0, 0, 0, 0, 0].into_iter()).unwrap();
    assert_eq!(simple.endpoint(), Ok(Endpoint::GreenPower));
}

#[test]
fn descriptor_and_address_responses_accept_complete_vendor_suffixes() {
    const VENDOR: [u8; 4] = [64, 1, 0x34, 0x12];

    for bytes in [SINGLE, EMPTY_EXTENDED, EXTENDED, NWK_FAILURE] {
        let wire = bytes.iter().copied().chain(VENDOR);
        assert!(NwkAddrRsp::from_le_stream(wire.clone()).is_some());
        assert!(IeeeAddrRsp::from_le_stream(wire).is_some());
    }
    assert!(NwkAddrRsp::from_le_stream(SINGLE.iter().copied().chain([64, 1, 0])).is_none());

    let power = [0, 0x34, 0x12, 0x10, 0xc1];
    assert!(super::PowerDescRsp::from_le_stream(power.into_iter().chain(VENDOR)).is_some());
    let simple_error = [0x89, 0x34, 0x12, 0];
    assert!(super::SimpleDescRsp::from_le_stream(simple_error.into_iter().chain(VENDOR)).is_some());
    let legacy_node_error = [0x89, 0x34, 0x12];
    let response = super::NodeDescRsp::from_le_stream(legacy_node_error.into_iter().chain(VENDOR))
        .expect("legacy response with a vendor extension");
    assert!(
        response
            .to_le_stream()
            .eq(legacy_node_error.into_iter().chain(VENDOR))
    );
}

#[test]
fn fixed_payload_suffix_ignores_unknown_local_tags_in_both_orders() {
    use super::{PowerDescRsp, RequestType};

    let power = [0, 0x34, 0x12, 0x10, 0xc1];
    let unknown = [1, 0, 0x94];
    let vendor = [64, 1, 0x34, 0x12];
    for suffix in [
        unknown.into_iter().chain(vendor).collect::<Vec<_>>(),
        vendor.into_iter().chain(unknown).collect(),
    ] {
        assert!(PowerDescRsp::from_le_stream(power.into_iter().chain(suffix)).is_some());
    }
    let duplicated = power
        .into_iter()
        .chain(unknown)
        .chain(vendor)
        .chain(unknown);
    assert!(PowerDescRsp::from_le_stream(duplicated).is_none());
    let truncated = power.into_iter().chain(vendor).chain([1, 0]);
    assert!(PowerDescRsp::from_le_stream(truncated).is_none());

    let overlap = SINGLE.iter().copied().chain([1, 1, 0x78, 0x56]);
    let extended = NwkAddrRsp::from_le_stream(overlap.clone()).unwrap();
    assert_eq!(
        extended.associated_devices().unwrap().addresses(),
        &[ASSOCIATED_ADDRESS]
    );
    let single =
        NwkAddrRsp::decode_for_request(RequestType::SingleDeviceResponse, overlap).unwrap();
    assert!(single.associated_devices().is_none());
}

#[test]
fn requested_extended_address_replies_require_a_count_and_expose_the_page() {
    use super::RequestType;

    let extended = RequestType::ExtendedResponse;
    assert!(NwkAddrRsp::decode_for_request(extended, SINGLE.iter().copied()).is_none());
    assert!(IeeeAddrRsp::decode_for_request(extended, SINGLE.iter().copied()).is_none());

    let reply = NwkAddrRsp::decode_for_request(extended, EXTENDED.iter().copied()).unwrap();
    let page = reply.associated_devices().unwrap();
    assert_eq!(page.count(), 1);
    assert_eq!(page.start_index(), Some(START_INDEX));
    assert_eq!(page.addresses(), &[ASSOCIATED_ADDRESS]);

    let reply = IeeeAddrRsp::decode_for_request(extended, EMPTY_EXTENDED.iter().copied()).unwrap();
    let page = reply.associated_devices().unwrap();
    assert_eq!(page.count(), 0);
    assert_eq!(page.start_index(), None);
    assert!(page.addresses().is_empty());
}

#[test]
fn address_response_request_type_resolves_overlapping_wire_layouts() {
    use super::RequestType;

    let suffix = [64, 127].into_iter().chain([0; 128]);
    let wire = SINGLE.iter().copied().chain(suffix);
    assert!(NwkAddrRsp::from_le_stream(wire.clone()).is_none());
    let single = NwkAddrRsp::decode_for_request(RequestType::SingleDeviceResponse, wire.clone())
        .expect("vendor extension on a single response");
    let extended = NwkAddrRsp::decode_for_request(RequestType::ExtendedResponse, wire.clone())
        .expect("64 associated devices on an extended response");
    assert!(single.to_le_stream().eq(SINGLE.iter().copied()));
    assert!(extended.to_le_stream().eq(wire));
}
