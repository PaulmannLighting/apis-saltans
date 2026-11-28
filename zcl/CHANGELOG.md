# Changelog

## Unreleased

### Breaking changes

- `groups::GetGroupMembershipResponse::new` is no longer a `const fn` because
  it validates group IDs at runtime. Move calls from constant or static
  initializers into runtime initialization. Use
  `GetGroupMembershipResponse::try_new` to receive the first invalid ID as an
  error. `new` panics on invalid IDs.
