# apis-saltans-zdp

Zigbee Device Profile (ZDP) command and service definitions.

This crate provides typed request/response models for ZDP services, grouped command enums, command dispatch by cluster ID,
and frame wrappers with sequence numbers.

## Status

This crate is under active development and does not yet implement the full ZDP command space.

## What This Crate Provides

- ZDP frame wrapper:
  - `Frame<T>` (`seq` + typed payload)
- Service command families:
  - `DeviceAndServiceDiscovery`
  - `BindManagement`
  - `NetworkManagement`
  - `Security`
- Unified command enum:
  - `Command` (all currently supported ZDP commands)
- Descriptor and status types:
  - `SimpleDescriptor`, `AppFlags`, `Clusters`
  - `Status`, `Displayable`
- Service metadata trait:
  - `Service` (`NAME` constants)

## Crate Layout

- `services`: concrete ZDP request/response structures and grouped enums
- `frame`: sequence-numbered ZDP frame representation
- `simple_descriptor`: typed simple descriptor model
- `status`: ZDP status code enum and formatting helpers

## Serialization and Parsing

This crate uses `le-stream` for little-endian wire encoding.

Key flow:
1. Parse the frame sequence byte
2. Parse command payload with known cluster ID
3. Obtain typed `Command`

APIs:
- `Frame<T>: ToLeStream`
- `TryFrom<zb_aps::Data<zb_aps::Payload>> for Frame<Command>`
- `Frame<Command>::parse_with_cluster_id(cluster_id, bytes)`
- `Command::cluster_id()`
- `Command: ToLeStream`

Invalid APS endpoints, cluster IDs, and payloads are reported through `ParseFrameError`, which
implements `core::error::Error`. ZDP `Status` values also retain their protocol-defined display names
when used as errors.

## Supported Service Groups

### Device and Service Discovery
Includes:
- `NwkAddrReq`, `IeeeAddrReq`
- `NwkAddrRsp`, `IeeeAddrRsp`
- `NodeDescReq`, `NodeDescRsp`
- `PowerDescReq`, `PowerDescRsp`
- `SimpleDescReq`, `SimpleDescRsp`
- `ActiveEpReq`, `ActiveEpRsp`
- `MatchDescReq`, `MatchDescRsp`
- `DeviceAnnce`
- `ParentAnnce`, `ParentAnnceRsp`
- `SystemServerDiscoveryReq`, `SystemServerDiscoveryRsp`

### Bind Management
Includes:
- `BindReq`, `BindRsp`
- `UnbindReq`, `UnbindRsp`
- `ClearAllBindingsReq`, `ClearAllBindingsRsp`

### Network Management
Includes:
- `MgmtLqiReq`, `MgmtLqiRsp`
- `MgmtRtgReq`, `MgmtRtgRsp`
- `MgmtBindReq`, `MgmtBindRsp`
- `MgmtLeaveReq`, `MgmtLeaveRsp`
- `MgmtPermitJoiningReq`, `MgmtPermitJoiningRsp`
- `MgmtNwkUpdateReq`, `MgmtNwkUpdateNotify`
- `MgmtNwkEnhancedUpdateReq`, `MgmtNwkEnhancedUpdateNotify`
- `MgmtNwkIeeeJoiningListReq`, `MgmtNwkIeeeJoiningListRsp`
- `MgmtNwkUnsolicitedEnhancedUpdateNotify`
- `MgmtNwkBeaconSurveyReq`, `MgmtNwkBeaconSurveyRsp`

### Security
Includes:
- `SecurityStartKeyNegotiationReq`, `SecurityStartKeyNegotiationRsp`
- `SecurityRetrieveAuthenticationTokenReq`, `SecurityRetrieveAuthenticationTokenRsp`
- `SecurityGetAuthenticationLevelReq`, `SecurityGetAuthenticationLevelRsp`
- `SecuritySetConfigurationReq`, `SecuritySetConfigurationRsp`
- `SecurityGetConfigurationReq`, `SecurityGetConfigurationRsp`
- `SecurityStartKeyUpdateReq`, `SecurityStartKeyUpdateRsp`
- `SecurityDecommissionReq`, `SecurityDecommissionRsp`
- `SecurityChallengeReq`, `SecurityChallengeRsp`

## Quick Start

### Build and Serialize a ZDP Request Frame

```rust
use le_stream::ToLeStream;
use zb_zdp::{ActiveEpReq, Command, Frame};

let request = ActiveEpReq::new(0x1234);
let command: Command = request.into();
let frame = Frame::new(0x42, command);

let bytes: Vec<u8> = frame.to_le_stream().collect();
assert!(!bytes.is_empty());
```

### Parse a Frame with Known Cluster ID

```rust
use zb_core::Cluster;
use zb_zdp::{ActiveEpReq, Frame};

let raw = vec![0x42, 0x34, 0x12]; // seq + Active_EP_req payload
let parsed = Frame::parse_with_cluster_id(ActiveEpReq::ID, raw.into_iter());
assert!(parsed.is_ok());
```

## Response Coupling and Typed Constructors

