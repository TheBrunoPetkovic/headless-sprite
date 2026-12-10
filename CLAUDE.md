# Notes for AI agents working on this repo

- Read PLAN.md and ROADMAP.md first. Work on the current milestone only.
- **Clean room:** never read, fetch, or paste Aseprite source code (github.com/aseprite/aseprite `src/`).
  Allowed references: `docs/ase-file-specs.md`, aseprite.org docs (CLI, Lua API), and outputs in `corpus/expected/`.
- Rendering must be pixel-identical to the golden corpus. Never "fix" a test by editing expected outputs;
  they are regenerated only by `corpus/regen.sh` with real Aseprite.
- No `unsafe` in our crates. Parser must not panic on any input (fuzzed).
- Keep `hs-core` independent of CLI, MCP and Lua (it uses `aseprite-io` only for loading and saving).
- Lua API names and behaviour come from the public API docs (aseprite.org/api); docs/lua.md lists what
  exists and a test keeps it honest.
- Golden-test inputs come from `cargo run -p corpus-gen`; expected outputs only from `corpus/regen.sh`.
- Before committing: `cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test --all`.
