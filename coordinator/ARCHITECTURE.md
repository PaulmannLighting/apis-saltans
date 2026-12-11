# apis-saltans-coordinator Architecture

The coordinator is a transport and protocol-helper layer built around bounded Tokio actors.
Applications own device registries, discovery policy, retries, binding selection, and persistence.

## Actor Topology

```mermaid
flowchart TD
    HW[Hardware driver actor and event stream]
    C[Coordinator handle]
    APS[APS actor]
    ZCL[ZCL actor]
    ZDP[ZDP actor]
    ZDPO[Bounded ZDP server operations]
    OTA[OTA server]
    OTAA[OTA API forwarder]
    OTAS[OTA subscription forwarder]
    M[Mux task]
    APP[Application event receiver]
    C -->|ZCL API| ZCL
    C -->|ZDP API| ZDP
    C -->|schedule update| OTAA
    OTAA -->|ServerEvent::Message| OTA
    C -->|NCP helper APIs| HW
    ZCL -->|DataRequest&lt ;Bytes&gt ;|APS
ZDP -->|DataRequest&lt ;Bytes&gt ;|APS
ZDP -->|spawn received request|ZDPO
ZDPO -->|endpoint and address queries|HW
ZDPO -->|response frame| APS
ZDPO -->|completion through inbox|ZDP
APS -->|NcpHandle::transmit|HW
HW -->|zb_hw::Event|M
M -->|received ZCL frame|ZCL
M -->|received ZDP frame|ZDP
M -->|network and device events|APP
ZCL -->|unmatched ZCL frame| APP
ZCL -.->|lazy filtered weak subscription| OTAS
OTAS -->|Message::Received through weak sender| OTA
OTA -->|commands and replies|ZCL
ZDP -->|device announcements|APP
```

`Coordinator::start` creates the APS, ZCL, ZDP, and OTA actors plus the event mux. Actor inboxes
use `ZIGBEE_COORDINATOR_MPSC_CHANNEL_SIZE`.

The `event.rs` façade owns application-visible event types and re-exports its internal
`event::sink::EventSink`. The sink centralizes non-blocking application-channel delivery for the
mux and protocol actors without exposing that delivery mechanism through the crate's public API.

ZDP commands enter their actor as complete `DataRequest<Bytes>` values because their local source
endpoint is always the ZDO data endpoint. ZCL commands enter their actor as complete
`DataRequest<UnsequencedFrame<Bytes>>` values; the actor assigns the ZCL transaction sequence,
serializes the resulting regular frame, and preserves all APS fields. The ZCL actor has no hardware
handle; callers choose its source endpoint. ZDP server operations query endpoint descriptors
through the hardware handle when answering discovery requests.

The `Scenes` trait sends scene-table operations through `Zcl::communicate_command` with an
individual network destination. The returned future awaits APS delivery and the typed command
reply, then checks the device status. Recall uses `Zcl::transmit` with ZCL Default Responses
disabled. The application supplies the local endpoint, scene ID, scene data, and any group
membership needed by the target endpoints.

## APS Actor

The APS transceiver stores a concrete `zb_hw::NcpHandle`; it is the only coordinator actor that
transmits directly through that handle. It also owns the wrapping eight-bit Zigbee APS counter
allocator.
For every outgoing message it:

1. consumes the supplied `zb_aps::apsde::DataRequest<bytes::Bytes>`
2. assigns a counter that is neither pending nor quarantined
3. reserves the counter and spawns a background operation that forwards the request to the
   hardware actor
4. receives backend acceptance or rejection from that operation through its ordinary inbox
5. resolves an unacknowledged caller after hardware acceptance, or retains an acknowledged caller
   under the counter
6. quarantines counters after timeout, cancellation, or network loss until the corresponding late
   confirmation arrives

Its command protocol contains:

```text
Transmit {
    request: zb_aps::apsde::DataRequest<bytes::Bytes>,
    response: oneshot::Sender<Result<TransmissionResponse, crate::Error>>,
}
SubmissionFinished { token, result }
Confirm { counter, status }
Cancel { token }
ConfirmationTimeout { token }
NetworkDown
HardwareUnavailable
```

