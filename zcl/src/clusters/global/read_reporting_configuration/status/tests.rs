use alloc::vec::Vec;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{Type, Uint8, Uint16, Uint64};

use super::{InvalidReportingRecord, ReportedConfiguration, Status};
use crate::global::read_reporting_configuration::Response;

const ATTRIBUTE_ID: u16 = 0x1234;
const MINIMUM: u16 = 10;
const MAXIMUM: u16 = 60;
const UINT16: u8 = 0x21;
const UINT64: u8 = 0x27;
const BOOL: u8 = 0x10;
const BITMAP64: u8 = 0x1f;
const FLOAT32: u8 = 0x39;
const FAILURE: u8 = 0x86;
const REPORTED: u8 = 0;
const RECEIVED: u8 = 1;
const TIME_OF_DAY: u8 = 0xe0;
const DATE: u8 = 0xe1;
const ANALOG: [u8; 11] = [0, 0, 0x34, 0x12, UINT16, 10, 0, 60, 0, 2, 0];
const DISCRETE: [u8; 9] = [0, 0, 0x34, 0x12, BITMAP64, 10, 0, 60, 0];
const TIMEOUT: [u8; 6] = [0, 1, 0x34, 0x12, 0x2c, 1];
const FAILED: [u8; 4] = [FAILURE, RECEIVED, 0x34, 0x12];

fn configuration(datatype: u8, change: Option<Type>) -> ReportedConfiguration {
    ReportedConfiguration {
        attribute_data_type: datatype,
        minimum_reporting_interval: MINIMUM,
        maximum_reporting_interval: MAXIMUM,
        reportable_change: change,
    }
}

#[test]
fn analog_change_uses_the_preceding_datatype_without_repeating_it() {
    let expected = configuration(UINT16, Some(Type::Uint16(Uint16::new(2))));
    let analog = Status::from_le_stream_exact(ANALOG.into_iter()).unwrap();
    assert_eq!(analog.direction(), REPORTED);
    assert_eq!(analog.attribute_id(), ATTRIBUTE_ID);
    assert_eq!(analog.reported_configuration(), Some(expected.clone()));
    assert_eq!(analog.to_le_stream().collect::<Vec<_>>(), ANALOG);
    assert_eq!(
        Status::reported(ATTRIBUTE_ID, expected)
            .to_le_stream()
            .collect::<Vec<_>>(),
        ANALOG
    );
}

