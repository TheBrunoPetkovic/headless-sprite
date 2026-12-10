# 0004 — Damaged and hostile files

**Context.** Fuzzing the corpus (bit flips, truncation, extreme size fields, garbage) showed
that the file-format crate (`aseprite-io` 0.2) can panic on some damaged files and can try to
allocate whatever a size field says (one case asked for 137 GB and aborted the process).

**Decision.**

* `hs-core` checks the structure of the bytes before parsing (`precheck.rs`, written from the
  published file-format specification): every frame and chunk must fit in the file and hold
  exactly the declared number of chunks, every count and length must fit in its chunk,
  compressed cels/tilemaps/tilesets must not inflate beyond their declared size, canvases are
  limited to 2^28 pixels and decoded images to 1 GiB.
* Parsing runs under `catch_unwind`; a panic becomes a normal "damaged file" error.
* After parsing, the model is validated (parents, cel positions, pixel buffer sizes, tilesets,
  links, tags) so the renderer and editors can rely on it.
* Drawing clips to the image, so huge coordinates from scripts or MCP calls stay cheap, and
  every constructor and resize respects the same pixel limit.

**Verification.** `crates/hs-render/tests/robustness.rs` loads, renders and saves 3,000 damaged
files on every test run (`HS_FUZZ_ROUNDS` for longer runs; 60,000 passed). Malformed inputs
that still reach a panic inside `aseprite-io` are caught; they should be reported upstream.