The `Aps` handle wraps the APS actor's `Sender<Message>`. Its inherent `transmit` method queues the
actor message and returns a deferred `TransmissionResponse`. It creates a completion channel for
every transmission. The APS actor resolves that channel when the hardware rejects or accepts an
unacknowledged request. When its options contain `TxOptions::ACKNOWLEDGED_TRANSMISSION` and its
destination is an individual network or extended address, hardware acceptance instead stores the
sender until the APS result arrives. Group and broadcast transmissions never await APS
acknowledgements. Its `confirm` method forwards hardware APSDE confirmations from the mux.
The actor never awaits backend acceptance in its message loop. Each submission runs in a spawned
operation and posts `SubmissionFinished` back into the actor's one bounded inbox. This keeps the
actor available for confirmations, cancellation, and network or hardware lifecycle messages while
the NCP is slow. The counter remains reserved during submission. `TransmissionPhase` distinguishes acknowledged
and unacknowledged submissions from accepted transmissions awaiting confirmation. Submission
completion returns an explicit outcome: completion, awaiting confirmation, quarantine, or duplicate. A confirmation that overtakes the
submission-completion message is buffered until acceptance is known. Cancellation or network loss
during submission drops or fails the caller but retains the reservation until rejection makes
reuse safe or acceptance requires quarantine.

Cancellation and confirmation-timeout events use the same inbox; timeout tasks hold a weak sender,
sleep, and enqueue `ConfirmationTimeout`. Submission-completion, cancellation, and timeout
messages carry a coordinator-private allocation generation in addition to the counter. That
generation never crosses the hardware boundary and prevents an old lifecycle message from
affecting a newer transmission after successful counter reuse.

- Acknowledged unicast frame: retain the caller's response sender under the APS counter and await
  `ApsdeEvent::DataConfirm`.
- Unacknowledged, group, or broadcast frame: resolve the caller response after backend acceptance.

The allocator scans all 256 counter values and never reuses one while it is pending or quarantined.
If the confirmation is still missing at its deadline, the APS actor completes the pending caller
with `TransmissionError::Timeout` and continues processing messages. Timeout, cancellation, and
network loss quarantine an accepted acknowledged transmission's counter. The actor consumes a late
confirmation and releases its counter for reuse. Quarantine has no clock-based expiry because the
hardware API supplies no maximum confirmation latency or reset boundary that invalidates old
confirmations.

When all counters are pending or quarantined, new requests fail with `Error::ApsCounterExhausted`.
Successful or failed confirmations release their counters immediately. Unacknowledged
transmissions release their reservation after backend acceptance without awaiting a confirmation,
and rejected transmissions never enter the awaiting-confirmation phase.

```mermaid
sequenceDiagram
    participant P as ZCL or ZDP actor
    participant A as APS actor
    participant O as Submission operation
    participant H as Hardware actor
    participant M as Event mux
    P ->> P: serialize protocol payload
    P ->> P: construct DataRequest&lt;Bytes&gt;
P->>A: Transmit request
A-->>P: deferred transmission response
A->>A: assign APS counter
A->>O: spawn transmit request and counter
O->>H: transmit request and counter
H-->>O: accepted
O-->>A: SubmissionFinished
alt unacknowledged transmission
A-->>P: resolve deferred APS result
else acknowledged transmission
A->>A: store response under counter
H-->>M: Event::Apsde with counter and DataConfirm
M-->>A: counter and confirmation status
A-->>P: resolve deferred APS result
end
```

## ZCL Actor

The ZCL actor:

- owns a collision-safe ZCL transaction-sequence allocator
- receives parsed ZCL frames as `ReceivedIndication<Frame<Cluster>>` values
- accepts complete `DataRequest<UnsequencedFrame<Bytes>>` values
- consumes each unsequenced frame with the assigned transaction sequence and serializes the
  resulting `Frame<Bytes>` while preserving every APS request field
- sends the resulting `DataRequest<Bytes>` through the APS actor
- stores response correlation channels for `communicate`
- registers generic filtered subscriptions received through its actor inbox
- unregisters subscriptions by channel identity and prunes subscriptions whose receivers have closed
- correlates responses before delivering unmatched frames to generic internal subscriptions
- sends replies with an explicitly supplied ZCL transaction sequence
- routes unmatched received commands to the application event channel

For response-free `transmit` messages and replies, the actor forwards the deferred APS result to
the caller. An individual `transmit` must disable ZCL Default Responses; its sequence allocator
skips pending and quarantined identities but does not retain the selected identity. For
`communicate`, including the public `communicate_default` helper, the actor inserts the correlation
entry before transmitting and returns an `ApsProtocolResponse` containing both the deferred APS
result and protocol receiver. The actor therefore continues processing commands while
acknowledgements are pending. Awaiting the internal response completes APS transmission before
polling the correlated protocol response. Reply transmission preserves the request transaction
sequence instead of allocating a new one.

