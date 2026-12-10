# apis-saltans

`apis-saltans` is a collection of Rust crates for building Zigbee smart home applications.
It provides protocol building blocks, a coordinator API for managing devices, and a hardware
abstraction layer for connecting to Zigbee hardware.

![logo](logo.png)

## Implementation status

This workspace implements parts of the Zigbee Core specification (document `05-3474-23`, revision
23.2) and the Zigbee Cluster Library specification (document `07-5123-08`, revision 8).

Testing on real Zigbee hardware has verified that devices can be paired and onboarded, endpoints
can be bound, and lights can be controlled. Some features still await hardware testing.

## Usage

This workspace contains multiple crates pertaining to the Zigbee protocol stack:

- [`apis-saltans-aps`](aps): The Zigbee APS layer implementation.
- [`apis-saltans-zcl`](zcl): The Zigbee Cluster Library implementation.
- [`apis-saltans-zdp`](zdp): The Zigbee Device Profile implementation.
- [`apis-saltans-core`](core): The Zigbee core protocol stack implementation.
- [`apis-saltans-coordinator`](coordinator): A Zigbee coordinator API using the actor model.
- [`apis-saltans-hw`](hw): A Zigbee hardware abstraction layer.

Public failure types implement Rust's standard `Error` trait. Errors that retain a lower-level
failure expose it through `Error::source` and support `From` conversion, so applications can use
the `?` operator without discarding the original cause. Channel errors represented only as a
closed-send or closed-receive condition intentionally discard the channel payload.

## Legal

This library is free software and is not affiliated with the Zigbee Alliance.
It may or may not conform to the official specifications of the Zigbee protocol.

## Contribution guidelines

* Format the code with `cargo +nightly fmt`.
* Check the code with `cargo clippy`.
