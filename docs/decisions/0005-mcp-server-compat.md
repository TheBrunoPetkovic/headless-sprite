# 0005 — Running existing Aseprite MCP servers

**Context.** Most Aseprite MCP servers drive the `aseprite` binary (`-b`, `--script`,
`--save-as`) and find it through `ASEPRITE_PATH`. Pointing that variable at `hsprite` lets them
run without Aseprite. We test this by running their own test suites, or their tool functions
when their tests mock Aseprite, against `hsprite`. We do not have Aseprite to compare with, so
some choices below are guesses that make real scripts work. Each one is marked as unverified.

**Decision.**

* `file --tag t --save-as out`: frame and layer options given after the last file apply to the
  next `--save-as`. Servers pass them in this order and their tests expect them to apply.
* Saving keeps fully transparent cels (it still trims cels that have visible pixels). Scripts
  create a sprite, save it, reopen it and draw through `app.activeCel`, so the new sprite's
  empty cel has to survive. *Unverified* against Aseprite's own files.
* `Brush` fields can be set (`brush.size = 3`). The API docs don't say either way.
* `HueSaturation`, `BrightnessContrast` and `ConvolutionMatrix` use our own formulas and
  kernels (`crates/hs-draw/src/filters.rs`); kernel names follow the `fromResource` names
  servers pass. *Not pixel-identical* to Aseprite.
* `.jpg` output composites over black at quality 90. *Unverified* against Aseprite.

**Results** (December 2026, `ASEPRITE_PATH=hsprite`):

| Server | What ran | Result |
|--------|----------|--------|
| diivi/aseprite-mcp | its pytest suite (182 tests) | 181 passed, 1 skipped (needs a TrueType font on the test machine) |
| rkdfx/aseprite-mcp | every tool, with pixel checks (its own tests mock Aseprite) | 20 of 20 |

Re-run them after changing the CLI or the Lua API.