The allocator scans the complete 256-value sequence space for the request's correlation domain and
never replaces a pending entry. Successful responses release their correlation identity
immediately. Response-free transmissions do not enter protocol quarantine. The actor expires
pending protocol responses after the configured response timeout (30 seconds by default).
Timed-out and cancelled tracked responses remain
quarantined until a late frame arrives or a further 30-second grace period expires. Dropping an
`ApsProtocolResponse` enqueues `Cancel` through the actor's ordinary bounded inbox. Per-response
and quarantine timer tasks hold a weak sender and enqueue `ResponseTimeout` or
`QuarantineTimeout` through that same inbox. These messages carry a coordinator-private allocation
generation so a stale timer cannot remove a reused transaction. The actor has no auxiliary
receiver and processes its inbox with one `recv` loop. A network-down message fails pending
responses and begins a fresh correlation epoch.

Source-endpoint policy belongs to the caller. The ZCL actor does not query or cache local endpoint
descriptors. High-level cluster helpers therefore require an explicit `IndividualEndpoint`, while
the raw `Zcl` API accepts the complete `DataRequest`. A communicating request must use a 16-bit
network destination with one individual remote endpoint because response correlation requires both
values.

## OTA Upgrade Server

The OTA subsystem installs a ZCL subscription for cluster-specific, client-to-server OTA Upgrade
frames on demand. When the OTA actor admits its first device update, it sends the subscription
through the ZCL actor handle before spawning the destination transfer and its Image Notify
operation. The channel ordering therefore registers the subscription before the client can respond
to the offer. A lightweight forwarding task converts subscribed frames into ordinary OTA
`Message::Received` values. Concurrent updates and replacements reuse the same subscription and
forwarding task. When the last destination transfer finishes, the OTA server aborts the forwarding
task and sends an explicit unsubscribe message to ZCL. A later update batch registers a new
subscription.

ZCL applies only the subscription's typed cluster, scope, and direction filter; the OTA forwarding
task performs the typed `Cluster::OtaUpgrade` match. Response correlation includes the direction
opposite the outgoing request and runs before subscription delivery. An unrelated client request
therefore remains available to the subscription, while a matching response cannot be consumed by
it. ZCL uses non-blocking delivery for each bounded subscription channel. A full channel retains
its subscription but sends the current frame through application-event routing. A closed channel
removes the subscription immediately. Subscription setup is no longer part of coordinator startup
or constructor wiring. Subscription messages contain the complete normalized `DataIndication`;
the OTA forwarder narrows only its parsed ZCL command payload and preserves the original metadata.

OTA image parsing separates mandatory header validation, optional-field decoding, and complete
source-length validation. `OptionalFields` owns optional metadata and validates the hardware-version
range; `HeaderBuilder::finish` assembles the validated metadata and original header bytes.

The OTA server awaits one private event inbox. A small API task forwards public `Message` values
into it, subscription forwarding tasks send received frames into it, and destination supervisors
send transfer completion into it. When the public OTA channel closes, the API task queues a shutdown
event. The server therefore does not manually poll multiple receivers or its transfer tasks.

Each public update future owns one cancellation sender. Dropping or explicitly cancelling the
future resolves a receiver owned by a weak forwarding task, which sends a generation-tagged
`Cancel` message through the destination transfer's ordinary inbox. Discovery,
block-inactivity, and total-transfer timer tasks use the same inbox. Replacements abort the
previous generation's lifecycle tasks and start new deadlines; generation checks make already
queued stale messages harmless. An accepted Query Next Image ends discovery. Valid transfer activity resets the
inactivity deadline, and the total-transfer deadline never resets.

`transfer::Lifecycle` owns generation numbering, cancellation, and all deadline tasks; dropping it
aborts those tasks. Each offer owns a separate `transfer::Operations` with its reply tasks and
a bounded channel for admission failures. Replacement drops both together. The destination transfer
retains the current offer and completion sender and delegates lifecycle and operation bookkeeping
to these components.

The destination task owns acceptance for the current offer and shares a grant with operations.
The grant retains the accepted Next Image evidence and the reader for that offer. A rejected
query, changed evidence, or offer replacement drops the previous acceptance and stops its pending
operations. Dropping a pending payload request wakes the reader task so it can abandon the read.
Block and page operations reserve capacity in the ZCL inbox after reading the payload. They
evaluate the live policy and synchronize queue submission with grant invalidation. The same
grant travels through ZCL and APS on the counter reservation. The hardware actor evaluates it
at driver admission. A policy denial signals the offer directly so cancellation of a task waiting
for APS cannot hide the failure. The successful Upgrade End reply uses the same path.

