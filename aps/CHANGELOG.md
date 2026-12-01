# Changelog

## 0.15.0

- Update the public Core dependency to `0.13` for the Jiff migration.

## 0.14.0

- Support the Green Power endpoint in `IndividualEndpoint` and continue rejecting the broadcast
  endpoint.
- Update the public Core dependency to `0.12`. Consumers that match on `Endpoint` exhaustively
  must handle `Endpoint::GreenPower`.
