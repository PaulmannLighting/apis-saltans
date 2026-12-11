# Changelog

## 0.22.1

- Add an optional live admission check to managed APS reservations. A denied frame releases
  its counter and returns `Error::ApsAdmissionDenied` before the driver receives it.

## 0.22.0

### Breaking changes

- Use Core `0.13`, APS `0.15`, and ZDP `0.15` types in driver and coordinator APIs.

## 0.21.0

### Driver integration

- Drivers can declare ownership of ZDP address discovery and supply associated End Device
  snapshots with an APS reply budget. Drivers with firmware support can accept a request
  handed back by the host.
- Declare the supported radio bands and Basic and Enhanced Network Update capabilities.
  Register delegated handlers with `ActorBuilder::with_delegated_network_updates`. Drivers
  using the legacy Basic Network Update hook can continue to use it without a band declaration.
- Review exhaustive matches on hardware operation and error enums for the new variants.

### Reliability

- Bind managed APS counter reservations to the NCP handle, retaining accepted counters across
  coordinator shutdown until their confirmations arrive.
- Skip queued delegated operations when their network scope ends. Operations already admitted
  to the backend can finish, and the actor discards stale results.