Typed query replies and global default responses share a prepared-request
helper that spawns an operation for the current offer. It reports transmission failures before
applying any terminal update result. Image Page operations reuse the validated request range's
offset for both their initial position and page boundary calculation. Block and page requests
supply named `RequestedRange` fields to shared range validation. Withdrawing acceptance aborts pending tasks and retains their completed failures. Each task carries
the acceptance generation, so a stale success cannot complete a later acceptance.
An empty operation set stays pending. `Transfer::next_event` polls queued messages before operation
completions, preserving replacement priority. A single `ControlFlow`-based event handler decides
whether the update continues or completes; all lifecycle messages follow this same path. Request
dispatch records activity once after an accepted command instead of repeating timer logic per branch.

Each update carries a `FullAddress` plus its remote endpoint. The transfer pins the IEEE identity
and current NWK short address for Image Notify transmission and destination-restricted image
checks. Inbound requests first validate transport addressing and profile metadata into an
`InboundRequest`. Authorization then looks up the destination transfer and resolves the request's NWK source
through the NCP and compares the result with the pinned IEEE address. A stale offer cannot therefore
be inherited by a different device after NWK short-address reuse. Query Specific File requests,
optional request-node addresses, and OTA image header destinations are validated against that same
identity.

The API task owns the sole strong sender for the private event inbox. Subscription and transfer
forwarders hold only weak senders. ZCL and those forwarders therefore cannot keep the OTA actor
alive. When the external OTA senders are dropped, the API task queues shutdown, the OTA actor exits,
and it aborts the subscription and active transfer tasks. This avoids a strong
ZCL-to-OTA-to-ZCL actor cycle.

Normal OTA commands and replies retain the default acknowledged APS transmission option. Image Page
block responses use empty `TxOptions`; their deferred APS result therefore completes after hardware
backend acceptance instead of waiting for an acknowledgement. The page task reuses `RequestContext` for addressing and sequence state. `PageProgress` validates
page dimensions, clips block ranges to the page and image boundaries, and advances the current
position. The task applies the requested spacing and advances the ZCL transaction sequence between
blocks. The first block remains pre-read so an initial read failure can receive a Default Response.

## ZDP Actor

The ZDP actor:

- owns the cloneable context used for NCP queries and APS replies
- receives parsed ZDP frames as `ReceivedIndication<Frame<Command>>` values together
  with the hardware backend's ZDO response-required flag
- owns a collision-safe ZDP transaction-sequence allocator
- uses profile `0x0000` and endpoint `0x00`
- sends APS metadata and serialized ZDP frames through the APS actor
- correlates request and response commands
- dispatches incoming requests to bounded background operations for endpoint and address queries
- handles device announcements and incoming address, descriptor, endpoint, match-descriptor,
  system-server-discovery, and permit-joining requests

Received response commands and device announcements are handled synchronously in the actor.
Requests that can query the NCP or enqueue an APS reply run in tracked background operations, with
at most `CoordinatorConfig::zdp_server_operation_limit` operations active at once. Each normal completion is
returned through the actor's ordinary inbox. Network-down, hardware-unavailable, actor-inbox
closure, and actor shutdown abort all active request-serving operations. If the operation limit is
already occupied, the new request is logged and dropped rather than allowing work to grow without
bound. A recognized request is dispatched only when the hardware backend marks its ZDO response as
application-owned; otherwise the NCP remains responsible for any response.

The driver's address discovery mode declares whether firmware or the coordinator serves
the two address commands. Host-owned requests use the authoritative NCP snapshot returned by `NcpHandle::address_discovery`.
The server starts at the requested index in the snapshot's End Device entries and sizes the page
to the unfragmented APS payload budget for the response destination. If the snapshot or budget
is unavailable, the host offers the delegated request to the driver's native firmware handler.
A failed handoff is reported locally without transmitting an address response. The mux captures
the current network scope at ingress and revokes it before waiting on actors at network-down.
The NCP checks the scope before dispatching firmware handoffs and Network Updates. An admitted
operation may complete on the hardware after revocation. Its result is discarded. Network Address
and IEEE Address replies received from peers retain their ASDU until the ZDP actor correlates
them. The pending request's type and start index select and validate the optional page layout.

`server_operations::ServerOperations` owns inbound task admission, operation IDs, completion
retirement, and cancellation. `submission::Submissions` separately owns outbound handoff admission,
IDs, caller channels, and correlation cleanup. Both retain their ID counters across cancellation
so late completion messages cannot retire newly admitted work. Their drop handlers stop owned tasks;
the transceiver coordinates network changes and response/quarantine timers without accessing either
component's task map. Outbound admission uses `CoordinatorConfig::zdp_submission_limit` independently
of the inbound operation limit.

