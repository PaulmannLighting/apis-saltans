# apis-saltans-core Architecture

`apis-saltans-core` contains shared Zigbee protocol value types. Higher-level
crates use it for addresses, endpoints, profiles, cluster identifiers, typed ZCL
values, TLVs, node descriptors, and small cross-layer traits.

The crate does not implement APS, ZCL, ZDP, coordinator behavior, or hardware
I/O. It keeps domain values and serialization helpers in one dependency that
protocol crates can share.

```mermaid
flowchart TD
    Addressing["Addressing<br/>FullAddress, ShortId, IeeeAddress, GroupId"]
    Routing["Protocol metadata<br/>Endpoint, Device, Profile, Cluster"]
    Traits["Type metadata traits<br/>ClusterSpecific, Profiled, ExpectResponse, TypeId"]
    Values["Zigbee values<br/>types::Type, units"]
    Tlv["TLVs<br/>types::tlv"]
    Node["Node model<br/>node::Node, descriptor"]
    Protocols["APS / ZCL / ZDP / coordinator / hardware"]

    Addressing --> Protocols
    Routing --> Protocols
    Traits --> Protocols
    Values --> Protocols
    Tlv --> Values
    Node --> Protocols
```

## Public Layout

| Area | Files and modules | Responsibility |
| --- | --- | --- |
| Addressing | `full_address.rs`, `ieee_address.rs`, `short_id.rs`, `group_id.rs` | IEEE addresses, NWK short addresses, complete device addresses, and APS group identifiers. |
| Protocol metadata | `endpoint.rs`, `device.rs`, `profile.rs`, `cluster.rs`, `direction.rs` | Endpoint, application device, profile, cluster, and command-direction domain values. |
| Traits | `traits.rs`, `cluster.rs`, `profile.rs` | Cross-crate metadata traits such as `ExpectResponse`, `ClusterSpecific`, `Profiled`, and `TypeId`. |
| Typed values | `types.rs`, `types/*` | Zigbee primitive, discrete, analog, composite, and tagged value representations. |
| TLVs | `types/tlv.rs`, `types/tlv/*` | Local, global, and encapsulated TLV representations. |
| Nodes | `node.rs`, `node/descriptor.rs`, `node/descriptor/*` | Node descriptors and descriptor bitfields. |
| Units | `units.rs`, `units/*` | Protocol unit wrappers such as deciseconds, mireds, and units per second. |

## Addressing Model

`IeeeAddress` and `Eui64` represent 64-bit device identifiers. `ShortId`
separates the coordinator address, allocated device short addresses, and Zigbee
broadcast short-address values. `GroupId` accepts only non-zero values in the
valid APS group range.

`FullAddress` combines an IEEE address with a short ID for code paths that
track both identifiers together.

```mermaid
flowchart LR
    ShortId["ShortId"]
    Coordinator["Coordinator"]
    Device["short_id::Device"]
    Broadcast["short_id::Broadcast"]
    FullAddress["FullAddress<br/>IeeeAddress + short id"]

    Coordinator --> ShortId
    Device --> ShortId
    Broadcast --> ShortId
    IeeeAddress --> FullAddress
    ShortId --> FullAddress
```

## Routing Metadata

`Endpoint` models the ZDO data endpoint, application endpoints in `0x01..=0xF0`, and the endpoint
broadcast value. The `endpoint` module exposes `Application` for the application subrange and
`Reserved` for rejected raw IDs in `0xF1..=0xFE`.

APS service destinations belong to `apis-saltans-aps::apsde`, where separate
request, confirmation, and indication types encode the fields legal for each
primitive. Core supplies the address, endpoint, and group values embedded by
those APSDE types.

`Endpoint` parses the `Data` and `Broadcast` variant names as well as decimal and `0x`-prefixed
numeric IDs, while `Application` accepts the two numeric forms and enforces the application range.
Converting a reserved raw endpoint returns its lossless `Reserved` value instead of treating it as
an application endpoint.

The root-level `Device` enum represents known Zigbee application device identifiers. It is distinct
from the validated network address in `short_id::Device`. Application device identifiers support numeric access through `as_u16`,
stable text formatting, and parsing from canonical names or numeric identifiers.

`Profile` is the Zigbee profile identifier enum. It supports numeric access through `as_u16`,
stable text formatting, and parsing from canonical names or numeric identifiers. Its
`broadcast_endpoint` method returns the endpoint value used for profile-level broadcasts. `Cluster`
is the enum of well-known cluster identifiers defined in this crate and supports the same canonical
name, decimal identifier, and `0x`-prefixed hexadecimal parsing forms as `Profile`, while
`ClusterSpecific<T = u16>` lets downstream command and attribute types expose
their own cluster ID as metadata. The known identifiers include the OTA Upgrade cluster at `0x0019`
and Keep-Alive cluster at `0x0025`; coordinator routing can distinguish Keep-Alive traffic from
ordinary ZCL payloads.