#[test]
fn longest_supported_analog_change_fits_the_record_buffer() {
    let configuration = configuration(UINT64, Some(Type::Uint64(Uint64::new(2))));
    let record = Status::try_reported(ATTRIBUTE_ID, configuration).unwrap();
    let wire = [
        0, 0, 0x34, 0x12, UINT64, 10, 0, 60, 0, 2, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(record.clone().to_le_stream().collect::<Vec<_>>(), wire);
    assert_eq!(
        Status::from_le_stream_exact(wire.into_iter()).unwrap(),
        record
    );
}

#[test]
fn discrete_bitmap_needs_only_a_datatype_id() {
    let record = Status::from_le_stream_exact(DISCRETE.into_iter()).unwrap();
    assert_eq!(
        record.reported_configuration(),
        Some(configuration(BITMAP64, None))
    );
    assert_eq!(record.to_le_stream().collect::<Vec<_>>(), DISCRETE);
}

#[test]
fn receiver_and_failure_records_round_trip_without_sender_fields() {
    let received = Status::from_le_stream_exact(TIMEOUT.into_iter()).unwrap();
    assert_eq!(received.direction(), RECEIVED);
    assert_eq!(received.timeout_period(), Some(300));
    assert_eq!(received.reported_configuration(), None);
    assert_eq!(received.to_le_stream().collect::<Vec<_>>(), TIMEOUT);

    let failed = Status::from_le_stream_exact(FAILED.into_iter()).unwrap();
    assert_eq!(failed.status(), FAILURE);
    assert_eq!(failed.timeout_period(), None);
    assert_eq!(failed.reported_configuration(), None);
    assert_eq!(failed, Status::failed(ATTRIBUTE_ID, FAILURE, RECEIVED));
    assert_eq!(failed.to_le_stream().collect::<Vec<_>>(), FAILED);
}

#[test]
fn validates_thresholds_and_status_before_encoding() {
    let wrong_type = Some(Type::Uint8(Uint8::new(2)));
    for change in [None, wrong_type.clone()] {
        assert_eq!(
            Status::try_reported(ATTRIBUTE_ID, configuration(UINT16, change)),
            Err(InvalidReportingRecord::InvalidReportableChange(UINT16))
        );
    }
    assert_eq!(
        Status::try_reported(ATTRIBUTE_ID, configuration(BOOL, wrong_type)),
        Err(InvalidReportingRecord::InvalidReportableChange(BOOL))
    );
    assert_eq!(
        Status::try_reported(ATTRIBUTE_ID, configuration(FLOAT32, None)),
        Err(InvalidReportingRecord::InvalidReportableChange(FLOAT32))
    );
    assert!(Status::try_failed(ATTRIBUTE_ID, 0, RECEIVED).is_err());
    assert!(Status::try_failed(ATTRIBUTE_ID, FAILURE, 2).is_err());
}

#[test]
fn rejects_truncation_reserved_directions_and_unknown_threshold_layouts() {
    for record in [
        ANALOG.as_slice(),
        DISCRETE.as_slice(),
        TIMEOUT.as_slice(),
        FAILED.as_slice(),
    ] {
        for length in 0..record.len() {
            assert!(Status::from_le_stream(record[..length].iter().copied()).is_none());
        }
    }
    assert!(Status::from_le_stream([0, 2, 0, 0].into_iter()).is_none());
    for datatype in [FLOAT32, u8::MAX] {
        let mut unsupported = DISCRETE;
        unsupported[4] = datatype;
        assert!(Status::from_le_stream(unsupported.into_iter()).is_none());
    }
}

#[test]
fn keeps_mixed_record_boundaries_and_rejects_malformed_tails() {
    assert!(Response::from_le_stream(ANALOG.into_iter().chain([0, 0, 1])).is_none());
    let wire = FAILED
        .into_iter()
        .chain(ANALOG)
        .chain(TIMEOUT)
        .chain(DISCRETE);
    let response = Response::from_le_stream(wire.clone()).unwrap();
    let [failed, analog, received, discrete] = response.records() else {
        panic!("expected four reporting records");
    };
    assert_eq!(failed.status(), FAILURE);
    assert_eq!(
        analog.reported_configuration().unwrap().attribute_data_type,
        UINT16
    );
    assert_eq!(received.timeout_period(), Some(300));
    assert_eq!(
        discrete.reported_configuration(),
        Some(configuration(BITMAP64, None))
    );
    assert_eq!(
        response.to_le_stream().collect::<Vec<_>>(),
        wire.clone().collect::<Vec<_>>()
    );
    assert!(Response::from_le_stream(wire.chain([0, 0, 1])).is_none());
}

#[test]
fn frame_parser_reads_more_than_255_reporting_statuses() {
    use crate::Frame;

    const COUNT: u16 = 256;
    const ON_OFF_CLUSTER: u16 = 0x0006;
    const RESPONSE_HEADER: [u8; 3] = [0x18, 0x42, 0x09];
    let records = (0..COUNT).flat_map(|id| [FAILURE, RECEIVED].into_iter().chain(id.to_le_bytes()));
    let wire = RESPONSE_HEADER.into_iter().chain(records);
    let (header, payload) = Frame::parse(ON_OFF_CLUSTER, wire.clone())
        .unwrap()
        .into_parts();
    let response = Response::try_from(payload).unwrap();
    assert_eq!(response.records().len(), usize::from(COUNT));
    assert_eq!(response.records().last().unwrap().attribute_id(), COUNT - 1);
    assert!(
        header
            .to_le_stream()
            .chain(response.to_le_stream())
            .eq(wire.clone())
    );
    assert!(Frame::parse(ON_OFF_CLUSTER, wire.chain([FAILURE, RECEIVED])).is_err());
}

#[test]
fn read_reporting_response_requires_at_least_one_record() {
    use crate::Frame;

    const ON_OFF_CLUSTER: u16 = 0x0006;
    const HEADER: [u8; 3] = [0x18, 0x42, 0x09];
    assert!(Frame::parse(ON_OFF_CLUSTER, HEADER.into_iter()).is_err());
    assert!(Frame::parse(ON_OFF_CLUSTER, HEADER.into_iter().chain(FAILED)).is_ok());
    assert!(Response::try_new(alloc::boxed::Box::new([])).is_none());
    let records = core::iter::once(Status::failed(ATTRIBUTE_ID, FAILURE, RECEIVED)).collect();
    assert!(Response::new(records).to_le_stream().eq(FAILED));
}

#[cfg(feature = "serde")]
#[test]
fn serde_read_reporting_response_rejects_an_empty_record_list() {
    assert!(serde_json::from_value::<Response>(serde_json::json!({"records": []})).is_err());
    let response = Response::from_le_stream_exact(FAILED.into_iter()).unwrap();
    let json = serde_json::to_value(&response).unwrap();
    assert!(json["records"].is_array());
    assert_eq!(serde_json::from_value::<Response>(json).unwrap(), response);
}

#[cfg(feature = "serde")]
#[test]
fn validates_deserialized_fields_before_allowing_wire_encoding() {
    let mut fields = Status::from_le_stream(ANALOG.into_iter()).unwrap().0;
    assert!(fields.validate().is_ok());
    fields.reportable_change = None;
    assert!(fields.validate().is_err());

    let mut fields = Status::received(ATTRIBUTE_ID, 300).0;
    assert!(fields.validate().is_ok());
    fields.minimum_reporting_interval = Some(MINIMUM);
    assert!(fields.validate().is_err());

    let mut fields = Status::failed(ATTRIBUTE_ID, FAILURE, RECEIVED).0;
    assert!(fields.validate().is_ok());
    fields.timeout_period = Some(300);
    assert!(fields.validate().is_err());
}

#[test]
fn floating_point_thresholds_keep_the_next_record_aligned() {
    const FLOAT: [u8; 13] = [0, 0, 0x34, 0x12, FLOAT32, 10, 0, 60, 0, 0, 0, 0x80, 0x3f];
    let wire = FLOAT.into_iter().chain(TIMEOUT);
    let response = Response::from_le_stream(wire.clone()).unwrap();
    assert_eq!(
        response.records()[0]
            .reported_configuration()
            .unwrap()
            .reportable_change,
        Some(Type::SinglePrecision(zb_core::types::SinglePrecision::new(
            0x3f80_0000
        )))
    );
    assert!(response.to_le_stream().eq(wire));
}

#[test]
fn calendar_change_thresholds_are_independent_of_calendar_values() {
    for (datatype, change) in [
        (DATE, [0; 4]),
        (DATE, [0xff; 4]),
        (TIME_OF_DAY, [24, 0, 0, 0]),
    ] {
        let wire = [0, REPORTED, 0x34, 0x12, datatype, 10, 0, 60, 0]
            .into_iter()
            .chain(change)
            .chain(TIMEOUT);
        let response = Response::from_le_stream_exact(wire.clone()).unwrap();
        let [record, next] = response.records() else {
            panic!("expected a threshold and a timeout record");
        };
        let configuration = record.reported_configuration().unwrap();
        assert!(
            configuration
                .reportable_change
                .unwrap()
                .to_le_stream()
                .eq(core::iter::once(datatype).chain(change))
        );
        assert_eq!(next.timeout_period(), Some(300));
        assert!(response.to_le_stream().eq(wire));
    }
    assert!(Type::from_le_stream_exact([DATE, 0, 0, 0, 0].into_iter()).is_err());
    assert!(Type::from_le_stream_exact([TIME_OF_DAY, 24, 0, 0, 0].into_iter()).is_err());
}

#[test]
fn calendar_thresholds_with_invalid_fields_cannot_be_reused_as_attributes() {
    use crate::global::{
        Selector, report_attributes, write_attributes, write_attributes_structured,
    };

    const CALENDAR_CASES: [(u8, [u8; 4], bool); 7] = [
        (DATE, [0; 4], false),
        (DATE, [123, 2, 29, 3], false),
        (TIME_OF_DAY, [24, 0, 0, 0], false),
        (DATE, [0xff, 2, 29, 0xff], true),
        (DATE, [0xff; 4], true),
        (TIME_OF_DAY, [0; 4], true),
        (TIME_OF_DAY, [0xff; 4], true),
    ];
    let selector = Selector::from_le_stream(core::iter::once(0)).unwrap();
    for (datatype, change, valid) in CALENDAR_CASES {
        let wire = [0, REPORTED, 0x34, 0x12, datatype, 10, 0, 60, 0]
            .into_iter()
            .chain(change);
        let status = Status::from_le_stream_exact(wire.clone()).unwrap();
        let value = status
            .reported_configuration()
            .unwrap()
            .reportable_change
            .unwrap();
        assert!(status.to_le_stream().eq(wire));

        let write = write_attributes::Record::try_new(ATTRIBUTE_ID, value.clone());
        let structured = write_attributes_structured::Record::try_new(
            ATTRIBUTE_ID,
            selector.clone(),
            value.clone(),
        );
        let report = report_attributes::AttributeReport::try_new(ATTRIBUTE_ID, value);
        assert_eq!(write.is_some(), valid);
        assert_eq!(structured.is_some(), valid);
        assert_eq!(report.is_some(), valid);
        if let Some(record) = write {
            assert_eq!(
                write_attributes::Record::from_le_stream_exact(record.clone().to_le_stream()),
                Ok(record)
            );
        }
    }
}

#[cfg(feature = "serde")]
#[test]
fn serde_retains_the_existing_date_threshold_representation() {
    let json = serde_json::json!({
        "code": 0, "direction": 0, "attribute_id": ATTRIBUTE_ID,
        "attribute_data_type": DATE, "minimum_reporting_interval": MINIMUM,
        "maximum_reporting_interval": MAXIMUM, "timeout_period": null,
        "reportable_change": {"Date": {"year": 0, "month": 0, "day_of_month": 0, "day_of_week": 0}}
    });
    assert!(serde_json::from_value::<Type>(json["reportable_change"].clone()).is_err());
    let record = serde_json::from_value::<Status>(json.clone()).unwrap();
    assert_eq!(serde_json::to_value(&record).unwrap(), json);
    assert!(
        record
            .to_le_stream()
            .eq([0, REPORTED, 0x34, 0x12, DATE, 10, 0, 60, 0, 0, 0, 0, 0])
    );
}