Outgoing ZDP communication similarly reserves its correlation identity synchronously and performs
the possibly backpressured APS actor handoff in a bounded background submission. The actor retains
the submission's caller channel, protocol receiver, correlation token, and abort handle until the
handoff completion returns through its inbox. This keeps response correlation, cancellation,
timeout, and lifecycle messages moving through the ZDP actor while another actor is congested.

At a network-down boundary, the actor aborts all unfinished handoffs and fails their callers
immediately. A handoff may already have exposed its encoded transaction sequence to APS before its
completion message is processed, so the actor preserves those wire identities in protocol
quarantine while resetting the rest of the response epoch. Each preserved identity follows the
normal quarantine timeout or is released by its late response. A stale handoff-completion message
therefore cannot return an old response object or let an old response complete a new request.

For local `Active_EP_req` and `Simple_Desc_req` commands, the actor uses the NCP's current endpoint
descriptors. `Power_Desc_req` returns `NO_DESCRIPTOR` because the coordinator startup configuration
does not contain a power descriptor. `System_Server_Discovery_req` receives a
response only when the requested mask intersects the server mask advertised in the coordinator's
node descriptor. The actor reads broadcast delivery directly from the normalized APSDE destination
metadata. It suppresses an empty `Match_Desc_rsp` for a broadcast `Match_Desc_req` and never sends a
`Mgmt_Permit_Joining_rsp` for a broadcast request. It rejects every unicast
`Mgmt_Permit_Joining_req` with `INVALID_REQUESTTYPE`; only the local `Joining` API controls the
hardware joining state.

ZDP responses generated locally also travel through the APS actor, so their APS counters and
acknowledgement behavior follow the same path as outgoing requests. A weak completion task retains
each deferred APS result and sends failures through the ZDP actor's ordinary inbox. Backend
rejection and unsuccessful acknowledged completion are therefore observed without blocking the
actor while the hardware result is pending.

## Response Correlation

Pending requests and quarantined transactions use protocol-owned key types:

- `zcl::ZclKey` records the remote short address, named remote and local endpoints,
  cluster ID, profile ID, optional manufacturer code, expected response direction, and sequence.
- `zdp::ZdpKey` records the remote short address, request cluster ID, profile ID, and
  sequence. Incoming ZDP frames must use the data endpoint at both ends before a key is created;
  their response cluster mask is removed to match the request identity.

Each protocol's `key` submodule derives identities from outgoing requests and incoming frames.
The shared `Registry<K, T, M>` accepts any ordered, copyable key and uses the complete key for
matching and quarantine. `Token<K>` retains that key and its allocation generation in lifecycle
messages. ZCL and ZDP registries and messages therefore cannot accept each other's keys or tokens.

The `correlation.rs` façade exposes generic lifecycle and registry types and timeout policy.
Its `lifecycle` and `registry` submodules own cancellation tokens and actor-owned response state.
`CancellationMessage::Key` selects the actor's token type. The cancellation guard captures the
typed token in its boxed callback, keeping the public response wrapper independent of key types.

The `zcl::correlation` submodule owns ZCL response state through `Responses`: request-key
construction, shared sequence allocation, transaction registration, and incoming response
completion. Its `expectation` submodule classifies command-specific and Default Responses;
`lifecycle` handles cancellation, network failures, response deadlines, and quarantine expiry.
The transceiver delegates to this component before subscription and application-event routing.
The generic `crate::correlation` registry remains shared with ZDP.

ZCL registration carries an erased `ResponseExpectation` owning a `Box<dyn ResponseContract>`.
The private, object-safe trait classifies frames by reference and requires `Debug + Send + Sync`.
`ResponseTypeContract<T>` holds the request's command ID alongside a response type
marker. Both typed and encoded request constructors use this same adapter.
For Read Reporting Configuration, registration also retains the requested direction and attribute
ID pairs. The response must contain the same pairs with the same multiplicities. A reply with
missing or unrelated records follows normal unmatched-frame routing and leaves the request pending.
`ZclResponseType` supplies the scope/ID predicate and is defined in the ZCL crate, re-exported by
the coordinator. Core's `ExpectResponse<Cluster>` supplies the complete response type. Commands
select a specific response, `DefaultResponse`, or `MaybeDefault<T>` through `zcl_command!` or a
handwritten implementation. Typed submission requires `Command + ExpectResponse<Cluster>`;
there is no separate policy value. The typed constructor derives command identity and response
matching from that one request type.