`Profiled` is separate from `ClusterSpecific` so a type can expose its profile
without making profile metadata part of the cluster trait.

## Typed Values And TLVs

`types::Type` is the tagged Zigbee value enum. It wraps null values, discrete
byte blocks, bitmaps, booleans, dates, times, integers, floating-point bit patterns,
strings, collections, and identifiers used by ZCL and ZDP payloads.

Each payload type implements `TypeId` to expose the tag as an `ID` constant.
When two variants share an underlying representation but have different tags,
transparent newtypes keep their type-level IDs unambiguous without changing the
serialized bytes.

TLV support is under `types::tlv`. `Tlv<L, G>` distinguishes local and global
tag ranges, while the concrete local and global enums provide typed payloads
for known tags. TLV length fields follow the Zigbee convention where the stored
length is `payload_len - 1`.

Serialization uses `le-stream` traits. Implementations return iterators for
encoding and parse from byte iterators for decoding.

## Error Model

Public parsing and conversion errors derive `thiserror::Error`. Variant messages live beside their
domain variants through `#[error(...)]`; retained lower-level failures use `#[from]` so conversion
and source chaining stay consistent. Unit parse errors carry no rejected input and therefore expose
only their domain-specific display message.

## Primitive Enum Conversions

Fieldless enums with an integer `#[repr]` derive `num_enum::IntoPrimitive` and
`num_enum::TryFromPrimitive`. Where the public API historically returned the rejected primitive,
the derive is configured to preserve that error type. Payload-carrying repr enums instead use
`repr-discriminant` and explicit parsing because `num_enum` primitive derives require unit variants.

Fieldless identifier enums with text representations derive `strum::Display` and
`strum::EnumString`. Variant attributes preserve their decorated display strings and canonical
name, decimal, and hexadecimal parse aliases. Payload-carrying enums retain explicit formatting or
parsing where reconstructing the payload requires value-specific logic.

## Dependency Boundaries

The core crate is intentionally below all protocol and runtime crates:

- It may define generic domain values and serialization behavior.
- It must not depend on APS, ZCL, ZDP, coordinator, or hardware crates.
- Higher-level crates attach behavior to these values through their own command,
  frame, and dispatch types.

`ExpectResponse<T>` associates a request with its complete response type. ZCL-specific response
alternatives live in ZCL's `MaybeDefault<T>` enum; core contains no Default Response policy.
ZDP continues to associate each request with its concrete response type.

## Composite values

`String<CAPACITY>` delegates storage and capacity conversion to `OctStr<CAPACITY>`.
`try_resize_capacity` preserves the contents or returns the original value when it
cannot fit. A missing value and a present empty value retain distinct encodings.
The wire decoder rejects oversize payloads.

Long strings use a 16-bit length field. Arrays, structures, sets, and bags keep a
validated byte buffer instead of embedding recursive `Type` values. The decoder
uses element tags, counts, and lengths to locate the end of each value and caps
nesting at 15. An optional Core `alloc` feature uses a vector for these buffers.
The allocation-free build uses `ZCL_VALUE_CAPACITY` bytes per value.

## Shared networking failures

`network_error.rs` defines the root-exported `NetworkError` and `AcknowledgementLayer` value
types. Their semantics span protocol layers, so core owns them rather than APSDE or hardware.
The types remain compatible with `no_std` and contain no backend error sources or actor state.
APSDE uses them in `ConfirmStatus::Failure`; hardware re-exports them and adds error sources
through its own error wrappers.

```mermaid
flowchart LR
    Core[Core networking error types] --> APS[APS confirmations]
    Core --> Hardware[Hardware errors and re-exports]
    APS --> Hardware
```

## Calendar values

Core uses Jiff to validate Gregorian dates and check weekday consistency for attribute values.
The Date and Time of Day codecs allow independent unspecified fields. Reporting thresholds retain
their raw fields because they encode changes. UTC Time stores whole seconds since the Zigbee epoch,
with all bits set reserved as the non-value. Serde encodes the Zigbee fields directly.

```mermaid
flowchart LR
    Zigbee[Zigbee bytes] <--> Values[Date, TimeOfDay, UtcTime]
    Serde[Serde fields] <--> Values
    Values <--> Jiff[Jiff date validation and time conversions]
```

## No-std and allocation boundary

Core disables Jiff, Serde, and its direct macaddr dependency's defaults, and does not enable
`le-stream/alloc`. `IeeeAddress` derives its byte-stream traits through `le-stream/macaddr`.
Since `le-stream` 10.2.1, that integration also disables macaddr's defaults, allowing core to
build on bare-metal targets without `std` or `alloc`.

ZCL and ZDP explicitly enable `le-stream/alloc` for their own heap-backed command payloads.
CI tests Core in isolation on a bare-metal target with and without Serde.
A dependency-feature check rejects `std` and `alloc` on target dependencies while excluding
host procedural macros. Test-only formatting and collections can use the host allocator.
