# Changelog

## 0.13.0

### Breaking changes

- Replace Chrono with Jiff for `Date`, `TimeOfDay`, `UtcTime`, and `Date::weekday()`.
  Convert a Jiff `civil::Time` with `TimeOfDay::from`.
  Convert an instant with `jiff::Timestamp` and an elapsed duration with `jiff::SignedDuration`.
- Call `Type::is_valid_attribute_value` at runtime. Date validation uses Jiff's fallible constructor.

## 0.12.0

### Breaking changes

- `Endpoint` now includes `GreenPower` (`0xf2`). Add an arm for it to exhaustive matches.
- Update exhaustive matches on `types::Type` for the new ZCL datatypes. Corrected bitmap
  tags and the `Uint32` non-value encoding can change the interpretation of existing wire data.
- Boolean, Date, Time of Day, and string decoders reject invalid encodings more strictly.
  Chrono conversions reject unspecified time fields.

### Added

- Support all ZCL bitmap widths, all three floating-point widths, long strings, and the Array,
  Structure, Set, and Bag datatypes. Sets compare by element value and preserve wire order.
- Preserve short string non-values separately from empty strings. Add optional `alloc` support
  for long strings and collections while keeping bounded storage available without `alloc`.

### Fixed

- Correct the manufacturer-specific TLV layout and validate encapsulated TLVs. Encode BDB
  encapsulation values and recognize the shared Zigbee TLV failure statuses in ZDP.