`ZclRequest<C>` keeps its encoded request and command marker private and carries no separate
expectation field. `into_parts` creates the specialized classifier when submitting to the actor.
The raw `communicate` API still requires a response type; `for_encoded` obtains the
original command ID from its encoded request header. The typed `communicate_command` API derives it,
using the concrete OTA client types `UpgradeComplete` and `UpgradeIncomplete` for their distinct
response contracts. The decoded `UpgradeEndRequest` enum selects the corresponding type from the
wire status, and the OTA server matches its variant. `communicate_request` accepts the same typed
contract with explicit APS metadata, used by attribute helpers for global commands and manufacturer
context. Both typed APIs return `ZclResponse<C::Response>`. Boxed trait objects let the registry
hold different command contracts and dispatch to their generic implementations without storing
explicit classifier or header-matcher function pointers. The shared classification helper is generic
over the response type. The adapter's `PhantomData<T>` marker is zero-sized and retains no response
value. It inherits the response type's auto traits, so actor-owned contracts require the response
type (`C::Response` or raw `T`) to be `Send + Sync + 'static`, without requiring `Debug`. Dynamic
dispatch uses Rust's trait-object vtable; the adapter contains no explicit function-pointer type. Both constructors box
an adapter containing the command ID,
allocating storage for that field. Packet identity and response validation
remain runtime operations. Default-only commands use `DefaultResponse` directly.

Classification distinguishes expected responses, device rejection, unexpected successful Default
Responses, and unrelated frames. Default Responses first validate the original command ID, then
use `T::matches_response` to decide acceptance. Accepted defaults are delivered with their original
status. For types requiring a specific result, a default produces `Error::Zcl` for non-success or
`UnexpectedDefaultResponse` for success without the data. Every matching Default Response terminates
the one-response exchange regardless of the disable-default-response bit.
`ZclResponse<T>` uses `CommunicationResponse<Cluster, T>` and returns `T` directly. ZCL's
`MaybeDefault<T>` converts either response form when requested; no unconditional outcome wrapper
is applied by the coordinator. Deferred multi-response protocols require their own state machine.
`Registry<K, T, M>` owns metadata with the pending entry and moves it into quarantine on cancellation
or timeout; metadata no longer needs to implement `Copy` or `Clone`. ZDP uses unit metadata and keeps its existing
matching.
The ZCL actor checks the expectation before removing either entry. Expected responses, protocol rejections, and
unexpected successful Default Responses all
complete pending transactions or release quarantined ones. A mismatch follows normal
subscription/event routing and leaves transaction state untouched. Indications without an
individual destination endpoint cannot produce a ZCL correlation key, but are still routed.

```mermaid
flowchart TD
    Received[Incoming ZCL frame] --> Identity{Transaction identity matches?}
    Identity -->|No| Route[Subscription and event routing]
    Identity -->|Yes| Expected{Expected response or matching Default Response?}
    Expected -->|No| Route
    Expected -->|Yes| Consume[Complete pending response or release quarantine]
```

Received ZDP indications can produce a correlation key only when both their source and destination
use endpoint `0x00`. This validation is repeated at the ZDP actor boundary so malformed
profile-zero traffic cannot complete a pending exchange even if it bypasses normal mux parsing.

The mux parses successful APSDE data indications and forwards them to the appropriate protocol
actor. Each actor derives the key directly from the received indication metadata and parsed frame
and removes the matching one-shot sender. Each protocol actor permits up to 256 unavailable
identities within one correlation domain. It returns `TransactionSequenceExhausted` when no
sequence is available and expires pending responses after
`CoordinatorConfig::protocol_response_timeout`. The compile-time
`ZIGBEE_COORDINATOR_PROTOCOL_RESPONSE_TIMEOUT_SECS` setting supplies its default. Response-free ZCL transmissions skip
unavailable identities without reserving the selected sequence. Cancelled and timed-out tracked
identities remain quarantined until a late frame arrives, the compile-time
`ZIGBEE_COORDINATOR_PROTOCOL_QUARANTINE_TIMEOUT_SECS` grace period expires, or the network goes
down. Both intervals default to 30 seconds. Build-time defaults must be greater than zero;
the runtime response timeout may be zero for immediate expiry.

APS, ZCL, and ZDP each own exactly one bounded message receiver. Hardware events, API requests,
cancellations, response and quarantine timeout notifications, and network lifecycle notifications
are serialized through that actor's single inbox. The mux uses non-blocking delivery for received
ZDP frames. If the ZDP inbox is full, it logs and drops the frame so protocol overload cannot delay
APS confirmations or other hardware events. The request's normal response timeout reports a
missing dropped response to a waiting caller.

