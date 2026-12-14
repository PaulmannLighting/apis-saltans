# Changelog

## Unreleased

### Breaking changes

- Remove `relaxed-view-scene` from your dependency features. View Scene now always rejects
  Color Control field sets that declare 13 bytes but supply only 9. A field set that declares
  and supplies 9 bytes remains valid.

## 0.22.0

### Breaking changes

- `DateCode::new` and `DateCode::date` use Jiff civil dates. Use `DateCode::from_ymd` and
  `DateCode::date_components` to work with Gregorian calendar fields.
  `ParseError::InvalidDate` now carries `InvalidCalendarDate` as its source.
- Construct attribute reports and Write Attributes records at runtime. Their constructors
  validate calendar attributes through Jiff.
- Scene table transition getters return `Option<core::time::Duration>`.
- Use Core `0.13` and APS `0.15` types in ZCL APIs.

## 0.21.0

### Added

- Enable the default-off `relaxed-view-scene` feature to decode successful standard View Scene
  replies whose final Color Control field set declares 13 bytes and supplies exactly 9. The decoder
  preserves the supplied attributes and fills the missing Color Loop Time and Color Temperature
  with explicit unknown values.

### Fixed

- Keep intentionally empty attribute enums compatible with Rust 1.100 Clippy.

## 0.20.0

### Breaking changes

- ZCL remains `no_std` and now requires a global allocator. Remove `alloc` from ZCL dependency
  feature lists and remove obsolete bounded storage settings.
- Write Attributes No Response suppresses default responses and no longer implements
  `ExpectResponse`. Send it through a transmit-only API.
- Attribute request constructors require records. Use the fallible constructors where empty
  lists or invalid records are possible. Read Attributes Structured accepts only read selectors.
- Configure Reporting `attributes()` returns direction-tagged records. Use `configurations()`
  to iterate over records for the command's original direction.
- Use the corrected types for Local Time, DST, Reporting Status, Color Loop Direction, and
  current color temperature attributes.

- `groups::GetGroupMembershipResponse::new` is no longer a `const fn` because
  it validates group IDs at runtime. Move calls from constant or static
  initializers into runtime initialization. Use
  `GetGroupMembershipResponse::try_new` to receive the first invalid ID as an
  error. `new` panics on invalid IDs.

### Added

- Support client-side foundation command discovery and reporting, and preserve long strings,
  collections, bitmap widths, and floating-point values in attribute codecs.
- Decode group and scene names with a peer-specific character decoder when configured. The
  default decoder uses UTF-8.

### Fixed

- Validate reporting requests and replies by direction, datatype, and status. Decode complete
  read and structured-write result lists and reject malformed records or unknown datatype tags.
- Validate group IDs, names, and response payload lengths. Preserve multibyte scene names and
  correct signed thermostat setpoints and fractional scene transition times.
- Correct Color Control command IDs, Basic power source flags and date codes, IAS zone types,
  status-only Get Alarm replies, and OTA wait and activation fields.
