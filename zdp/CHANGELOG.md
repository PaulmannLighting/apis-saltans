# Changelog

## 0.15.0

### Breaking changes

- Use Core `0.13` and APS `0.15` types in ZDP APIs.

## 0.14.0

### Breaking changes

- ZDP remains `no_std` and now requires a global allocator. Remove `alloc` from ZDP dependency
  feature lists and remove obsolete bounded storage settings.
- Use checked binding endpoints and command-specific local TLVs. Address lookup failure payloads
  now carry the mandatory IEEE and network addresses.

### Added

- Support request-aware decoding of paginated Network Address and IEEE Address responses.
- Add Beacon Survey codecs, capability TLVs for node descriptors, and an explicit decoding
  policy for ambiguous Enhanced Network Update masks.
- Validate mandatory Security Start Key Update TLVs and typed protocol and secret selectors.

### Fixed

- Validate descriptor and table lengths, network update scan selections, notification energy
  counts, and status-specific response layouts. Preserve status and period in unsolicited
  Enhanced Network Update notifications.
- Validate TLVs in their command scope, skip complete unknown extensions, reject truncated
  envelopes, and enforce the duplicate-tag rules.
