# apis-saltans-zcl

Zigbee Cluster Library (ZCL) frame, command, attribute, and cluster definitions.

This crate provides typed ZCL frame handling plus cluster command, attribute, and value models for global and
cluster-specific ZCL traffic.

## Status

This crate is under active development and currently implements a substantial, but not complete, subset of ZCL. Command
runtime dispatch and attribute coverage are tracked separately: some clusters expose attributes even when they do not yet
have cluster-specific command dispatch.

## Crate Characteristics

- `no_std`, with a global allocator required
- little-endian serialization/deserialization via `le-stream`
- depends on the local `apis-saltans-core` core crate

## Features

- `serde` enables serialization support

## Build-Time Configuration

- `ZCL_DISABLE_DEFAULT_RESPONSE=true`: set the default value of
  `Command::DISABLE_DEFAULT_RESPONSE` for command types that do not provide an
  explicit `disable_default_response: ...;` override in their `zcl_command!`
  invocation. Outgoing frames built from those commands set the ZCL frame
  control disable-default-response bit. Commands with an explicit override keep
  their configured value.

## Public API Overview

Top-level re-exports include:

- Framing:
    - `Frame<T>`, `Header`, `Control`, `Scope`, `Direction`, `ParseFrameError`
- Commands:
    - `Command` trait
    - `CommandDispatch` trait
- Clusters:
    - `Cluster` enum (runtime command container)
    - cluster modules: `general`, `global`, `ias`, `lighting`, `measurement_and_sensing`
- Attributes:
    - `Readable`, `Writable`
    - global `AttributeReport` enum with `AttributeReport::parse(cluster_id, attribute_id, typ)`
    - `ParseAttributeError`, `InvalidType`
- Common:
    - `Status`, `Options`

## Frame Model

A ZCL frame is represented as:

- `Header`
- `payload` (`T`)

For parsed runtime payloads, use `Frame<Cluster>`. Raw APS data arrives as
`zb_aps::Data<bytes::Bytes>` and can be converted into a parsed ZCL
frame; direct byte-stream parsing is available through `Frame::parse(cluster_id,
bytes)`.

`Header` includes:

- scope (`Global` or `ClusterSpecific`)
- direction (`ClientToServer` / `ServerToClient`)
- manufacturer-specific code (optional)
- sequence number
- command ID

## Cluster Coverage (Current Runtime Dispatch)

`Cluster` currently dispatches these command groups:

- Global commands
- General cluster commands:
    - Basic
    - Groups
    - Identify
    - On/Off
    - Level
    - Alarms
    - Scenes
    - OTA Upgrade
- Lighting cluster commands:
    - Color Control
- IAS cluster commands:
    - IAS Zone

The repository also contains additional cluster and attribute modules that are not yet wired into the top-level runtime
`Cluster` command dispatch enum.

## Attribute Coverage

Implemented attribute modules generate typed `Id`, `Readable`, `Writable`, `Reportable`, `SendReport`, and `Scene`
enums. `Id`/`Readable`, `Writable`, and `Scene` follow the declared access flags. `Reportable` and
`SendReport` cover all declared attributes and globals, including attributes without `P`: ZCL §2.5.7.3
allows reporting as a manufacturer option. Attribute-specific restrictions still apply, and a typed
configuration does not guarantee device support. Check Discover Attributes Extended access bits and
the Configure Reporting response. This does not grant extra read or write access: ordinary `R` remains
read-only; optional writing requires an explicit exception such as `R*W` in the specification.

`SendReport` associates attribute names with
their ZCL wire types; its variants use the attribute IDs as `u16` discriminants, while its `Reportable` implementation
returns the attribute and wire type IDs. The global readable attributes `ClusterRevision` and
`AttributeReportingStatus` are included in every cluster attribute module.

Current attribute modules include:

- General:
    - Basic
    - Power Configuration
    - Device Temperature Configuration
    - Identify
    - Groups
    - Scenes
    - On/Off
    - Level Control
    - Alarms
    - Time
    - OTA Upgrade
- Measurement and Sensing:
    - Illuminance Measurement
    - Illuminance Level Sensing
    - Occupancy Sensing
- Lighting:
    - Ballast Configuration
    - Color Control
- IAS:
    - IAS Zone

For reports, use `zb_zcl::AttributeReport::parse(cluster_id, attribute_id, typ)` to map a raw cluster ID,
attribute ID, and ZCL `Type` into the corresponding typed reportable attribute enum.

## OTA Upgrade

The `ota_upgrade` module implements cluster `0x0019` end to end. Its runtime command enum covers
Image Notify, Query Next Image, Image Block/Page transfer, Upgrade End, and Query Specific File
request/response commands. Status-dependent response layouts are represented by `QueryResponse`
and `ImageBlockResponsePayload`, while `ImageBlock::try_new` ensures image data fits the wire
protocol's one-octet data-size field.

