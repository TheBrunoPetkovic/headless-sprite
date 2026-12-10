# 0001 — Use `aseprite-io` for the file format

Status: accepted (2026-12-10)

## Context

hsprite must read every `.aseprite` file and later write files that Aseprite opens without loss.
Writing a parser and writer from the public specification is a few weeks of work.

## What we checked

`aseprite-io` 0.2.0 (MIT OR Apache-2.0, pure Rust, `#![forbid(unsafe_code)]`-compatible API):

- Reads and writes all chunk types in the public spec: layers (normal, group, tilemap), cels
  (raw, compressed, linked, tilemap), cel extra, palettes (old and new), tags, slices with 9-patch
  and pivot, user data with typed properties, tilesets (embedded and external), color profiles,
  external files, legacy masks. Unknown chunks are kept for round-trip.
- Byte-identical round-trip is covered by its own test suite.
- In our tests it loads all 13 files of `aseprite-test-data` (saved by Aseprite 1.2.25) and all
  19 sprites from Aseprite's own test suite, and our renders of the 1.2.25 files match Aseprite's
  exports pixel for pixel (21/21 frames).

Limits:

- The `AsepriteFile` API is a builder: layers and frames can be added but not removed or
  reordered. Header flags can only be read.
- `#[non_exhaustive]` enums need wildcard arms.

## Decision

- `hs-core` depends on `aseprite-io` directly for reading. There is no separate `hs-format` crate
  for now.
- `hs-core::Sprite` is our own editable model. In M3 we write files by converting `Sprite` back to
  `aseprite-io` (building a fresh `AsepriteFile`), and keep the original bytes for unmodified
  saves.
- If the builder API blocks a feature (for example writing header flags for isolated groups),
  we contribute upstream first and fork only if that fails.
