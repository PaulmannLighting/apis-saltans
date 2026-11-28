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
fn independent_aps_payload_feature_is_supported() {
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

#[cfg(not(feature = "alloc"))]
mod bounded {
    use zb_core::TypeId;

    use super::super::{
        ATTRIBUTE_IDS_CAPACITY, IMAGE_DATA_CAPACITY, ImageData, PAYLOAD_CAPACITY, RECORDS_CAPACITY,
        REPORTABLE_CHANGE_CAPACITY,
    };
    use super::*;
    use crate::{Analog, Command, Directed, Direction, ReportingConfiguration, Scope, Scoped};

    struct ArbitraryBytes(usize);
    impl TypeId for ArbitraryBytes {
        const ID: u8 = 0x21;
    }
    impl Command for ArbitraryBytes {
        const ID: u8 = 0;
    }
    impl Directed for ArbitraryBytes {
        const DIRECTION: Direction = Direction::ClientToServer;
    }
    impl Scoped for ArbitraryBytes {
        const SCOPE: Scope = Scope::Global;
    }
    impl ToLeStream for ArbitraryBytes {
        type Iter = core::iter::RepeatN<u8>;
        fn to_le_stream(self) -> Self::Iter {
            core::iter::repeat_n(0, self.0)
        }
    }

    #[test]
    fn collections_reject_excess_elements() {
        let full = [0x34, 0x12].repeat(ATTRIBUTE_IDS_CAPACITY);
        assert!(ReadAttributes::from_le_stream(full.into_iter()).is_some());
        let excessive = [0x34, 0x12].repeat(ATTRIBUTE_IDS_CAPACITY + 1);
        assert!(ReadAttributes::from_le_stream(excessive.into_iter()).is_none());
        assert!(
            crate::global::configure_reporting::Response::from_le_stream(
                [0x86, 0, 0, 0].repeat(RECORDS_CAPACITY + 1).into_iter()
            )
            .is_none()
        );
        assert_eq!(
            ImageData::try_from_iter(core::iter::repeat_n(0, IMAGE_DATA_CAPACITY + 1))
                .expect_err("excess image data")
                .capacity,
            IMAGE_DATA_CAPACITY
        );
    }

    #[test]
    fn bounded_decoding_accepts_more_than_four_records_when_capacity_allows() {
        use crate::global::read_attributes::Response;

        const RECORD: [u8; 5] = [0x34, 0x12, 0x00, 0x10, 0x01];
        const COUNT: usize = 5;
        let decoded = Response::from_le_stream(RECORD.repeat(COUNT).into_iter());
        if RECORDS_CAPACITY < COUNT {
            assert!(decoded.is_none());
        } else {
            assert_eq!(decoded.unwrap().records().len(), COUNT);
        }
    }

    #[test]
    fn default_bounded_storage_decodes_six_attributes_and_long_values() {
        use zb_core::types::Type;

        use crate::global::read_attributes::Response;

        const READBACK_RECORDS: u16 = 6;
        const LONG_LENGTHS: [u16; 2] = [257, 1024];
        const BOOLEAN_TYPE: u8 = 0x10;
        const LONG_OCTET_STRING_TYPE: u8 = 0x43;

        if option_env!("ZIGBEE_ZCL_RECORDS_CAPACITY").is_none() {
            let bytes = (0..READBACK_RECORDS).flat_map(|attribute_id| {
                attribute_id
                    .to_le_bytes()
                    .into_iter()
                    .chain([0, BOOLEAN_TYPE, 1])
            });
            let frame = Frame::parse(0x0006, [0x08, 0x42, 0x01].into_iter().chain(bytes))
                .expect("six attribute values fit");
            let response = Response::try_from(frame.into_payload()).unwrap();
            assert_eq!(response.records().len(), usize::from(READBACK_RECORDS));
        }
        if option_env!("ZIGBEE_ZCL_VALUE_CAPACITY").is_none() {
            for length in LONG_LENGTHS {
                let bytes = core::iter::once(LONG_OCTET_STRING_TYPE)
                    .chain(length.to_le_bytes())
                    .chain(core::iter::repeat_n(0xab, usize::from(length)));
                let value = Type::from_le_stream(bytes).expect("long octet string fits");
                let Type::LongOctetString(value) = value else {
                    panic!("expected a long octet string");
                };
                assert_eq!(value.as_bytes().unwrap().len(), usize::from(length));
            }
        }
    }

    #[test]
    fn compact_profile_fits_the_inline_memory_budget() {
        use core::mem::size_of;

        use zb_core::constants::ZCL_VALUE_CAPACITY;

        const COMPACT_VALUE_CAPACITY: usize = 256;
        const COMPACT_RECORD_CAPACITY: usize = 5;
        const FRAME_BUDGET: usize = 2048;
        let other_overrides = [
            option_env!("ZIGBEE_ZCL_ATTRIBUTE_IDS_CAPACITY"),
            option_env!("ZIGBEE_ZCL_COMMAND_IDS_CAPACITY"),
            option_env!("ZIGBEE_ZCL_INDEXES_CAPACITY"),
            option_env!("ZIGBEE_ZCL_IMAGE_DATA_CAPACITY"),
            option_env!("ZIGBEE_ZCL_EXTENSIONS_CAPACITY"),
            option_env!("ZIGBEE_ZCL_REPORTABLE_CHANGE_CAPACITY"),
        ];
        if ZCL_VALUE_CAPACITY <= COMPACT_VALUE_CAPACITY
            && RECORDS_CAPACITY <= COMPACT_RECORD_CAPACITY
            && other_overrides.iter().all(Option::is_none)
        {
            assert!(size_of::<Frame<crate::Cluster>>() <= FRAME_BUDGET);
        }
    }

    #[test]
    fn command_serialization_checks_payload_capacity() {
        let full = UnsequencedFrame::try_from_command(ArbitraryBytes(PAYLOAD_CAPACITY))
            .expect("exact capacity");
        assert_eq!(full.payload().len(), PAYLOAD_CAPACITY);
        assert_eq!(
            UnsequencedFrame::try_from_command(ArbitraryBytes(PAYLOAD_CAPACITY + 1))
                .expect_err("overflow")
                .capacity,
            PAYLOAD_CAPACITY
        );
    }

    #[test]
    fn generic_analog_configuration_checks_width_and_capacity() {
        use crate::ConfigurationError;

        let short = Analog::new(0, 1, ArbitraryBytes(1)).try_into_configuration(0);
        assert_eq!(
            short,
            Err(ConfigurationError::InvalidChangeWidth { expected: 2 })
        );
        let exact = Analog::new(0, 1, ArbitraryBytes(2)).try_into_configuration(0);
        assert_eq!(exact.is_ok(), REPORTABLE_CHANGE_CAPACITY >= 2);
        let long = Analog::new(0, 1, ArbitraryBytes(3)).try_into_configuration(0);
        if REPORTABLE_CHANGE_CAPACITY < 3 {
            assert!(matches!(
                long,
                Err(ConfigurationError::Capacity(error)) if error.capacity == REPORTABLE_CHANGE_CAPACITY
            ));
        } else {
            assert_eq!(
                long,
                Err(ConfigurationError::InvalidChangeWidth { expected: 2 })
            );
        }
    }
}

#[cfg(feature = "alloc")]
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