OTA clients construct `UpgradeComplete::new(image)` after successful validation, or
`UpgradeIncomplete::new(reason, image)` with an `UpgradeIncompleteReason`. Both encode command
`0x06`; the successful type expects `UpgradeEndResponse`, while the incomplete type expects only
a `DefaultResponse`. Incoming packets decode into
`UpgradeEndRequest::Complete` or `UpgradeEndRequest::Incomplete` based on the status byte.
Unknown statuses and truncated payloads are rejected. Checked `TryFrom<UpgradeEndRequest>`
conversions extract a concrete request and return the original enum on a variant mismatch.

```rust
use zb_zcl::ota_upgrade::{ImageId, QueryNextImageRequest};

const MANUFACTURER_CODE: u16 = 0x1234;
const IMAGE_TYPE: u16 = 0x0001;
const CURRENT_FILE_VERSION: u32 = 0x0102_0304;
const HARDWARE_VERSION: u16 = 0x0002;

let image = ImageId::new(MANUFACTURER_CODE, IMAGE_TYPE, CURRENT_FILE_VERSION);
let request = QueryNextImageRequest::new(image, Some(HARDWARE_VERSION));
assert_eq!(request.image(), image);
```

## Serialization and Parsing

The default-off `relaxed-view-scene` Cargo feature accepts successful standard View Scene replies
with a final Color Control field set that declares 13 data bytes and supplies exactly 9. The
decoder fills the omitted Color Loop Time with `Uint16::NONE` (`0xffff`) and Color Temperature
with the ZCL undefined value (`0x0000`). Re-encoding writes a complete 13-byte field set with those
placeholders. Other scene commands and correctly sized field sets use their ordinary decoding.

- Encode any typed frame/command with `ToLeStream`
- Parse bytes with `Frame::parse(cluster_id, bytes)` into `Frame<Cluster>`
- Construct outgoing frames without a transaction sequence using `UnsequencedHeader` and
  `UnsequencedFrame<T>`
- Convert a typed command directly with `UnsequencedFrame::from_command`
- Assign the transaction sequence by consuming an unsequenced frame with
  `UnsequencedFrame::into_frame`
- Override its default-response flag with
  `UnsequencedFrame::with_disable_default_response`
- Parse failures are surfaced as `ParseFrameError`:
    - missing header
    - invalid scope/type
    - invalid cluster/command id
    - insufficient payload

Frame, attribute, and date-code parse errors implement `core::error::Error`. Variants that retain a
lower-level parsing or invalid-type error expose it as their source and support conversion with the
`?` operator.

## Quick Start

### Encode a Global Default Response Payload

```rust
use le_stream::ToLeStream;
use zb_zcl::clusters::global::default_response::DefaultResponse;

let response = DefaultResponse::new(0x00, 0x01);
let bytes: Vec<u8> = response.to_le_stream().collect();
assert!(!bytes.is_empty());
```

### Parse a ZCL Frame into a Runtime Cluster Command

```rust
use zb_zcl::Frame;

let bytes = vec![0x18, 0x11, 0x0B, 0x00, 0x01];
let parsed = Frame::parse(0x0006, bytes.into_iter());
assert!(parsed.is_ok());
```

## Configure Reporting

Both frame directions accept the same Configure Reporting payload. Each
`ConfigurationRecord` supplies its own send or receive direction. Use
`Send::from_records` or `Receive::from_records` to combine both record directions.
The existing `new` constructors accept homogeneous record lists.

`global::configure_reporting::Response` accepts a single `0x00` for request-wide
success or one or more complete failures. Use `response.is_success()` to check
whether all requested attributes were configured. Use `AttributeStatus::success()`
or `AttributeStatus::failure()` to construct records. The response constructor
returns `None` for an empty list or for success combined with any other record.

## Attribute Traits

The crate provides type-safe patterns for attribute access:

- `Readable`: map attribute IDs and wire `zb_core::types::Type` values into strongly typed readable attribute
  enums/structs.
- `Writable`: convert writable attribute values into global write records.
- `Reportable`: retrieve the attribute and ZCL data type IDs from generated `SendReport` enums.
- `AttributeReport`: parse reported values across all implemented cluster attribute modules.
- `SendReport`: associate a reportable attribute with its ZCL wire type and retrieve the wire type ID.

This is intended to keep attribute handling explicit and strongly typed across clusters.

## Dependencies

Key dependencies:

- `apis-saltans-core` (core protocol definitions)
- `le-stream`
- `heapless`
- `bitflags`
- `num_enum` (primitive conversions for fieldless integer-representation enums)
- `repr-discriminant`
- `strum` (round-trippable names for generated attribute ID enums)

## Related Workspace Crates

- `apis-saltans-core`: core datatypes and TLV support
- `apis-saltans-aps`: APS frame definitions
- `apis-saltans-zdp`: ZDP service and command models

## Typed response contracts

Commands declaring a response implement `apis_saltans_core::ExpectResponse<Cluster>`. The associated
`Response` type defines all accepted response forms:

- A concrete response type requires that specific result.
- `global::default_response::DefaultResponse` accepts only a Default Response. Remove All Groups,
  Add Group If Identifying, and `UpgradeIncomplete` use this type.
- `MaybeDefault<T>` accepts either `Specific(T)` or `Default(DefaultResponse)`. Default Responses
  preserve success, failure, and unknown statuses for the caller to inspect.