```mermaid
sequenceDiagram
    participant API as Caller
    participant P as Protocol actor
    participant A as APS actor
    participant H as Hardware
    participant M as Mux
    participant R as Protocol response
    API ->> P: communicate
    P ->> P: allocate sequence and store correlation
    P ->> A: acknowledged APS frame
    A ->> H: frame with assigned APS counter
    H -->> A: accepted
    H -->> M: Event::Apsde with counter and DataConfirm
    M -->> A: counter and confirmation status
    A -->> P: correlated APS result
    P -->> API: protocol response future
    API ->> R: await
    H ->> M: DataIndication with received ASDU
    M ->> P: parsed protocol frame
    P ->> P: match and remove correlation
    P -->> R: raw response
    R -->> API: converted typed response
```

`CommunicationResponse<Raw, T>` contains the deferred APS completion and the correlated protocol
receiver. Polling it completes APS transmission first, then waits for the correlated command and
applies `TryFrom`.

## Mux and Events

The mux consumes generic `zb_hw::Event<T, K>` values. It forwards network and device lifecycle
events to the application, accepts successful `DataIndication<Bytes, T, K>` values, parses
network-profile ASDUs as ZDP, parses supported application-profile ASDUs as ZCL, and recognizes
Keep-Alive traffic before ZCL parsing. APS reassembly and security processing have already happened
before the hardware backend emits the indication. On accepting a hardware indication, the mux
captures a monotonic `std::time::Instant` before parsing and before awaiting any downstream inbox.
It stores that instant in APSDE `rx_time` and normalizes the backend device-key-pair handle to
`()`. APS addressing, profile, cluster, status, security mode, key index, and link quality travel
with the parsed ASDU. The mux selects and parses ZCL, ZDP, and Keep-Alive payloads directly
from that metadata and ASDU; it does not synthesize a legacy received APS header.
The parsed-payload dispatch delegates to separate ZCL forwarding, ZDP forwarding, and Keep-Alive
helpers. ZCL forwarding awaits inbox capacity, while ZDP forwarding drops frames when its inbox
is full so hardware confirmations can continue through the mux. Keep-Alive handling validates the
source device address and endpoint before emitting application activity events.

Unmatched ZCL commands reach applications as `ReceivedIndication<Frame<Cluster>>` values.
ZCL subscriptions preserve the same APSDE metadata, including the original ingress timestamp.
Supported device notifications also reach applications. The coordinator
does not maintain a persistent device table. Application-event delivery uses non-blocking channel
sends. A new event is dropped and logged if the application channel is full or closed, ensuring
application backpressure cannot stall the mux or protocol actors. Applications must therefore
treat events as lossy notifications rather than durable state.

