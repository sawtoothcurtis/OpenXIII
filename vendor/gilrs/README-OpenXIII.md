# gilrs 0.11.2, as patched for OpenXIII

This is gilrs 0.11.2 from crates.io (copied on 2026-11-29, licence Apache-2.0 or MIT, see
`Cargo.toml`), modified for OpenXIII. The workspace `Cargo.toml` uses it through
`[patch.crates-io] gilrs = { path = "vendor/gilrs" }`. Search for "OpenXIII" in `src` to find the
changes.

- `src/gamepad.rs`, `Gilrs::next_event_priv`: an event of a gamepad whose data was never created
  (under Wine, a DualShock 4 sent buttons and axes before its Connected event, or without one) no
  longer panics with "index out of bounds": the data of every gamepad the backend knows is created
  first, and an event of an unknown gamepad or axis is skipped.
- `Cargo.toml`: the examples and their dev-dependencies are left out (they are not needed by OpenXIII, and cargo refuses to test a path dependency outside the workspace that has dev-dependencies).
