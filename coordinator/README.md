# apis-saltans-coordinator

High-level Zigbee coordinator API built on top of [`apis-saltans-hw`](../hw).

This crate starts the coordinator-side transport actors and exposes small traits for Zigbee
operations. It no longer owns device discovery state or binding policy. Applications receive
network events, decide what discovery and binding work they need, and call the provided traits to
perform the individual ZDP/ZCL operations.

For the internal actor graph and message routing details, see [ARCHITECTURE.md](./ARCHITECTURE.md).

## What You Get

Public API exports:

- coordinator handle:
  - `Coordinator`
- low-level transport traits:
  - `Zcl`
  - `Zdp`
- OTA server API:
  - `Ota`
  - `ParseImage`
  - `OtaBaseHeaderBytes`
  - `OtaFieldControl`
  - `OtaHeader`
  - `OtaHeaderString`
  - `OtaImage`
  - `OtaMessage`
  - `OtaUpdateError`
  - `OtaUpdateResult`
- deferred response futures:
  - `CommunicationResponse<T, U>`
  - `ZclResponse<T>`
  - `ZdpResponse<T>`
- composed ZDP traits:
  - `Node`
  - `Endpoints`
  - `Binding`
  - `Leaving`
- cluster traits:
  - `OnOff`
  - `ColorControl`
  - `Level`
  - `Groups`
  - `Scenes`
  - `Attributes`
- joining control:
  - `Joining`
- hardware/NCP helper traits:
  - `AddressTranslation`
  - `LocalNode`
  - `Routing`
  - `Scanning`
- attribute helper aliases:
  - `ReadAttributeResult<T>`
  - `WriteAttributeResult`
- scan result types:
  - `Channel`
  - `ChannelMask`
  - `ScanDuration`
  - `FoundNetwork`
  - `NetworkDescriptor`
  - `ScannedChannel`
- event types:
  - `Event`
  - `Network`
  - `NetworkError`
  - `Device`
- error type:
  - `Error`

Unicast commands without a protocol response await acknowledged APS completion directly. Every
transmission waits for hardware-backend acceptance; group, broadcast, and other unacknowledged
transmissions complete at that point. Hardware driver implementations use the separate
`apis-saltans-hw` `driver` feature.

## Coordinator Lifecycle

`Coordinator::start(...)` is synchronous and starts six internal tasks:

- the APS transceiver
- the ZCL transceiver
- the ZDP transceiver
- the OTA API inbox forwarder
- the OTA Upgrade server
- the hardware-event mux

It takes:

- an `NcpHandle` for a running hardware driver actor
- the coordinator's Zigbee node descriptor
- a receiver for translated hardware `zb_hw::Event` values
- a sender for outbound coordinator `Event` values

Application-event delivery is non-blocking. When that sender's channel is full or closed, the
coordinator drops the new event and logs the condition so application backpressure cannot stall
hardware-event routing or the protocol actors. Applications should drain the event channel
promptly and treat it as a lossy notification stream rather than durable state.

