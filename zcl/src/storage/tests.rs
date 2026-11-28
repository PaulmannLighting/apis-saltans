use alloc::vec::Vec;

use le_stream::{FromLeStream, ToLeStream};

use crate::global::read_attributes::Command as ReadAttributes;
use crate::global::report_attributes::Command as ReportAttributes;
use crate::ota_upgrade::{ImageBlock, ImageBlockResponsePayload, ImageId};
use crate::{Frame, UnsequencedFrame};

const IMAGE: ImageId = ImageId::new(0x1234, 0x5678, 0x90ab_cdef);
const OFFSET: u32 = 42;
// Attribute id, uint16 type, value; no collection length prefix.
const REPORT: &[u8] = &[0, 0, 0x21, 0x34, 0x12];
const ATTRIBUTE_IDS: &[u8] = &[0x34, 0x12, 0x78, 0x56];

#[test]
fn raw_attribute_lists_preserve_encoding_and_reject_truncation() {
    let command = ReadAttributes::from_le_stream(ATTRIBUTE_IDS.iter().copied()).expect("valid IDs");
    assert_eq!(command.attribute_ids(), [0x1234, 0x5678]);
    assert_eq!(command.to_le_stream().collect::<Vec<_>>(), ATTRIBUTE_IDS);
    assert!(ReadAttributes::from_le_stream([0x34].into_iter()).is_none());
    let report = ReportAttributes::from_le_stream(REPORT.iter().copied()).expect("valid report");
    assert_eq!(report.to_le_stream().collect::<Vec<_>>(), REPORT);
}

#[test]
fn decodes_read_responses_with_allocator_backed_storage() {
    use crate::global::read_attributes::Response;

    const ON_OFF_CLUSTER: u16 = 0x0006;
    const RESPONSE_HEADER: [u8; 3] = [0x08, 0x42, 0x01];
    const BOOLEAN_VALUE: [u8; 3] = [0x00, 0x10, 0x01];

    let decode = || {
        for count in [1_u16, 6] {
            let wire = RESPONSE_HEADER
                .into_iter()
                .chain((0..count).flat_map(|id| id.to_le_bytes().into_iter().chain(BOOLEAN_VALUE)));
            let frame = Frame::parse(ON_OFF_CLUSTER, core::hint::black_box(wire)).unwrap();
            let response = Response::try_from(frame.into_payload()).unwrap();
            assert_eq!(response.records().len(), usize::from(count));
        }
    };

    #[cfg(debug_assertions)]
    decode();

    #[cfg(not(debug_assertions))]
    {
        extern crate std;

        const STACK_BYTES: usize = 32 * 1024;
        std::thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(decode)
            .unwrap()
            .join()
            .unwrap();
    }
}

#[test]
fn decodes_long_attribute_values() {
    use zb_core::types::Type;

    use crate::global::read_attributes::Response;

    const RESPONSE_HEADER: [u8; 3] = [0x08, 0x42, 0x01];
    const ATTRIBUTE_HEADER: [u8; 4] = [0x34, 0x12, 0x00, 0x43];
    for length in [257_u16, 1024, 1025] {
        let wire = RESPONSE_HEADER
            .into_iter()
            .chain(ATTRIBUTE_HEADER)
            .chain(length.to_le_bytes())
            .chain(core::iter::repeat_n(0xab, usize::from(length)));
        let frame = Frame::parse(0x0006, wire).unwrap();
        let response = Response::try_from(frame.into_payload()).unwrap();
        let [record] = response.records() else {
            panic!("expected one attribute record");
        };
        let Type::LongOctetString(value) = record.clone().into_parts().1.unwrap() else {
            panic!("expected a long octet string");
        };
        assert_eq!(value.as_bytes().unwrap().len(), usize::from(length));
    }
}

#[test]
fn maximum_ota_block_preserves_wire_format() {
    let data = super::test_image_data(core::iter::repeat_n(0xab, ImageBlock::MAX_DATA_SIZE));
    let block = ImageBlock::try_new(IMAGE, OFFSET, data).expect("maximum block fits");
    let response = ImageBlockResponsePayload::Success(block);
    let wire: Vec<_> = response.clone().to_le_stream().collect();
    let expected: Vec<_> = core::iter::once(0)
        .chain(IMAGE.to_le_stream())
        .chain(OFFSET.to_le_bytes())
        .chain(core::iter::once(u8::MAX))
        .chain(core::iter::repeat_n(0xab, ImageBlock::MAX_DATA_SIZE))
        .collect();
    assert_eq!(wire, expected);
    assert_eq!(
        ImageBlockResponsePayload::from_le_stream(wire.into_iter()),
        Some(response)
    );
}

#[test]
fn converts_aps_payload_to_zcl_frame() {
    use zb_aps::data::{DataHeaderParameters, Header};
    use zb_aps::{Data, Destination, Payload};
    use zb_core::{Endpoint, Profile};
    const WIRE: &[u8] = &[0x01, 42, 0x01]; // On command.
    let payload = Payload::from_le_stream(WIRE.iter().copied()).expect("APS payload fits");
    let aps = Data::new(
        Header::new(DataHeaderParameters {
            destination: Destination::Unicast(Endpoint::Data),
            cluster_id: zb_core::Cluster::OnOff.as_u16(),
            profile_id: Profile::ZigbeeHomeAutomation.as_u16(),
            source_endpoint: Endpoint::Data,
            counter: 0,
            extended: None,
        }),
        payload,
    );
    let parsed = Frame::try_from(aps).expect("valid ZCL");
    assert!(crate::on_off::On::try_from(parsed.into_payload()).is_ok());
}

#[test]
fn allocating_types_and_infallible_conversions_remain_available() {
    use alloc::boxed::Box;

    use bytes::Bytes;
    use zb_core::types::Uint16;

    use crate::global::configure_reporting::send::AttributeReportingConfiguration;
    use crate::{Analog, basic};
    let _: AttributeReportingConfiguration =
        basic::SendReport::ClusterRevision(Analog::new(0, 1, Uint16::new(1))).into();
    let command = ReadAttributes::new(Box::new([0x1234]));
    let frame: UnsequencedFrame<Bytes> = UnsequencedFrame::from_command(command);
    assert_eq!(frame.payload().as_ref(), [0x34, 0x12]);
}