`ZclResponseType` matches typed command headers by scope, command ID, and accepted direction.
`MaybeDefault<T>` accepts the headers
matched by `T` plus Default Response headers, and its `TryFrom<Cluster>` implementation converts
either variant. Custom response enums can implement the same traits for other alternatives.
The coordinator separately checks transaction identity and the embedded original command ID.
A Default Response not accepted by the response type produces a device-status error, or an
unexpected-default error when it reports success without the required specific result.

Use the `response:` declaration in `zcl_command!` to select the complete response type, for example
`response: MaybeDefault<Response>;`. No policy constant or macro policy declaration is needed.
Response acceptance is independent of the outgoing disable-default-response flag.

To discover commands generated by a remote client cluster, use
`global::discover_commands_generated::ClientCommand` with the typed response `ClientResponse`.
The request travels server-to-client and the reply travels client-to-server. The existing
`Command` and `Response` types address a remote server cluster.

Attribute value types implement `ReportingType` to select their reporting parameters.
Type aliases inherit this choice; custom types explicitly choose `Analog<T>` or `Discrete<T>`
through the associated `Configuration` type.

Read Attributes and Read Reporting Configuration responses expose their complete wire-order
records through `records()`. A truncated or malformed record invalidates the whole response.
Decoders accept at most 255 records.

For Write Attributes responses, `is_success()` identifies request-wide success. `failures()`
exposes each failed attribute's status and ID in wire order. The decoder also accepts complete
legacy records that pair a success status with an attribute ID. Encoding omits those records and
uses a single status byte for request-wide success. Use `Response::success()` to construct it.

Read Reporting Configuration records carry sender settings, a receive timeout, or a failure
status. Sender records carry the datatype once. Analog datatypes, including all three floating-point widths, require a matching
reportable change. Discrete datatypes carry no change threshold. Use `Status::try_reported` and `Status::try_failed`
to validate configurations from external inputs. `Status::received` constructs a timeout
record directly.


## Allocation

ZCL is `no_std` and requires a global allocator. It enables allocator support in Core,
APS, and le-stream. When migrating from a release with optional allocation, remove
`alloc` from the ZCL dependency's feature list.

`storage` exposes owned collections, including `Box<[T]>` for records and
`Bytes` for outgoing command payloads. The APS input conversion uses
`zb_aps::Payload`. Lists that are unprefixed on the wire retain their encoding.
Structured selectors allow up to 15 indexes, and OTA image blocks allow up to 255
bytes.

`scenes::ExtensionFieldSets::try_from_iter` builds scene attributes. The codec
emits a length-delimited field set per cluster. Supply every preceding attribute
in the cluster's ZCL field order when including a later attribute such as Color
Control's color temperature.

Group and scene frame parsing and standalone wire decoding check the default
UTF-8 encoding and the 16-character name limit. For a peer-declared encoding,
use `Frame::parse_with_name_decoder` for frames or
`SceneTable::from_le_stream_with_name_decoder` for stored entries. Serde
preserves the original name octets in commands and scene entries. When importing
those records, use the peer's encoding to validate the character count. Standalone
`GroupName` and `SceneName` deserialization uses UTF-8 by default. Use the
`deserialize_encoded` adapter for standalone names in another encoding.

Scene constructors accept the legacy short string in const contexts. Use
`new_with_name` with a `SceneName` to construct scenes with longer UTF-8 encodings.

### Command and reporting construction

- Use `UnsequencedFrame::from_command` to serialize a typed command, or
  `UnsequencedFrame::try_from_command_in_direction` to select a direction for a
  bidirectional command.
- Convert a generated `SendReport` into an attribute reporting record with
  `From`. Generic `ReportingConfiguration::into_configuration` now returns
  a `Result` with datatype and encoded threshold-width errors.
  `try_into_configuration` provides the same checked conversion.
- Use `configure_reporting::Response::from_statuses` to retain failures or
  produce a single success.
- Configure Reporting requests require at least one attribute. Use `try_new`
  or `try_from_records` when the input list may be empty.
- Configure Reporting `attributes()` returns records in wire order. Use
  `configurations()` to iterate over records matching the command's nominal
  direction. Serde uses tagged records for all requests. To import flat JSON,
  use `Send::deserialize_compatible`, `Receive::deserialize_compatible`, or
  `DateCode::deserialize_compatible`. These helpers also read tagged JSON and
  can be used as a Serde field's `deserialize_with` function.

Use `DateCode::from_ymd` and `DateCode::date_components` to work with Gregorian date fields.
Use `DateCode::new` and `DateCode::date` to work with Jiff civil dates. Date codes use `YYYYMMDD`
with an optional suffix on the wire and `YYYY-MM-DD` for the date in JSON.
The date parse error supplies invalid calendar fields as its error source.
Scene table transition getters return `core::time::Duration`.
Illuminance conversions use `libm` for logarithms, powers, and rounding.

CI checks bare-metal compilation on `thumbv7em-none-eabi` and runs isolated tests
with and without Serde.