Closure of the hardware event stream is a fatal runtime boundary. The mux sends a terminal message
through each APS, ZCL, ZDP, and OTA inbox. APS fails pending confirmations, ZCL and ZDP fail their
correlation registries, and OTA fails active destination transfers before the actors stop. The mux
also emits `NetworkError::HardwareEventStreamClosed` to the application. Recovery follows the
[coordinator and NCP restart procedure](README.md#restart-and-recovery), which starts new actors
with a fresh NCP handle and hardware-event stream.

## Public Trait Composition

```mermaid
flowchart TD
    C[Coordinator]
    N[NCP helpers]
    ZCL[Zcl]
    ZDP[Zdp]
    CL[OnOff ColorControl Level Attributes]
    DS[Node Endpoints Binding Leaving]
    ZCLR[ZclResponse]
    ZDPR[ZdpResponse]
    C --> N
    C --> ZCL
    C --> ZDP
    ZCL --> CL
    ZDP --> DS
    ZCL -->|communicate| ZCLR
    ZDP -->|communicate| ZDPR
```

Command helpers that do not expect a protocol response return `Result<(), Error>` after completing
the deferred APS result outside the protocol actor. Communication methods return `ZclResponse<T>`
or `ZdpResponse<T>` containing both the deferred APS completion and the application-level response.

`Attributes::write` captures the IDs from the outgoing command records before encoding. It matches
the reply's failure records against those IDs and returns an outcome for each original write in
request order.

### Shared protocol lifecycle delivery

`correlation::inbox::CancellationMessage` supplies a shared cancellation guard constructor.
The ZCL and ZDP message enums implement `from_cancellation` to construct their `Cancel` variants;
message construction uses static trait dispatch without a function-pointer parameter.
`correlation::inbox` implements cancellation delivery and delayed inbox messages for ZCL and
ZDP. Each actor chooses its message variant and deadline; the shared helpers retain weak senders
until delivery and preserve generation-tagged tokens. Cancellation uses immediate delivery with
a runtime task as the fallback when the bounded inbox is full.

Binding selection is computed by a pure `binding_plan` helper before requests are sent.
The plan retains local descriptor order and intersects local input clusters with remote output
clusters. Execution returns one `BindingResult` per attempt, preserving source endpoint, cluster,
destination, and outcome without overwriting earlier failures.

## Runtime ownership

Managed startup installs a task-local task group while spawning the actors. Internal spawning
inherits that group, including protocol deadlines, OTA operations, forwarding tasks, and asynchronous
image reads. A `tokio_util::task::TaskTracker` tracks each future before it is spawned, including
futures placed in actor-owned `JoinSet`s. A shared `CancellationToken` drops pending task futures
when shutdown begins. Cancelled tasks return `None`; explicit handle abortion still produces a
Tokio cancellation error. A small unwind guard reports task panics, while actor wrappers report
unexpected normal exits. The first termination reason is retained.

The supervisor cancels the token, closes the tracker, and waits for tracked futures to finish
cleanup before publishing `Stopped`. Closing the tracker alone does not prohibit new tasks:
children spawned during cleanup are registered before their parent exits and inherit the cancelled
token, so their futures are dropped without being polled. Image sources implement
`AsyncRead + AsyncSeek + Unpin + Send`; their owning transfer tasks serialize seeks and reads.
Reader-owned background work (such as Tokio filesystem workers) is outside this task group.
Hardware drivers remain externally owned. Lifecycle notifications use a watch channel; event-loss
counters use atomics and are independent of the application event channel's capacity.

## Runtime settings

`CoordinatorConfig` is applied at startup. Each actor retains its own response or confirmation
duration; timeout tasks capture that duration when scheduled. Startup creates actor channels using
the configured nonzero inbox capacity. The OTA server retains that capacity for its later-created
transfer and subscription channels. ZDP admission limits remain independent of queue capacity.
Build-time environment variables provide defaults, including
`ZIGBEE_COORDINATOR_APS_CONFIRMATION_TIMEOUT_SECS` for APS confirmations (30 seconds by default).
Explicit runtime settings take precedence. Quarantine durations are internal and independent
of caller-selected response deadlines.

## Networking error inspection

The APS actor preserves failed confirmation statuses inside hardware `TransmissionError::Confirmation`
values, including common failures or unclassified backend codes. The public coordinator error delegates
`network_error()` through `Error::Hardware`; command rejection and asynchronous confirmation paths
thus share the same inspection API without converting response timeouts into delivery failures.

## Core network backup API

`api/backup.rs` defines `Backup` and re-exports the hardware snapshot, capability, restore, and error
types. Its `Coordinator` implementation checks the hardware actor's runtime capabilities before
requesting a dump. Operations use the existing `NcpHandle` mailbox and preserve hardware errors
through `Error::Hardware`; no coordinator actor or capability type parameter is added. Snapshot
consistency in the presence of autonomous radio activity remains the backend's responsibility.

### Startup-only restoration

`startup.rs` owns `CoordinatorStartup`, a non-cloneable preparation object retaining the opaque hardware
handle, node descriptor, hardware receiver, application event sender, and configuration. Its `Backup`
implementation uses runtime capability discovery. `api/restore.rs` exposes `Restore` only on the
preparation object. The running `Coordinator` remains non-generic and has no restore method.

The preparation creates no coordinator tasks. `start_managed` consumes its inputs into the existing
`Coordinator::start_managed`; `start` additionally detaches the returned runtime. Hardware-event type
parameters are preserved without adding capability type parameters or changing existing startup APIs.

```mermaid
stateDiagram-v2
    [*] --> Prepared
    Prepared --> RestoreIncomplete: Begin requested restore
    RestoreIncomplete --> Prepared: Restore succeeds and verifies state
    RestoreIncomplete --> RestoreIncomplete: Restore fails or caller cancels
    Prepared --> Running: Backend resumes network and startup is consumed
    RestoreIncomplete --> Rejected: Attempt startup
```

The incomplete flag is set before the first await in restoration, including capability discovery.
This makes cancellation conservative even when a caller drops the operation while waiting for
hardware. Failure and cancellation block both startup methods until an explicit successful restore;
merely querying capabilities or dumping a snapshot does not clear the flag. Backend restore errors
and mutation boundaries pass through `Error::Hardware`. Rejected startup returns
`Error::RestoreIncomplete` before entering the runtime or spawning actors.

Restoration begins with offline hardware. A complete restore persists and verifies state while
stopped. An opted-in rejoin restore
can verify a network it has just formed. The report carries the resulting network state. The
application resumes a stopped network through the backend before consuming the startup object. Existing unmanaged hardware-handle clones remain outside
this object's ownership guarantees. Dropping a restore future leaves the hardware actor free to finish
its command; losing that response requires explicit outcome verification before retrying.
