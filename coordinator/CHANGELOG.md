# Changelog

## Unreleased

### Breaking changes

- Remove `relaxed-view-scene` from your dependency features. The coordinator no longer
  forwards this feature to ZCL. A truncated Color Control field set can no longer produce
  a successful `Scenes::view_scene` response.

## 0.30.0

- Require a compatible Query Next Image from the scheduled endpoint before serving blocks,
  pages, destination-specific files, or a successful Upgrade End. Clients must report a running
  version strictly older than the offer and satisfy any hardware range in its header.
- Add `OtaImage::with_query_policy` for live per-offer authorization. Each firmware packet
  and successful Upgrade End reply carry the accepted query through the ZCL and APS queues
  for a final check at driver admission. In-flight replies can now return
  `OtaUpdateError::AuthorizationRevoked`.

## 0.29.0

### Migration

- Use Core `0.13`, APS `0.15`, ZDP `0.15`, ZCL `0.22`, and HW `0.22` for types passed
  to the coordinator APIs.

## 0.28.0

### Added

- Forward the default-off `relaxed-view-scene` feature to ZCL 0.21. With the feature enabled,
  a standard View Scene reply with the known Color Control length mismatch can complete a
  pending `Scenes::view_scene` request. Treat the filled Color Loop Time and Color Temperature
  as unknown during readback verification.

## 0.27.0

### Migration

- Send Write Attributes No Response through `Zcl::transmit`. The response-waiting APIs reject
  these frames before queuing them.
- Startup checks the NCP's declared ZDP capabilities. Drivers must provide the Network Update
  service required by their declared radio bands.
- Restart the coordinator and NCP together after hardware event stream loss. Resume the stored
  network and start the coordinator with a fresh handle and event stream. See
  [Restart and recovery](README.md#restart-and-recovery).

### Added

- Serve delegated extended ZDP address discovery from the NCP's neighbor table, with paging
  and reply sizing. Offer firmware handoff if the host cannot construct the reply.
- Handle delegated Basic and Enhanced Network Updates through the NCP, return Beacon Survey
  status responses, and expose unsupported Basic Network Update counts in runtime diagnostics.
- Configure per-peer group and scene name decoders and Enhanced Network Update mask policies
  through `CoordinatorStartup`.

### Fixed

- Correlate ZCL read, structured read, reporting configuration, and Groups replies with the
  requested IDs or records. Ignore responses that do not match the request.
- Use the originating request to decode ZDP address replies and reject broadcast replies before
  correlation. Revoke queued delegated operations and replies when the network goes down.
- Keep pending APS counter reservations on the NCP handle across coordinator shutdown so late
  confirmations cannot complete transmissions from a new coordinator session.
