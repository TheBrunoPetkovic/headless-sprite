# Clean-room policy

headless-sprite is an independent implementation. It is not affiliated with or endorsed by
Igara Studio or the Aseprite project. "Aseprite" is used only to describe file-format and
command-line compatibility.

Aseprite's source code is published under an EULA that allows compiling and modifying it only for
personal use or to contribute to Aseprite, and forbids redistribution. To keep this project's code
independently written, every contributor follows these rules.

## Allowed sources

- The public file-format specification: `docs/ase-file-specs.md` in the Aseprite repository.
- Public user documentation on aseprite.org: the CLI reference and the Lua API reference.
- Black-box behaviour: files created in a legally obtained copy of Aseprite, and the output that
  `aseprite -b` produces for them (stored in `corpus/expected/`).
- Published, general-purpose algorithms and standards (for example the W3C Compositing and
  Blending specification).
- Third-party open-source libraries under compatible licenses (for example `aseprite-io`,
  MIT OR Apache-2.0).

## Not allowed

- Reading, copying, translating or paraphrasing Aseprite source code (anything under `src/` or
  `laf/` of the Aseprite repository), including through search results, AI assistants or snippets
  pasted in issues.
- Disassembling or decompiling Aseprite binaries.
- Copying Aseprite's icons, themes, UI text, logo or name in our branding.

## If you have read Aseprite source code

You can still contribute documentation, tests, corpus files and CI work. Please do not submit code
for the format, rendering, export or scripting crates, and say so in your pull request.

## Pull requests

Every pull request template contains a confirmation that the author followed this policy.