Many request types implement `zb_core::ExpectResponse<zb_zdp::Command>`, allowing request/response relationships to be expressed in type signatures (for example, `ActiveEpReq -> ActiveEpRsp`, `BindReq -> BindRsp`).

Several response payloads use helper types to encode status-dependent invariants. For example, address and management
responses use typed success payloads when the ZDP status is success and preserve raw status codes when the status cannot
be converted into the crate's `Status` enum.

## Simple Descriptor Support

`SimpleDescriptor` models the ZDP Simple Descriptor payload for one endpoint. It stores:
- the raw endpoint ID, with `endpoint()` for fallible conversion to `Endpoint`
- the raw profile ID, with `profile()` for fallible conversion to `Profile`
- the application device ID
- application flags, including version extraction through `version()`
- byte-sized input and output cluster lists

The raw endpoint and profile IDs are preserved so descriptor responses can be transported even when
they contain a reserved endpoint value or a profile unknown to this crate.

## Dependencies

Key dependencies:
- `apis-saltans-core` (cluster IDs, endpoint/profile primitives, shared traits)
- `le-stream`
- `heapless`
- `bitflags`
- `num_enum` (primitive conversions for fieldless integer-representation enums)
- `repr-discriminant` (discriminants for payload-carrying enums)

## Related Workspace Crates

- `apis-saltans-core`: core protocol definitions
- `apis-saltans-aps`: APS layer frame structures
- `apis-saltans-zcl`: ZCL command and cluster models


## no_std and optional allocation

ZDP is always `no_std`. Default features are empty: no allocator is required.
Enable `alloc` to preserve the existing `Vec`, `Box`, and boxed iterator types:

```toml
apis-saltans-zdp = { version = "0.13", features = ["alloc"] }
```

The `alloc` feature enables `zb-aps/alloc` and `le-stream/alloc`, and enables
Serde's allocation support if `serde` is selected. Serde alone does not require
allocation. ZDP no longer depends directly on `bytes`; its APS conversion uses
`zb_aps::Payload`, which remains `Bytes` when APS allocation is enabled.

Cargo combines features requested by all consumers. ZDP only requests APS
allocation through its own `alloc` feature, but another dependency can enable
APS allocation independently. This combination is supported. Coordinator and HW
explicitly enable ZDP allocation to retain their existing behavior.

Without `alloc`, `storage::Tlvs` and `storage::TlvSlice` use a heapless-backed
`RawList`. Unlike a normal heapless vector's `le-stream` codec, this container
encodes TLVs **without a collection length prefix**. Construct it using
`Default`, `push`, or `try_from_iter`; overflow is returned to the caller.
Parsing an oversized or truncated sequence returns `None`, never a partial list.
With `alloc`, those aliases resolve to `Vec<Tlv>` and `Box<[Tlv]>`, respectively.

`storage::Owned<T>` resolves to `Box<T>` with allocation, and directly to `T`
without it. This applies to command variants, serialization iterator variants,
and boxed address-list fields. Box/Vec conversions on `ParentAnnce` remain
available with `alloc`; slice conversion works in both modes.

### Bounded capacities

Configure capacities using build-time environment variables consumed by
`const_env`. The build script tracks changes to these variables.

| Environment variable | Default | Constraint and purpose |
| --- | ---: | --- |
| `ZIGBEE_ZDP_TLV_CAPACITY` | 42 | Positive; TLVs per command |
| `ZIGBEE_ZDP_ADDRESS_CAPACITY` | 255 | At least 255; associated-address storage |
| `ZIGBEE_ZDP_CLUSTER_CAPACITY` | 255 | At least 255; cluster lists returned by `SimpleDescriptor::into_parts()` |

The last two capacities preserve the entire range of the existing byte-sized
lists, so existing infallible constructors and descriptor decomposition stay
infallible. Existing `ByteSizedVec` fields retain their protocol-defined
255-element capacities. No capacity settings apply to allocating builds.

Management binding, LQI, and routing responses expose `table_entries()`, `start_index()`,
`list_count()`, and `list_bytes()`. The wire count refers to complete entries. The allocating
decoder supports up to 255 entries per page. The allocation-free decoder accepts up to 255 bytes
of complete entries and rejects pages that exceed that capacity. The raw-byte payloads accepted
by the response constructors also hold up to 255 bytes in both modes.

```sh
ZIGBEE_ZDP_TLV_CAPACITY=48 cargo build -p apis-saltans-zdp --no-default-features
```

Bounded commands and iterators own their storage inline. The default TLV
capacity covers unfragmented 127-octet IEEE 802.15.4 frames. Increase it for
fragmented commands that contain more supported TLVs. Unified command enums
are sized for their largest variant, and moves and parsing
can require additional stack space, especially in unoptimized builds. Budget
stack memory for the selected capacities; use concrete command types when the
unified enum is unnecessary. Increasing the TLV limit increases these costs.
Management and address responses stream their encoded bytes without allocating
a temporary payload buffer; only a fixed-size protocol header is buffered.

CI checks the `alloc`/`serde` combinations on `thumbv7em-none-eabi`, checks target
dependency features, and exercises small capacities and independent APS
allocation. Host unit tests may use `alloc` to collect expected bytes; that does
not enable the library's `alloc` feature.