Closing the hardware-event receiver is a fatal coordinator boundary. The mux notifies every
protocol actor concurrently through its inbox and then stops. A full or stalled actor inbox
therefore cannot delay terminal notification of the other actors. Pending APS, ZCL, and ZDP
operations fail with `zb_hw::Error::ActorUnavailable`, active OTA updates fail with
`OtaUpdateError::HardwareEventStreamClosed`, and the application event stream receives
`Event::Network(Network::Error(NetworkError::HardwareEventStreamClosed))`. Because application
events are lossy, applications should also treat operation failures as evidence that the
coordinator and NCP must be restarted together. See [Restart and recovery](#restart-and-recovery).

By default, the OTA server runs at most `ZIGBEE_COORDINATOR_MPSC_CHANNEL_SIZE` concurrent
destination transfer tasks. Use `Coordinator::start_with_ota_update_task_limit(...)` to select a
different limit. Each task lasts for the complete OTA exchange and owns its transmission
operations. Replacing the update for a destination reuses its task. A new destination is rejected
through its completion future if no task slot is available. Dropping an accepted update future
cancels its task and releases the slot.

The NCP driver must implement `zb_hw::Driver::get_endpoints()` and return a complete
`zb_zdp::SimpleDescriptor` for every local application endpoint. The coordinator retrieves these
descriptors for local-node queries and ZDP match handling; endpoint descriptors are no longer
passed to `Coordinator::start(...)`. ZCL does not use the descriptors to select an endpoint.
Applications select the local source endpoint explicitly for every ZCL operation.
The OTA server also uses `Driver::short_id_to_ieee_address()` to validate every request against the
full device identity supplied when its update was scheduled.

```rust,no_run
use apis_saltans_coordinator::{Coordinator, Event};
use tokio::sync::mpsc::{Receiver, Sender};
use zb_core::node::Descriptor;
use zb_hw::NcpHandle;

fn init(
    ncp: NcpHandle,
    descriptor: Descriptor,
    hw_events: Receiver<zb_hw::Event>,
    app_events: Sender<Event>,
) -> Result<Coordinator, zb_hw::Error> {
    Coordinator::start(ncp, descriptor, hw_events, app_events)
}
```

When a remote device sends `MatchDescReq`, the ZDP transceiver asks the NCP for its current endpoint
descriptors and builds `MatchDescRsp` from matching descriptors. If the NCP cannot provide them, the
request cannot be answered. Received APSDE metadata preserves whether the NWK destination was
broadcast. An empty broadcast match therefore remains silent, while a non-empty match is returned
as a unicast response to the originator. Broadcast `MgmtPermitJoiningReq` commands likewise produce
no response. Unicast `MgmtPermitJoiningReq` commands receive `InvalidRequestType`; remote requests
never inspect or change the joining state.

The coordinator also serves local Active Endpoint and Simple Descriptor discovery from those NCP
descriptors. For delegated Network Address and IEEE Address requests, it uses an NCP snapshot of
associated End Devices and sizes extended response pages to the APS payload budget. If the host
cannot construct the selected reply, it offers the request back to firmware. The coordinator
responds to matching System Server Discovery requests from the server mask in its node descriptor.
Power Descriptor discovery returns `NO_DESCRIPTOR` because coordinator startup does not configure
a power descriptor.
Locally generated ZDP responses retain their deferred APS completion; backend rejection and
acknowledgement failure are reported by the ZDP actor instead of being discarded after queuing.

The crate does not persist a device table. Store the `FullAddress` values received in
`Event::Device` if your application needs a device registry. The `AddressTranslation` trait can ask
the NCP to resolve addresses, but persistence and cache policy remain application-owned.

## OTA Upgrade Server

The coordinator owns an OTA Upgrade (`0x0019`) server. Open a complete Zigbee OTA file as a
seekable reader, parse it into an `OtaImage`, select the device endpoint, and call `Ota::update`.
OTA traffic uses the Zigbee Home Automation profile. The image parser validates the identifier,
version, null-terminated ASCII header string, declared header and file sizes, optional destination,
and hardware-version range before the image can be scheduled.

`OtaImage` keeps its parsed `OtaHeader` in memory and retains the supplied
`AsyncRead + AsyncSeek + Unpin + Send + 'static` source for payload reads; it does not copy the payload into an image
buffer. Seeking is required because clients can request blocks out of order or retry an earlier
file offset. When the image is scheduled, a dedicated transfer task takes ownership of the reader.
Lightweight transfer handles send range requests to that task, which serializes access to the file
cursor without a shared mutex.

`ParseImage` is implemented for `tokio::fs::File` and compatible `std::io::Cursor` types.
Its asynchronous `parse(self)` method composes default methods
for seeking to the image start, reading the fixed and optional header sections, determining the
source length, and positioning the retained source at the payload. Implementations for other
reader types can override any of these stages while retaining the default parser workflow.

```rust,no_run
use apis_saltans_coordinator::{Coordinator, Ota, ParseImage};
use tokio::fs::File;
use std::path::Path;
use zb_aps::apsde::IndividualEndpoint;
use zb_core::{Application, Endpoint, FullAddress};

async fn offer_update(
    coordinator: &Coordinator,
    target: FullAddress,
    target_endpoint: IndividualEndpoint,
    ota_path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let image = File::open(ota_path).await?.parse().await?;
    let source_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid local endpoint"),
    ))
    .expect("application endpoints are individual");
    coordinator
        .update(target, target_endpoint, source_endpoint, image)
        .await?;
    Ok(())
}
```

Scheduling sends a unicast Image Notify automatically. Incoming Query Next Image, Query Specific
File, Image Block, Image Page, and Upgrade End requests are then consumed by the server rather than
published as general `Event::Zcl` values. The server selects the scheduled image, validates device
and file metadata, streams blocks (including paced page responses), preserves or advances ZCL
transaction numbers as required, and emits the appropriate command or default response. Scheduling
another image for the same device endpoint replaces its current offer.

The client must first send a Query Next Image from the scheduled endpoint to the selected local
endpoint. Its manufacturer and image type must match, and its running file version must be
strictly lower than the offered version. If the image header specifies a hardware range, the
client must report a revision within that inclusive range. Query Specific File identifies a
destination-specific binary and requires prior acceptance through Query Next Image. Block, page,
and successful Upgrade End requests also require acceptance. A rejected discovery query clears
acceptance, and a replacement offer requires fresh discovery even for the same binary.

Use `image.with_query_policy(|query| ...)` before calling `update` or `update_with_timeouts` to
apply additional restrictions. The synchronous callback receives the client's
`QueryNextImageRequest`. Use `query.image()` and `query.hardware_version()` with current
application state, such as a verified catalog entry for the scheduled device. Keep catalog
verification in the application and make the callback quick enough to run for every firmware
packet. The coordinator checks the policy after reading each block. The hardware actor checks
it again just before admitting the frame to the driver, including each packet in a paced page
and the successful Upgrade End reply. If the offer loses authorization at admission,
the update returns `OtaUpdateError::AuthorizationRevoked`.

The returned update future is also its cancellation handle. Dropping it cancels the offer;
import `CancellableOtaUpdate` and call `cancel()` when explicit cancellation reads more clearly.
`Ota::update` uses discovery and block-inactivity deadlines of 15 minutes and a total-transfer
deadline of 24 hours. `Ota::update_with_timeouts` accepts an `OtaUpdateTimeouts` value when an
application needs different limits. An accepted Query Next Image ends
the discovery phase, and every subsequent valid transfer request resets the inactivity deadline.
The total deadline never resets.

Every update is scheduled with a `FullAddress`, pinning the client's IEEE identity to its current
NWK short address. Before routing an inbound request to that transfer, the OTA server resolves the
request's short address through the NCP and requires it to match the pinned IEEE address. Optional
request-node addresses and an image's `upgrade_file_destination` are checked against the same
identity. A different device that later acquires the short address therefore cannot inherit the
offer.

The OTA subsystem receives those requests through an internal ZCL subscription filtered by a typed
cluster variant, command scope, and direction. ZCL has no OTA-specific routing logic or OTA actor
handle. Its subscription handle is weak, so the subscription does not create an actor-lifetime
cycle. The OTA server creates and registers this subscription on demand when it admits the first
device update. It queues registration before spawning the destination transfer that sends Image
Notify. A lightweight task forwards subscribed frames through a weak sender into the server's
private event inbox. Concurrent destination updates reuse the subscription. After the final
destination transfer finishes, the server stops the forwarding task and explicitly unregisters the
subscription from ZCL; a later update registers a new one. Public OTA API messages and destination
transfer completions are forwarded into that same inbox, so the server awaits one receiver.
Coordinator startup therefore does not wire OTA frame routing itself, and the weak forwarders
cannot keep the server alive after external OTA handles are dropped.

ZCL delivers subscription frames without awaiting channel capacity. If a subscription channel is
full, the current frame continues through application-event routing. Response correlation checks
the local endpoint, expected response direction, scope, and command ID before subscription delivery, so a correlated response cannot be
consumed by a subscription while unrelated client requests continue to reach it. Closed
subscription channels are removed automatically. Each subscription message retains the complete
normalized `DataIndication`, so OTA validation and routing use the original APSDE source,
destination, profile, cluster, security, and link-quality metadata without reconstructing an APS
header.

`Ota::update` remains pending for the complete exchange. It returns success after the client sends
a successful Upgrade End Request. Client rejection, image-read failures, terminal transmission
failures, replacement by a newer update, lifecycle deadline expiration, and exhaustion of the
configured concurrent update-task limit return an `OtaUpdateError`; stopping the OTA actor before
completion returns the coordinator's receive error.

The server routes commands to one long-lived task per destination and tracks only those destination
tasks. Each destination task owns its transmission operations and any paced page-transfer
operation. ZCL reply frames copy the request's transaction sequence number; consecutive Image Page
responses advance it for each block.

Normal OTA commands and replies request `TxOptions::ACKNOWLEDGED_TRANSMISSION`, so their send
operations wait for the APS result. Block responses generated by Image Page Request use empty
transmission options as required by ZCL. Those unacknowledged responses complete after the hardware
backend accepts them, allowing the page-transfer task to apply the requested response spacing
before sending the next block.

## Trait-Based API

The API is intentionally trait-based. Import the traits you use so extension methods are available
on `Coordinator`.

```rust,no_run
use apis_saltans_coordinator::{
    AddressTranslation, Attributes, Binding, ColorControl, Coordinator, Endpoints, Joining, Leaving,
    Level, LocalNode, Node, OnOff, Routing, Scanning, Zcl, Zdp,
};
```

The `Coordinator` implements `Ota`, `Zcl`, `Zdp`, `Joining`, `AddressTranslation`, `LocalNode`,
`Routing`, and `Scanning` directly. Discovery, binding, cluster, and attribute traits are blanket
implementations over the raw ZCL/ZDP traits, so they are available on the coordinator without a
separate manager object.

## Transmission and Protocol Responses

`Zcl::transmit(...)` and the response-free command helpers await the acknowledged APS result
directly. The helpers explicitly disable ZCL Default Responses:

```rust,ignore
api.on(destination, source_endpoint).await?;
```

Use `Zcl::communicate_default(...)` when a unicast command should be accepted only after a
successful ZCL Default Response:

```rust,ignore
api.communicate_default(request).await?;
```

Communication remains split at the protocol boundary:

```rust,ignore
let response = api.communicate::<Response>(request).await?;
let typed_response = response.await?;
```

The communication method queues the command and returns `ZclResponse<T>` or `ZdpResponse<T>`
without making the protocol actor wait for an APS acknowledgement. Awaiting that response future
first completes the deferred APS transmission and then receives and converts the correlated
protocol response. `CommunicationResponse<Raw, T>` is the generic future behind both aliases.

The coordinator creates a deferred APS response for every transmission. It completes on hardware
rejection or acceptance unless the request's `TxOptions` contain `ACKNOWLEDGED_TRANSMISSION` and
its destination is a unicast device. Such a unicast remains pending for its APS result. Group and
broadcast transmissions never request APS acknowledgements, regardless of that option.
Acknowledged results arrive as hardware
`Event::Apsde(ApsdeEvent::DataConfirm { counter, confirmation })` values and are correlated by the
eight-bit APS counter supplied to the hardware. A successful confirmation resolves the deferred
result; an unsuccessful APS or propagated NWK status becomes
`TransmissionError::Confirmation`. An acknowledged transmission times out after
`CoordinatorConfig::aps_confirmation_timeout` (30 seconds by default) if its confirmation does not
arrive. A network-down event fails pending transmissions with
`TransmissionError::Network(NetworkError::NetworkDown)`. Dropping a deferred APS result removes
the caller's pending confirmation without recalling work already accepted by the hardware. If
backend acceptance is still in flight, the actor retains the counter reservation until the backend
result establishes whether the counter can be released or must be quarantined.

The APS actor allocates counters from the complete 256-value Zigbee counter space. A confirmation
timeout fails only the affected transmission with `TransmissionError::Timeout`. The coordinator
continues using available counters. Timeout, cancellation, and network loss quarantine a counter
until the corresponding late hardware confirmation arrives. The actor consumes that confirmation
and makes the counter available again. The quarantine has no time limit because hardware can
report a confirmation after the deadline. If all counters are pending or quarantined, new
transmissions return `Error::ApsCounterExhausted` while the actor continues handling confirmations.

ZCL accepts a complete `DataRequest<zb_zcl::UnsequencedFrame<Bytes>>` from its caller. The ZCL actor
consumes the unsequenced frame with its assigned transaction sequence and serializes the resulting
regular frame without changing any APS request field. ZDP constructs a complete
`DataRequest<Bytes>` with the fixed ZDO data endpoint. The APS actor owns the wrapping APS counter
allocator and submits the request plus that counter to the hardware actor.
`Aps::transmit` returns a deferred result after actor handoff, which the protocol actors forward
rather than awaiting in their command loops.

ZCL and ZDP share the same collision-safe policy within their respective actors. A communicating
request receives a transaction sequence only if its complete correlation identity is neither
pending nor quarantined. A successful correlated response releases that identity immediately.
Response-free ZCL transmissions skip unavailable identities but do not retain the selected
sequence, so they can wrap without exhausting the transaction space. Cancelling or timing out a
tracked response quarantines the identity for at most a further 30 seconds; a matching late frame
or network-down event releases it sooner. Exhaustion within one correlation domain returns
`Error::TransactionSequenceExhausted` instead of replacing an older pending or quarantined
correlation.

Cancellation, response-timeout, and quarantine-timeout messages carry a coordinator-private
allocation generation. The generation never appears in a Zigbee frame; it only prevents an old
lifecycle message from removing a newer transaction after successful sequence reuse.

Each APS, ZCL, and ZDP actor consumes one bounded message inbox. Confirmation, cancellation,
response and quarantine timeout, network lifecycle, backend submission completion, and ordinary
request messages all use that inbox. APS backend submissions run in spawned operations, so waiting
for NCP acceptance cannot prevent the APS actor from draining confirmations or lifecycle messages.
ZDP endpoint and address queries, locally generated replies, and outgoing APS handoffs likewise run
in bounded background operations whose completions return through the ZDP inbox. Network-down and
hardware-unavailable messages abort active request-serving operations. The ZDP actor owns every
unfinished outgoing handoff and, on network-down, quarantines its potentially exposed transaction
identity before the remaining response epoch is reset. A late response from that handoff therefore
cannot collide with a new request that would otherwise reuse the same on-wire sequence.
Timeout tasks retain only a weak sender and enqueue a timeout message after the configured
duration; the actors do not use auxiliary receivers.

`Error` implements `std::error::Error`. Hardware, one-shot receive, and timeout variants retain and
expose their source errors and can be constructed through `From`; the send variant intentionally
discards the failed channel payload.

All convenience methods, including `Groups::list(...)` and `Attributes::configure_reporting(...)`,
complete transmission and receive the response in one await. Raw ZCL/ZDP communication retains
separate submission and response awaits for callers that need that control.

## Events

The application supplies the event channel when starting the coordinator. Events are pushed to that
channel directly; there is no subscription API or internal network-manager fan-out.

```rust,no_run
use apis_saltans_coordinator::{Device, Event, Network};

async fn receive_events(mut events: tokio::sync::mpsc::Receiver<Event>) {
    while let Some(event) = events.recv().await {
        match event {
            Event::Network(Network::Up) => println!("network up"),
            Event::Network(Network::Down) => println!("network down"),
            Event::Network(Network::Opened) => println!("network opened"),
            Event::Network(Network::Closed) => println!("network closed"),
            Event::Network(Network::Error(error)) => println!("network error: {error:?}"),
            Event::Device(Device::Joined(address)) => println!("joined: {address}"),
            Event::Device(Device::Rejoined { address, secured }) => {
                println!("rejoined: {address}, secured={secured}");
            }
            Event::Device(Device::Left(address)) => println!("left: {address}"),
            Event::Device(Device::Announced(address)) => println!("announced: {address}"),
            Event::Device(Device::KeepAlive(keep_alive)) => {
                println!(
                    "keep-alive from {}:{}",
                    keep_alive.device(),
                    keep_alive.endpoint().get()
                );
            }
            Event::Zcl { indication } => {
                println!(
                    "unsolicited ZCL from {:?}: {:?}",
                    indication.metadata().source(),
                    indication.asdu()
                );
            }
        }
    }
}
```

`Event::Zcl` is emitted only for inbound frames that do not match an outstanding request.
Request/response traffic is consumed by the relevant `communicate(...)` call. The event contains
the normalized `ReceivedIndication<zb_zcl::Frame<zb_zcl::Cluster>>` so applications retain the
received source and destination, profile and cluster identifiers, status, security information,
and link quality alongside the parsed ZCL frame. Read the host monotonic timestamp as
`*indication.metadata().rx_time()` to compare when the frame entered the coordinator with a
local deadline. This timestamp measures coordinator ingress after dequeueing the hardware
indication. It excludes parsing, protocol routing, and application delivery time.

An APS packet with cluster ID `0x0025` (`Cluster::KeepAlive`) under a supported application profile
is handled before ZCL payload decoding and produces `Device::KeepAlive`. The contained
`KeepAlive` value identifies the sender by its NWK short address and individual APS source
endpoint. Packets whose source is not an allocated device short address or whose source endpoint is
reserved are logged and dropped instead of producing an event.

The mux forwards parsed ZCL and ZDP frames to their protocol actors inside
`ReceivedIndication<Frame<_>>`. It retains APS addressing, status, security mode, key index,
profile, cluster, and link quality, stores its ingress `Instant` as `rx_time`, and normalizes the
backend device-key-pair handle to `()`. Parsing reads the profile, cluster, source endpoint, and destination
endpoint directly from the indication metadata; the coordinator does not construct a synthetic
received APS frame header. For ZDP frames, it also retains the hardware event's
`zdo_response_required` value. The ZDP actor serves an incoming request only when this flag assigns
response generation to the application; the NCP remains responsible otherwise. ZDP delivery is
non-blocking: when the bounded ZDP inbox is full, the mux logs and drops that frame so congestion
cannot delay a later APS confirmation. A dropped correlated response is reported to its caller by
the existing protocol-response timeout.

## Joining Control

`Joining` opens the network for joins through the hardware stack.

```rust,no_run
use std::time::Duration;
use apis_saltans_coordinator::Joining;

async fn allow_joins(api: &impl Joining) -> Result<Duration, apis_saltans_coordinator::Error> {
    api.allow_joining(Duration::from_secs(60)).await
}
```

The return value is the effective duration accepted by the hardware. This local API is the only
way the coordinator permits joining; remote ZDP permit-joining requests cannot open or close it.

## Hardware Helpers

These traits expose NCP operations that are useful when building application-owned coordinator
services.

### Local Node

```rust,no_run
use apis_saltans_coordinator::LocalNode;
use zb_core::IeeeAddress;

async fn local_info(api: &impl LocalNode) -> Result<(u16, IeeeAddress), apis_saltans_coordinator::Error> {
    let pan_id = api.get_pan_id().await?;
    let ieee = api.get_ieee_address().await?;
    Ok((pan_id, ieee))
}
```

`LocalNode::get_endpoints()` returns the same boxed slice of `SimpleDescriptor` values supplied by
the NCP. This makes the hardware's endpoint configuration available without maintaining a second
coordinator-owned copy.

### Address Translation

```rust,no_run
use apis_saltans_coordinator::AddressTranslation;
use zb_core::short_id::Device;
use zb_core::IeeeAddress;

async fn refresh_short_id(
    api: &impl AddressTranslation,
    ieee: IeeeAddress,
) -> Result<Device, apis_saltans_coordinator::Error> {
    api.ieee_address_to_short_id(ieee).await
}
```

Use this to consult the NCP's address table. Applications should still decide whether and how to
cache the result.

### Scanning

```rust,no_run
use apis_saltans_coordinator::{ChannelMask, FoundNetwork, ScanDuration, Scanning};

async fn scan(api: &impl Scanning) -> Result<Vec<FoundNetwork>, apis_saltans_coordinator::Error> {
    const DEFAULT_DURATION: ScanDuration =
        ScanDuration::new(5).expect("valid scan duration");

    api.scan_networks(ChannelMask::ALL, DEFAULT_DURATION).await
}
```

`scan_networks(...)` returns discovered networks. `scan_channels(...)` returns channel scan
observations. Typed channel masks and scan durations reject unsupported channel bits and the
reserved scan-duration exponent.

### Routing

```rust,no_run
use apis_saltans_coordinator::Routing;

async fn request_routes(api: &impl Routing) -> Result<(), apis_saltans_coordinator::Error> {
    const DEFAULT_RADIUS: u8 = 30;

    api.route_request(DEFAULT_RADIUS).await
}
```

## Discovery Building Blocks

Discovery is application-owned. The coordinator provides reusable operations for the standard ZDP
steps, and your application chooses when to run them, how to retry them, and what state to persist.

### Node Descriptor

```rust,no_run
use apis_saltans_coordinator::Node;
use zb_core::short_id::Device;

async fn read_node_descriptor(
    api: &impl Node,
    short_id: Device,
) -> Result<zb_core::node::Descriptor, apis_saltans_coordinator::Error> {
    api.descriptor(short_id, None).await
}
```

### Active Endpoints and Simple Descriptors

```rust,no_run
use apis_saltans_coordinator::Endpoints;
use std::collections::BTreeMap;
use zb_core::Endpoint;
use zb_core::short_id::Device;
use zb_zdp::SimpleDescriptor;

async fn read_endpoint_descriptors(
    api: &impl Endpoints,
    short_id: Device,
) -> Result<BTreeMap<Endpoint, Result<Option<SimpleDescriptor>, apis_saltans_coordinator::Error>>, apis_saltans_coordinator::Error> {
    api.descriptors(short_id).await
}
```

`descriptor(...)` returns `Ok(None)` when the response is successful but contains no descriptor.
Non-success ZDP statuses are returned as `Error::Zdp(...)`.

`descriptors(...)` first calls `endpoints(...)`. If active endpoint discovery fails, the outer
`Result` is `Err(...)`. If endpoint discovery succeeds, the returned map contains one descriptor
result per endpoint, so callers can keep partial results from endpoints that succeeded.

### Leaving

Use `Leaving::leave(...)` to ask a device to leave the network. The helper sends a `MgmtLeaveReq`
directly to the device's NWK short address with a null IEEE device-address payload and waits for a
successful `MgmtLeaveRsp`. Pass `None` for empty leave flags or `Some(LeaveReqFlags)` to request
rejoining, child removal, or both.

```rust,no_run
use apis_saltans_coordinator::Leaving;
use zb_core::short_id::Device;

async fn remove_device(
    api: &impl Leaving,
    device: Device,
) -> Result<(), apis_saltans_coordinator::Error> {
    api.leave(device, None).await
}
```

### Binding

`Binding` sends ZDP `BindReq` commands. The crate does not decide which clusters should be bound or
when a device is fully integrated.

```rust,no_run
use apis_saltans_coordinator::Binding;
use zb_core::{Cluster, Endpoint, FullAddress};
use zb_zdp::Destination;

async fn bind_cluster(
    api: &impl Binding,
    address: FullAddress,
    source_endpoint: Endpoint,
    cluster: Cluster,
    destination: Destination,
) -> Result<(), apis_saltans_coordinator::Error> {
    api.bind(address, source_endpoint, cluster, destination).await
}
```

Use `bind_all_to_self(...)` when remote endpoint output clusters should be bound to matching local
coordinator endpoints. The helper reads the coordinator IEEE address and local simple descriptors
through `LocalNode`, intersects each descriptor's input clusters with each remote endpoint's output
clusters, and sends bind requests for matching clusters only. Each request targets the endpoint ID
declared by that descriptor; descriptor list position has no effect.

```rust,no_run
use std::collections::{BTreeMap, BTreeSet};

use apis_saltans_coordinator::Binding;
use zb_core::{Cluster, Endpoint, FullAddress};

async fn bind_matching_clusters_to_coordinator(
    api: &(impl Binding + apis_saltans_coordinator::LocalNode),
    address: FullAddress,
    source_endpoint_clusters: BTreeMap<Endpoint, BTreeSet<Cluster>>,
) -> Result<Vec<apis_saltans_coordinator::BindingResult>, apis_saltans_coordinator::Error> {
    api.bind_all_to_self(address, source_endpoint_clusters).await
}
```

The outer `Result` reports local coordinator lookup failures. Both binding batch methods return
`Vec<BindingResult>` with a source endpoint, cluster, destination, and result for every attempt.
Failures remain visible even if another cluster or local destination succeeds later.

Use `bind_all(...)` when you already know the exact ZDP binding destination and want to bind an
endpoint-to-clusters map to that destination.

## ZCL Cluster Helpers

Cluster helper traits build standard ZCL commands and send them through the `Zcl` transport.
Commands that do not expect an application-level response use `transmit(...)`.

### On/Off

```rust,no_run
use apis_saltans_coordinator::OnOff;
use zb_aps::apsde::{IndividualEndpoint, NetworkAddress, NetworkDestination};
use zb_core::{Application, Endpoint};

async fn switch_on(api: &impl OnOff) -> Result<(), apis_saltans_coordinator::Error> {
    let remote_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid remote endpoint"),
    ))
    .expect("application endpoints are individual");
    let destination = NetworkDestination::new(
        NetworkAddress::new(0x1234).expect("valid NWK address"),
        remote_endpoint,
    )
    .into();
    let source_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid local endpoint"),
    ))
    .expect("application endpoints are individual");

    api.on(destination, source_endpoint).await
}
```

The `OnOff` trait provides `on`, `off`, `off_with_effect`, and `toggle`.

### Level

`Level` provides the standard level-control commands:

- `move_to_level`
- `move`
- `step`
- `stop`
- `move_to_level_with_on_off`
- `move_with_on_off`
- `step_with_on_off`
- `stop_with_on_off`
- `move_to_closest_frequency`

### Color Control

```rust,no_run
use apis_saltans_coordinator::ColorControl;
use zb_core::units::{Deciseconds, Mireds};
use zb_aps::apsde::{IndividualEndpoint, NetworkAddress, NetworkDestination};
use zb_core::{Application, Endpoint};
use zb_zcl::Options;

async fn set_color_temperature(
    api: &impl ColorControl,
) -> Result<(), apis_saltans_coordinator::Error> {
    let remote_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid remote endpoint"),
    ))
    .expect("application endpoints are individual");
    let destination = NetworkDestination::new(
        NetworkAddress::new(0x1234).expect("valid NWK address"),
        remote_endpoint,
    )
    .into();
    let source_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid local endpoint"),
    ))
    .expect("application endpoints are individual");

    api.move_to_color_temperature(
        destination,
        source_endpoint,
        Mireds::try_from(250).expect("valid color temperature"),
        Deciseconds::new(10).expect("valid transition time"),
        Options::empty(),
    )
    .await?
    .await
}
```

`ColorControl` provides `move_to_xy` and `move_to_color_temperature`.

## Generic Attribute Access

`Attributes` provides typed ZCL global attribute operations.

The target is an `apsde::NetworkDestination`, which contains the NWK address and individual endpoint.
Build or look this up from your own discovery state before calling the trait.

### Reads

```rust,no_run
use apis_saltans_coordinator::{Attributes, ReadAttributeResult};
use zb_aps::apsde::{IndividualEndpoint, NetworkAddress, NetworkDestination};
use zb_core::{Application, Endpoint};
use zb_zcl::general::basic::readable::Id as BasicReadableId;

async fn read_basic(
    api: &impl Attributes,
    address: NetworkAddress,
) -> Result<Box<[ReadAttributeResult<BasicReadableId>]>, apis_saltans_coordinator::Error> {
    let target_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid target endpoint"),
    ))
    .expect("application endpoints are individual");
    let destination = NetworkDestination::new(address, target_endpoint);
    let source_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid local endpoint"),
    ))
    .expect("application endpoints are individual");

    api.read(
        destination,
        source_endpoint,
        [
            BasicReadableId::ModelIdentifier,
            BasicReadableId::ManufacturerName,
        ],
    )
    .await
}
```

### Writes

`Attributes::write` returns one result per requested attribute in request order. Each failed write
returns `Err(id)` and each successful write returns `Ok(id)`.

```rust,no_run
use apis_saltans_coordinator::Attributes;
use zb_core::types::String;
use zb_aps::apsde::{IndividualEndpoint, NetworkAddress, NetworkDestination};
use zb_core::{Application, Endpoint};
use zb_zcl::general::basic::writable::Attribute as BasicWritable;

async fn write_location(
    api: &impl Attributes,
    address: NetworkAddress,
) -> Result<(), apis_saltans_coordinator::Error> {
    let target_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid target endpoint"),
    ))
    .expect("application endpoints are individual");
    let destination = NetworkDestination::new(address, target_endpoint);
    let source_endpoint = IndividualEndpoint::new(Endpoint::from(
        Application::try_from(1).expect("valid local endpoint"),
    ))
    .expect("application endpoints are individual");
    let location = String::<16>::try_from("Living Room").expect("fits");

    let result = api
        .write(
            destination,
            source_endpoint,
            [BasicWritable::LocationDescription(location)],
        )
        .await?;

    let _per_attribute_status = result;
    Ok(())
}
```

### Reporting

Use `configure_reporting(...)` with generated ZCL `SendReport` values implementing `Reportable`. The ZCL attribute value
supplies cluster/profile/manufacturer and data type metadata; the coordinator only transports the
request. These values also cover attributes without `P`, for which reporting is a manufacturer option.
Check Discover Attributes Extended and the Configure Reporting response for actual support, and
respect attribute-specific restrictions. Read and write permissions are not extended by this API.

## Raw Transports

Use `Zcl::transmit(...)` for native cluster commands that do not expect an application-level
response. It accepts
`zb_aps::apsde::DataRequest<zb_zcl::UnsequencedFrame<bytes::Bytes>>`. The request contains the APS
destination, profile and cluster IDs, local source endpoint, transmission options, alias, radius,
and unsequenced ZCL frame. Its await queues the frame and, for acknowledged unicast transmissions,
waits for the hardware result. An individual unicast must set the disable-default-response bit;
otherwise `transmit` returns `Error::ZclDefaultResponseEnabled`. Response-free transmission
sequences are not quarantined. The caller controls whether group and broadcast requests use APS
acknowledgements through the request's `TxOptions`. The ZCL actor consumes the unsequenced frame
with its transaction sequence number immediately before serialization.

Use `Zcl::communicate_default(...)` for an individual unicast that expects a ZCL Default Response.
It enables Default Responses, waits for APS completion and the correlated response, verifies the
response's original command ID, and returns non-success status values as `Error::Zcl`.

Use `Zcl::communicate::<T>(request)` for encoded requests. The first await queues the request and
returns `ZclResponse<T>`; the second returns `Result<T, Error>` directly. Select a concrete response
for required data, `DefaultResponse` for a default-only exchange, or `zb_zcl::MaybeDefault<T>` to
accept either response form. Its `Default` variant preserves the device status for inspection.
The destination must be one individual 16-bit network endpoint.

Use `communicate_command(destination, source_endpoint, command)` for typed cluster commands
implementing `Command` and `ExpectResponse<Cluster>`. The response is inferred from the
command's associated `Response` type, so an Add Group request cannot select a Remove Group response.
The original command ID and complete response type are derived from the request type. Custom
requests express permitted alternatives in `ExpectResponse<Cluster>::Response`, using
`MaybeDefault<T>` where either response form is valid. Prepared requests expose their encoded data
only for inspection; their response
contract is derived from the type when submitted. OTA clients send `UpgradeComplete::new(image)` to await an
`UpgradeEndResponse`, or `UpgradeIncomplete::new(reason, image)` to await a Default Response
(ZCL §11.13.9.4). `UpgradeIncompleteReason` contains only abort, invalid-image, and more-image
reasons. The coordinator decodes both into `UpgradeEndRequest::{Complete, Incomplete}` and replies
according to the variant. This outer wire enum has no single typed response contract.
Global read/write/configure-reporting commands also implement `ExpectResponse<Cluster>`; their attribute
helpers construct `ZclRequest<C>` with explicit cluster/profile metadata and retain manufacturer
context. For custom global requests, build `ZclRequest::new(DataRequest<C>)`, optionally apply
`with_manufacturer_code(...)`, and send it with `communicate_request(...)`. APS options are preserved.
The encoded `communicate::<T>` API remains an escape hatch whose request/response association
cannot be checked by the compiler. Its original command ID is always taken from the encoded
request header rather than supplied separately. Response types (`C::Response` for typed commands,
`T` for raw requests) must be `Send + Sync + 'static`, because the actor owns their boxed response contracts through
completion or late-response quarantine. These bounds concern the types; command values are encoded
and are not retained by the contracts.

Groups add/remove/list helpers require their specified responses. Remove All Groups and Add Group
If Identifying use `DefaultResponse` as their associated response. `communicate_default` validates
the returned status and maps unsuccessful statuses to `Error::Zcl`. Helpers requiring returned data
receive that data directly, without an unconditional outcome wrapper.

Use `Zdp::communicate(...)` for ZDP requests implementing `ExpectResponse<zb_zdp::Command>`. It
returns the equivalent `ZdpResponse<T::Response>`. The composed traits above are thin wrappers over
these raw transports; most of them await the protocol response internally.

## Scenes

Import `Scenes` from the crate root. The example programs the Focus preset on one endpoint,
checks the scene data returned by that endpoint, and sends one group-addressed recall. Supply
the white point as raw ZCL XY coordinates for an endpoint that supports XY Color Control
scenes. Devices without scene-name support return an empty name. Before calling the example,
allocate the scene ID and ensure the endpoint is a member of the chosen group. Provision the
same scene on each endpoint that should respond to the recall.

```rust
use apis_saltans_coordinator::{Coordinator, Scenes};
use zb_aps::apsde::{BroadcastAddress, IndividualEndpoint, NetworkDestination, RequestDestination};
use zb_core::GroupId;
use zb_core::short_id::Broadcast;
use zb_core::types::{Bool, String, Uint8, Uint16};
use zb_zcl::scenes::{ExtensionFieldSets, SceneData, SceneTableExtension};

const FOCUS_NAME: &str = "Focus";
const FOCUS_LEVEL: Uint8 = Uint8::new(180);
const FOCUS_TRANSITION: Uint16 = Uint16::new(2);

async fn provision_and_recall_focus(
    coordinator: &Coordinator,
    target: NetworkDestination,
    source_endpoint: IndividualEndpoint,
    group: GroupId,
    scene_id: u8,
    focus_xy: (u16, u16),
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (x, y) = focus_xy;
    let expected_attributes = [
        SceneTableExtension::OnOff(Bool::TRUE),
        SceneTableExtension::CurrentLevel(FOCUS_LEVEL),
        SceneTableExtension::CurrentX(Uint16::new(x)),
        SceneTableExtension::CurrentY(Uint16::new(y)),
    ];
    let attributes = ExtensionFieldSets::try_from_iter(expected_attributes)?;
    let name = String::try_from(FOCUS_NAME).expect("scene name fits in 16 bytes");
    let scene = SceneData::new(FOCUS_TRANSITION, name, attributes);

    coordinator
        .add_scene(target, source_endpoint, Some(group), scene_id, scene)
        .await?;
    let response = coordinator
        .view_scene(target, source_endpoint, Some(group), scene_id)
        .await?;
    let stored = response.scene().ok_or("View Scene omitted the scene data")?;
    let name = stored.scene_name().try_as_str()?;
    if stored.transition_time() != FOCUS_TRANSITION
        || (!name.is_empty() && name != FOCUS_NAME)
        || !expected_attributes
            .into_iter()
            .all(|attribute| stored.extension_field_sets().contains(&attribute))
    {
        return Err("Scene readback differs from the Focus preset".into());
    }

    let group_destination = RequestDestination::Group {
        address: group,
        broadcast_address: BroadcastAddress::new(Broadcast::AllDevices.as_u16())
            .expect("valid NWK broadcast selector"),
    };
    coordinator
        .recall_scene(group_destination, source_endpoint, Some(group), scene_id, None)
        .await?;
    Ok(())
}
```

Standard add and view commands use seconds. Use enhanced add and view for deciseconds. Recall
accepts `Some(Deciseconds)` to override the transition, or `None` to use the stored value.
A scene group ID of `None` selects ungrouped scenes and requires unicast. Membership reports
the device's remaining capacity and scene IDs for the selected group. Recall success reports
transmission completion. Group recall disables ZCL Default Responses and completes when the
backend accepts the transmission.

Enable the default-off `relaxed-view-scene` Cargo feature for lamps whose standard View Scene
replies declare a 13-byte final Color Control field set and send only its first 9 bytes. The
coordinator delivers the repaired reply through the usual `Scenes::view_scene` API. Treat the
filled Color Loop Time (`0xffff`) and Color Temperature (`0x0000`) as unknown during readback
verification.

## Error Model

Most APIs return `apis_saltans_coordinator::Error`:

- `Hardware(zb_hw::Error)`
- `SendError`
- `ReceiveError(RecvError)`
- `Timeout(Elapsed)`
- `InvalidResponseType(String)`
- `UnknownDevice(IeeeAddress)`
- `InvalidApplicationEndpoint(u8)`
- `InvalidZclCommunicationDestination(RequestDestination)`
- `InvalidSceneRecallDestination(RequestDestination)`
- `ZclDefaultResponseEnabled`
- `DurationOutOfBounds(Duration)`
- `Zcl(Result<zb_zcl::Status, u8>)`
- `Zdp(Result<zb_zdp::Status, u8>)`

ZCL and ZDP status responses preserve known status enums and raw unknown status bytes.

For deferred operations, an error can occur at either await boundary. Queue, destination
validation, and actor handoff errors occur while obtaining the response future. Hardware
acceptance, APS completion, receive-channel, and conversion errors occur while awaiting that
response future.

## Compile-Time Configuration

Behavior is configurable through environment variables read while compiling the crate:

- `ZIGBEE_COORDINATOR_MPSC_CHANNEL_SIZE` supplies the default actor inbox capacity. The default is `128`.
- `ZIGBEE_COORDINATOR_PROTOCOL_RESPONSE_TIMEOUT_SECS` supplies the default time a correlated ZCL or ZDP
  response may remain pending. The default is `30`.
- `ZIGBEE_COORDINATOR_APS_CONFIRMATION_TIMEOUT_SECS` supplies the default time to await an APS
  confirmation after hardware acceptance. The default is `30`; an explicit
  `CoordinatorConfig::aps_confirmation_timeout` overrides it at startup.
- `ZIGBEE_COORDINATOR_PROTOCOL_QUARANTINE_TIMEOUT_SECS` selects how long a timed-out or cancelled
  ZCL or ZDP correlation remains quarantined against late responses. The default is `30`.

All compile-time timeout values must be greater than zero. Changing any of these variables requires rebuilding
the application. Applications may still wrap either await boundary with `tokio::time::timeout`
when they require a shorter runtime deadline.

Retry behavior for discovery or binding is intentionally not configured here anymore. Applications
that build discovery or binding workflows should apply their own retry and persistence policy.

### ZCL response matching

`Zcl::communicate::<T>` requires `T: ZclResponseType` in addition to its conversion from `Cluster`.
Commands implementing ZCL `Command` and `Scoped` satisfy this automatically through their scope,
command ID, and accepted incoming directions. Custom response enums accepting several command forms
must implement `ZclResponseType::matches_response` and a corresponding `TryFrom<Cluster>` conversion.
Match the scope, command ID, and applicable directions for each accepted form. Default Responses
must name the original request in their embedded command ID. The response type's header matcher
determines acceptance:

- `MaybeDefault<T>` and `DefaultResponse` deliver accepted defaults for success, failure, and
  unknown status codes. Callers still need to inspect the device status.
- Types that do not accept Default Responses produce `Error::Zcl(status)` for rejection or unknown
  status, and `Error::UnexpectedDefaultResponse { command_id }` for success without required data.

Every correctly correlated Default Response resolves the one-response transaction immediately and
releases a quarantined transaction if applicable. This does not depend on the outgoing
disable-default-response bit. Deferred workflows such as metering mirroring with
`NOTIFICATION_PENDING` require a separate state machine rather than this one-response API.

Correlation also matches the local APS endpoint. Unrelated commands, including attribute reports
with a matching transaction sequence, continue to subscription/event routing without completing a
pending request or releasing quarantine. Broadcast/group indications cannot complete individual
requests and continue to normal routing. Fully identical delayed responses still rely on sequence
allocation and the quarantine interval for protection.

## Managed runtime lifecycle

`Coordinator::start_managed(ncp, descriptor, hw_events, events_out, config)` returns `(Coordinator, CoordinatorRuntime)`. Keep the runtime
handle while using cloned command handles. `runtime.shutdown().await` cancels coordinator work
and waits for owned tasks to release their resources; `runtime.wait().await` reports termination.
Dropping the runtime requests shutdown. `runtime.detach()` retains legacy background operation.
The existing startup methods detach automatically.

`runtime.status()` and `runtime.subscribe()` expose running, stopping, and stopped states without
relying on the application event queue. `runtime.dropped_events()` reports cumulative losses from
full and closed event channels. Terminal reasons distinguish requested shutdown, hardware event
stream closure, actor exit, and task panic. Pending operations fail on shutdown. The externally
owned hardware driver is not stopped. Pending async image reads are cancelled during shutdown.
A reader implementation may own background I/O independently; for example, Tokio files use
blocking workers internally, whose already-started operations can finish after coordinator shutdown.

### Restart and recovery

Restart the coordinator and NCP together. Stop the coordinator, the old driver actor, and its
event bridge. Reset the NCP using the backend's normal restart procedure so callbacks from the
previous session are invalidated. Resume the stored Zigbee network and start a new coordinator
with a fresh `NcpHandle` and hardware-event stream.

Coordinator-only restart on the same running NCP remains unqualified on hardware. If a pending
APS confirmation is lost when the old event receiver closes, its counter stays reserved for the
lifetime of that NCP handle. Enough missed confirmations can exhaust the counter pool.

## Runtime configuration

Pass `CoordinatorConfig` to `Coordinator::start_with_config` or `Coordinator::start_managed`:

```rust
use std::num::NonZeroUsize;
use std::time::Duration;
use apis_saltans_coordinator::CoordinatorConfig;

let config = CoordinatorConfig {
    inbox_capacity: NonZeroUsize::new(64).unwrap(),
    ota_update_task_limit: 4,
    protocol_response_timeout: Duration::from_secs(10),
    aps_confirmation_timeout: Duration::from_secs(20),
    ..CoordinatorConfig::default()
};
```

The inbox capacity also applies to OTA transfer inboxes and subscriptions. ZDP submission and
server-operation limits are independently selectable. Zero task limits reject new work; zero
deadlines expire immediately. Existing `start` and `start_with_ota_update_task_limit` retain their
default behavior. Build-time environment settings supply defaults, not runtime overrides.

Protocol response deadlines begin at correlation registration; APS confirmation deadlines begin
after hardware acceptance. Late-response quarantine remains independently controlled internally,
so reducing a response deadline does not permit early reuse of an old transaction identity.
OTA per-offer discovery, inactivity, and total-transfer deadlines remain in `OtaUpdateTimeouts`.

### Inspecting Zigbee networking errors

Coordinator errors expose `network_error()` so applications can inspect hardware failures without
backend-specific downcasts:

```rust,ignore
use apis_saltans_hw::NetworkError;

if let Some(failure) = error.network_error() {
    match failure {
        NetworkError::DeliveryFailed => eprintln!("Zigbee delivery failed"),
        NetworkError::NoAcknowledgement { layer } => {
            eprintln!("Missing {layer:?} acknowledgement");
        }
        other => eprintln!("Zigbee networking error: {other}"),
    }
}
```

A missing protocol response or local timeout does not prove failed delivery and returns `None`.
Opaque backend error sources also return `None` unless the driver supplies a classification.
Unclassified confirmation bytes return `Some(NetworkError::BackendStatus(code))`.
Original hardware error sources and confirmation statuses remain accessible through `Error::Hardware`.

## Core network backups

Import the `Backup` trait to call `Coordinator::backup_capabilities()` and
`Coordinator::dump_network()` during normal operation. Support is checked at runtime for the
underlying driver actor. Dumping without registered hardware support returns
`Error::Hardware(HardwareError::Unsupported(HardwareOperation::DumpNetwork))`.

`NetworkBackup`, its component types, `RestoreOptions`, `RestoreReport`, `BackupError`,
`HardwareError`, and `HardwareOperation` are re-exported by this crate. Applications need no direct
hardware dependency to inspect, serialize, or handle backup results. Snapshots cover core network
identity and security only; application-level information is excluded. They contain credentials,
so protect serialized backups at rest and in transit. Check `NetworkBackup::coverage()` to see
whether the backend captured complete core state or enough state to attempt device rejoin.
The backend must account for network activity while capturing a snapshot.

### Restore before coordinator startup

`CoordinatorStartup::new(ncp, descriptor, hw_events, events_out, config)` retains the same inputs as
`Coordinator::start_managed` without creating protocol actors. It implements `Backup` for capability
discovery and snapshot capture, and `Restore` for restoring an offline target. It is not cloneable;
`start_managed()` or `start()` consumes it. The running `Coordinator` does not implement `Restore`.
The startup object's existing hardware-event timestamp/key-handle type parameters preserve event
representations only; hardware capabilities are checked at runtime.

Use `CoordinatorStartup::with_peer_name_decoders` when a peer declares a
different character encoding for group or scene names. The resolver receives
the APS source. The coordinator uses UTF-8 for peers without a configured
decoder and preserves the original octets for configured peers.

The recovery sequence is:

1. Initialize and poll the external driver actor, keeping its hardware network stopped. The old
   coordinator must stay offline when the replacement begins using its identity.
2. Construct `CoordinatorStartup` and inspect `Backup::backup_capabilities()` if desired.
3. If restoration was requested, await `Restore::restore_network(backup, options)`. To accept a
   rejoin backup, call `options.allow_rejoin()`. Pass the original
   snapshot and explicit outgoing counter advances. Hardware dispatch prepares counters, validates
   the target, then persists and verifies core network state.
4. Check `RestoreReport::network_state()`. If it reports `Stopped`, resume the hardware through
   the backend. A `Running` report means the hardware is ready for protocol startup.
5. Consume the startup object with `start_managed()` to receive `(Coordinator, CoordinatorRuntime)`,
   or `start()` for a detached runtime.

```rust,no_run
use apis_saltans_coordinator::{
    CoordinatorStartup, Error, NetworkBackup, Restore, RestoreOptions, RestoreReport,
};

async fn prepare_replacement(
    mut startup: CoordinatorStartup,
    backup: NetworkBackup,
    options: RestoreOptions,
) -> Result<(CoordinatorStartup, RestoreReport), Error> {
    let report = startup.restore_network(backup, options).await?;
    // The caller checks the report before starting the protocol runtime.
    Ok((startup, report))
}
```

`RestoreOptions` contains nonzero network-key and link-key outgoing counter advances, with no default.
Advances must exceed traffic since capture, accounting for previous restores of that snapshot. A
finite advance cannot make an arbitrarily stale backup safe or recover subsequent key/membership
changes. See the [hardware backup contract](../hw/README.md#core-network-backup-and-restore) for snapshot
completeness, required extensions, and counter semantics.

Unsupported or failed restoration returns `Error::Hardware`, retaining the original error and any
hardware mutation boundary. A requested restore is never silently skipped. After any failed or
cancelled attempt, both startup methods return `Error::RestoreIncomplete` without creating protocol
actors. A subsequent explicit successful restore clears this block. Without a requested restore,
startup proceeds normally, including on hardware offering neither capability.

Dropping the restore future does not cancel an already queued hardware restore. Its outcome may be
unknown, so verify hardware state before retrying. A rejoin restore may have started the network.
The preparation object cannot coordinate other owners of cloned hardware handles; those owners must not concurrently
mutate or start the target. Hardware events remain buffered in the supplied bounded receiver until
startup; keep event capture and backend backpressure behavior in mind during maintenance.

Backend initialization must expose the stopped-network maintenance phase. A complete restore
leaves the radio stopped, and a rejoin restore may start it. Coordinator startup starts the protocol actors. Existing `Coordinator::start`, `start_with_config`,
and `start_managed` remain unchanged for applications that do not use restoration. No additional actor
or mailbox is introduced, and cloud storage/encryption remains application-owned.
