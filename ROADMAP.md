# headless-sprite — roadmap

Procjene pretpostavljaju jednog developera uz AI pomoć, part-time (~15–20 h tjedno).
Svaki milestone ima **izlazni kriterij** — ne ide se dalje dok nije ispunjen.

```
Tjedan:  1    2    3    4    5    6    7    8    9   10   11   12   13
M0       ███
M1            ████████
M2                      ██████  → v0.1 (prvi javni release)
M3                            ██████████
M4                                      ██████  → v0.2 (MCP launch)
M5                                            ██████████████  → v0.3 (drop-in)
M6                                                          ████████████  → v1.0
```

---

## M0 — Temelji (tjedan 1)

- [ ] GitHub repo *(na tebi)*
- [x] Cargo workspace: `hs-core`, `hs-render`, `hs-export`, `hs-cli`, `tools/corpus-gen`
- [x] Licenca MIT OR Apache-2.0, `CLEANROOM.md`, PR template s clean-room potvrdom
- [x] CI: `cargo fmt`, `clippy -D warnings`, testovi na Linux/macOS/Windows, MSRV 1.88 (aseprite-io koristi let chains)
- [ ] Rezervirati ime na crates.io (kad se odluči konačno ime)
- [x] **Spike**: `aseprite-io` učitava 32 stvarne datoteke → dependency (`docs/decisions/0001-format.md`)
- [x] **Golden korpus v0**: 13 datoteka s izlazom iz Asepritea 1.2.25 + 19 sprajtova iz Asepriteovih testova
- [x] `tools/corpus-gen` (22 datoteke: svih 19 blend modeova × 3 opacityja, opacity, z-index, grayscale)
      + `corpus/regen.sh`
- [ ] **Pokrenuti `corpus/regen.sh` s pravim Asepriteom** *(na tebi — treba licenca)*
- [x] Test harness: `cargo test` uspoređuje izlaz s Asepriteovim sheetovima piksel po piksel

**Izlaz:** CI zelen, korpus postoji, odluka o format sloju zapisana u `docs/decisions/0001-format.md`. ✅ (osim repoa i regen.sh)

## M1 — Čitanje i render (tjedni 2–3)

- [x] Parser svih chunkova (preko `aseprite-io`)
- [x] `hs-core` model + konverzija iz formata
- [x] Kompozitor: svih 19 blend modeova, layer/cel opacity, grupe, z-index, skriveni slojevi,
      indexed i grayscale → RGBA, transparent index, tilemapovi
- [ ] Potvrditi blend modeove, opacity, z-index i izolirane grupe na golden korpusu (čeka regen.sh)
- [ ] Pixel ratio (nekvadratni pikseli) u exportu
- [x] CLI: `-b`, `--save-as out.png` (frame po datoteci, `{frame}` u imenu), `--scale`, `--oneframe`,
      `--layer`, `--ignore-layer`, `--all-layers`, `--list-layers`, `--list-layer-hierarchy`, `--list-tags`, `--list-slices`
      (+ `--split-layers`, `--tag`, `--frame-range`, `--ignore-empty`, `--filename-format`)
- [x] `hsprite info file.aseprite --json` i `hsprite render`
- [ ] Fuzzing parsera (`cargo-fuzz`)

**Izlaz:** svaki frame svake datoteke u korpusu pixel-identičan; parser 1 h fuzzan bez panica.

## M2 — Sprite sheetovi i JSON → **v0.1** (tjedni 4–5)

- [x] `--sheet` s tipovima horizontal, vertical, rows, columns, packed (shelf packer)
- [x] `--data` u `json-hash` i `json-array`, polja identična Asepriteovim (frames, meta, frameTags, layers, slices) — potvrđeno na 1.2.25 korpusu
- [x] Padding (`--border/shape/inner-padding`), `--extrude`, `--merge-duplicates`, `--ignore-empty`
- [x] `--trim`, `--trim-sprite`, `--crop`, `--slice`
- [x] `--trim-by-grid`
- [x] `--split-layers`, `--split-tags`, `--split-slices`, `--filename-format`
- [x] `--split-grid`, `--tagname-format`
- [x] GIF izvoz animacije (trajanje po frameu)
- [x] APNG (`.apng`); GIF/APNG poštuju smjer taga (reverse/ping-pong)
- [x] `hsprite sheet` podnaredba (prijateljskije opcije, isti engine)
- [ ] Potvrditi layout opcije na golden korpusu (`regen.sh` → `expected/layout`)
- [ ] Benchmark vs `aseprite -b`, Docker image (`FROM scratch`), Homebrew tap, prebuilt binaryji (cargo-dist)

**Izlaz:** sheet + JSON identični za cijeli korpus.
**Release v0.1** — "Export .aseprite files in CI without Aseprite". Objava: r/gamedev, r/rust, r/PixelArt,
This Week in Rust, Show HN.

## M3 — Pisanje i uređivanje (tjedni 5–7)

