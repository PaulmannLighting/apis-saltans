# Changelog

## 0.14.0

- Support the Green Power endpoint in `IndividualEndpoint` and continue rejecting the broadcast
  endpoint.
- Update the public Core dependency to `0.12`. Consumers that match on `Endpoint` exhaustively
  must handle `Endpoint::GreenPower`.