- [x] Writer: model → `.aseprite`; round-trip testovi (53 datoteke: model isti, drugi zapis bajt-identičan)
- [ ] Ručna provjera otvaranja zapisanih datoteka u Asepriteu *(treba Aseprite)*
- [x] Operacije u `hs-core`: dodaj/makni/premjesti sloj, frame, cel; linked celovi; tagovi; slices; skaliranje, crop, flip
- [x] `hs-draw`: pixel, linija (Bresenham), rect, elipsa, flood fill (contiguous/global, tolerancija),
      kvadratni brush, outline, replace color, rotacija
- [ ] Pixel-perfect potezi, simetrija, okrugli brushevi
- [x] Color mode konverzija + dithering (none / ordered bayer 2/4/8), `--palette`, `--color-mode`, `--dithering-*`
- [x] Indeksirani PNG za indexed sprajtove (`"format": "I8"`, potvrđeno na 1.2.25 korpusu)
- [x] Učitavanje paleta (`.gpl`, `.pal`, `.hex`, PNG, `.aseprite`)

**Izlaz:** datoteke koje zapišemo otvaraju se u Asepriteu bez upozorenja i izgledaju isto.

## M4 — MCP server → **v0.2** (tjedni 7–8)

- [x] `hsprite mcp` (rmcp, stdio) s alatima iz PLAN.md §6 (bez `run_lua` — dolazi s M5)
- [x] Format pixel mape (znakovna mreža + legenda) — dokumentiran u `docs/mcp.md`, isti za čitanje i pisanje
- [x] `render_preview` vraća sliku; `lint` i `diff` za samoprovjeru agenta
- [x] Upute za Claude Code / Codex / Cursor (`claude mcp add hsprite -- hsprite mcp`)
- [x] Demo: skripta preko MCP-a nacrta i animira lika u 16×16 → GIF u README (`examples/mcp-demo.py`)
- [ ] Demo s pravim agentom (snimka) i objava u MCP registre

**Izlaz:** demo radi end-to-end na čistom stroju bez Asepritea.
**Release v0.2** — "Pixel art for AI agents, zero installs". Objava + prijava u MCP registre i awesome-mcp liste.

## M5 — Lua kompatibilnost → **v0.3** (tjedni 8–11)

- [x] Prikupiti Lua skripte koje generiraju postojeći Aseprite MCP serveri → lista API-ja po učestalosti
      (4 servera; najčešće: `app.activeSprite`, `saveAs`, `app.transaction`, `Point`, `Color`, `cel.image`, `newCel`, `useTool`)
- [x] `mlua` (lua54, vendored); `app`, `app.sprite`, `app.open`, `Sprite()`, `Layer`, `Cel`, `Image`,
      `Frame`, `Tag`, `Palette`, `Color`, `Point`, `Rectangle`, `Size`, `Selection`, `app.command` (podskup),
      `app.useTool` (pencil, line, rectangle, ellipse, paint_bucket), `app.transaction`, `json`
- [x] `--script`, `--script-param` (`app.params`); MCP `run_lua` iza `hsprite mcp --allow-scripts`
- [x] Compat matrica u `docs/lua.md`, provjerava je test (`api_doc.rs`)
- [x] Test: tokovi u stilu postojećih MCP servera (`--batch file --script`, korak po korak) — `lua_compat.rs`
- [ ] Pokrenuti test-suiteove postojećih MCP servera s `ASEPRITE_PATH=hsprite` (treba odobrenje za pokretanje tuđeg koda)

**Izlaz:** compat matrica u README, postojeći serveri rade nepromijenjeni.
**Release v0.3** — "Drop-in replacement for aseprite -b".

## M6 — Tilemapovi, WASM, Python → **v1.0** (tjedni 11–13)

- [x] Tilemap slojevi i tilesetovi (flipovi u renderu, `--export-tileset`) — potvrda protiv Asepritea čeka `regen.sh`
- [x] `hs-wasm` (wasm-bindgen; CI gradi za wasm32) — [ ] npm objava i web demo stranica
- [x] `hs-py` (PyO3 + maturin, abi3 wheel; CI gradi i testira na Linux/macOS/Windows)
- [x] Dokumentacija (mdBook u `book/`) — [ ] stabilni API crateova, semver, objava na crates.io/PyPI/npm

**Izlaz:** korpus v1 (~50 datoteka) 100 % zelen na svim targetima.
**Release v1.0.**

---

## Kasnije (namjerno izvan v1.0)

- Interaktivni `--shell` REPL
- Pomoćnici za animaciju (interpolacija, onion skin render za agente)
- Paleta iz referentne slike, automatsko shading po rampi
- Godot / Bevy / Unity importer pluginovi koji koriste `hs-format`
- Server mod (HTTP) za batch export

## Prvi koraci (ovaj tjedan)

1. Kupiti ili instalirati Aseprite (Steam/itch) — samo za golden korpus.
2. Instalirati Rust (`rustup`) ako već nije.
3. Odlučiti konačno ime → provjeriti GitHub, crates.io, npm, PyPI.
4. Napraviti repo i pokrenuti M0 (mogu odmah postaviti workspace i CI).
