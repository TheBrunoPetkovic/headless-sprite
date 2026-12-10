# headless-sprite — plan

> Radni naziv. Headless engine za pixel art koji čita i piše `.aseprite` datoteke, izvozi sprite sheetove i
> daje AI agentima MCP server — bez instaliranog Asepritea, kao jedan Rust binary.

## 1. Problem

Danas svaki alat koji automatizira `.aseprite` datoteke (CI pipelineovi za igre, i desetak MCP servera za
AI pixel art) zapravo poziva pravi Aseprite u batch načinu (`aseprite -b --script ...`) i traži da je
instaliran (`ASEPRITE_PATH`). To znači:

- plaćena licenca ili kompajliranje iz source-available koda na svakom stroju i CI runneru,
- nema službenog Docker imagea, spor start, ovisnost o GUI toolkitu,
- agenti ne mogu raditi u čistom sandboxu.

## 2. Cilj

Jedan statički binary (`hsprite`) koji:

1. **Čita i piše `.aseprite`/`.ase`** bajt-kompatibilno s Asepriteom (otvara se u Asepriteu bez gubitka).
2. **Renderira pixel-identično** Asepriteu (slojevi, grupe, 19 blend modeova, opacity, indexed boje, tilemapovi).
3. **Je drop-in za `aseprite -b`**: podržava isti skup CLI flagova (`--sheet`, `--data`, `--split-tags`, ...),
   tako da postojeći pipelineovi i MCP serveri rade samo promjenom putanje.
4. **Ima ugrađen MCP server** (`hsprite mcp`) s alatima dizajniranim za agente.
5. **Izvršava Lua skripte** s podskupom Aseprite Lua API-ja (`app`, `Sprite`, `Layer`, `Cel`, `Image`, ...).
6. Kasnije: **WASM (npm) i Python** paketi iz istog koda.

### Ne-ciljevi

- GUI / editor (za to postoji Aseprite — mi smo komplement, ne zamjena za crtanje rukom).
- 100 % Lua API-ja: `Dialog`, `Editor`, `Window`, eventi i sve UI-vezano se ne implementira.
- Kopiranje ikakvog Aseprite koda, ikona ili imena.

## 3. Clean-room pravila (obavezno)

Aseprite je *source-available* pod EULA-om koja dopušta kompajliranje i mijenjanje koda samo za osobnu
upotrebu ili doprinos projektu, i zabranjuje redistribuciju. Zato:

| Smije se | Ne smije se |
|---|---|
| Javna specifikacija formata (`docs/ase-file-specs.md`) | Čitati ili kopirati C++ kod Asepritea |
| Javna CLI i Lua API dokumentacija (aseprite.org) | Kopirati ikone, UI tekstove, brending |
| Black-box testiranje: datoteke napravljene u Asepriteu + njegov izlaz kao "golden" referenca | Koristiti "Aseprite" u imenu projekta ili logu |
| Opisna upotreba ("compatible with .aseprite files") | Disassembliranje binaryja |

Svaki contributor potvrđuje u PR templateu da nije gledao Aseprite source. Detalji idu u `CLEANROOM.md`.
(Ovo nije pravni savjet; prije v1.0 vrijedi kratka konzultacija.)

## 4. Arhitektura

Cargo workspace, licenca **MIT OR Apache-2.0** (standard u Rust ekosustavu, ne odbija firme).

```
headless-sprite/
├── crates/
│   ├── hs-format/   # .ase parse + write (chunkovi, zlib, round-trip)
│   ├── hs-core/     # model dokumenta: Sprite, Layer stablo, Frame, Cel, Tag, Slice, Tileset, Palette, UserData
│   ├── hs-render/   # kompozitor: blend modeovi, opacity, grupe, indexed→RGBA, tilemapovi, scale
│   ├── hs-draw/     # crtanje: pixel, linija, rect, elipsa, fill, brushevi, outline, replace color,
│   │                #   transformacije, color mode konverzija, dithering
│   ├── hs-export/   # PNG/GIF/APNG, sprite sheetovi + packer, JSON (json-hash/json-array), split-*
│   ├── hs-script/   # Lua 5.4 (mlua, vendored) + Aseprite-kompatibilni API podskup
│   ├── hs-mcp/      # MCP server (rmcp, stdio)
│   └── hs-cli/      # binary `hsprite`: aseprite-kompatibilni flagovi + moderne podnaredbe
├── corpus/          # golden testovi: *.aseprite + očekivani PNG/JSON iz pravog Asepritea
├── fuzz/            # cargo-fuzz za parser
└── docs/
```

Ključne odluke:

- **Format sloj**: u M0 procijeniti crate `aseprite-io` (MIT/Apache, čita i piše, round-trip).
  Ako pokriva sve chunkove → dependency; ako ne → fork ili vlastiti parser po specifikaciji.
  **Odlučeno:** dependency, bez zasebnog `hs-format` cratea (`docs/decisions/0001-format.md`).
- **Model ≠ format**: `hs-core` je čisti model s operacijama; format je samo serijalizacija.
  Tako MCP, Lua i CLI dijele iste operacije.
- **Render je deterministički i bez GPU-a** (CPU, `u8` RGBA). Pixel-art slike su male; brzina dolazi od
  izbjegavanja startupa, ne od GPU-a.
- **Lua**: `mlua` s `lua54` + `vendored` — Lua se kompajlira u binary, i dalje jedan file.
  Za WASM build skripting je iza feature flaga i isključen.
- **MCP**: službeni Rust SDK `rmcp` (stdio transport).
- **Bez `unsafe`** izvan dependencyja; parser je fuzzan.

## 5. Kompatibilnost s CLI-jem

`hsprite` prihvaća Asepriteove flagove u istom redoslijedu i semantici (stateful: flag se odnosi na
sljedeću datoteku), pa radi `alias aseprite=hsprite` za batch upotrebu.

| Grupa | Flagovi | Milestone |
|---|---|---|
| Osnovno | `-b`, `--version`, `--help`, `--save-as`, `--scale`, `--oneframe` | M1 |
| Inspekcija | `--list-layers`, `--list-layer-hierarchy`, `--list-tags`, `--list-slices` | M1 |
| Filtriranje | `--layer`, `--ignore-layer`, `--all-layers`, `--tag`, `--frame-range`, `--ignore-empty` | M1–M2 |
| Sheetovi | `--sheet`, `--data`, `--format`, `--sheet-type`, `--sheet-width/height/columns/rows`, `--sheet-pack`, `--*-padding`, `--extrude`, `--merge-duplicates`, `--filename-format`, `--tagname-format` | M2 |
| Split / crop | `--split-layers`, `--split-tags`, `--split-slices`, `--split-grid`, `--trim`, `--trim-sprite`, `--trim-by-grid`, `--crop`, `--slice` | M2 |
| Boje | `--palette`, `--color-mode`, `--dithering-algorithm`, `--dithering-matrix` | M3 |
| Skripte | `--script`, `--script-param` | M5 |
| Tilemapovi | `--export-tileset` | M6 |
| Ne podržavamo | `--shell` (kasnije možda), `--noinapp`, `--debug` (no-op) | — |

Plus moderne podnaredbe: `hsprite info|render|sheet|new|mcp|lint|diff`, sve s `--json` izlazom.

## 6. MCP alati (prvi skup)

Dizajnirani za agente koji ne vide ekran — svaka promjena se može provjeriti.

| Alat | Što radi |
|---|---|
| `sprite_new` / `sprite_open` / `sprite_save` | Kreiraj, otvori, spremi `.aseprite` |
| `sprite_info` | Dimenzije, color mode, slojevi, frameovi, tagovi, paleta (JSON) |
| `layer_add` / `frame_add` / `tag_set` | Struktura |
| `draw_pixel_map` | Crtanje kroz tekstualnu mrežu znakova + legendu boja (agentima najprirodnije) |
| `get_pixel_map` | Obrnuto: cel → mreža znakova, za čitanje vlastitog rada |
| `draw_shapes` | Batch: pixel, line, rect, ellipse, fill, outline |
| `palette_set` / `palette_from_image` | Paleta |
| `render_preview` | Vraća PNG (scaled) kao sliku — agent vidi rezultat |
| `export` | PNG / GIF / sheet + JSON, isti parametri kao CLI |
| `lint` | Provjere: boje izvan palete, osamljeni pikseli, prazni frameovi, loop animacije |
| `diff` | Razlika dva cela/framea (maska + broj piksela) |
| `run_lua` | Izvrši Lua skriptu (iza zastavice `--allow-scripts`) |

## 7. Testiranje

1. **Golden korpus** (najvažnije): ~50 malih `.aseprite` datoteka koje pokrivaju svaku značajku
   (svaki blend mode, grupe, linked celovi, indexed, grayscale, tagovi, slices, 9-patch, tilemapovi, user data).
   Za svaku: izlaz pravog `aseprite -b` (PNG po frameu, sheet + JSON) spremljen u `corpus/expected/`.
   Test: naš izlaz mora biti **pixel-identičan** (tolerancija 0; iznimke dokumentirane).
2. **Round-trip**: read → write → read daje isti model; gdje je moguće i iste bajtove.
3. **Otvaranje u Asepriteu**: ručna provjera za datoteke koje mi zapišemo (checklist prije releasea).
4. **Fuzzing** parsera (`cargo-fuzz`) u CI-ju, noćno.
5. **Compat matrica**: skripta generira tablicu "flag / Lua funkcija → podržano" u README.
6. **Benchmark** vs `aseprite -b`: cold start, export 100 datoteka, veličina binaryja.

Za golden korpus treba legalna kopija Asepritea (Steam/itch, ~20 $) na tvom Macu — to je jedini put kad
se pravi Aseprite koristi, i to samo kao crna kutija.

## 8. Rizici

| Rizik | Ublažavanje |
|---|---|
| Blend modeovi nisu pixel-identični (zaokruživanje) | Golden testovi od prvog dana; po modu iteriraj dok diff = 0 |
| Lua API je velik | Prioritet po tome što stvarno koriste postojeći MCP serveri (izmjeriti njihove skripte) |
| Format se mijenja s novim verzijama | Nepoznate chunkove čuvati netaknute (opaque passthrough) pri pisanju |
| Žig / pravni | Neutralno ime, clean-room dokument, bez Aseprite brendinga |
| Scope creep (crtanje, filteri, efekti) | Sve što nije u roadmapu ide u "Later"; v1.0 = export + edit + MCP + Lua podskup |
| Netko objavi isto prije nas | M2 (export) je već koristan sam za sebe — objaviti v0.1 čim prođe korpus |

## 9. Kako mjerimo uspjeh

- v0.1: korpus 100 % pixel-identičan za read/render/sheet; `hsprite` < 10 MB; cold start < 20 ms.
- v0.2: agent nacrta i animira lika kroz MCP bez Asepritea; demo GIF u README.
- v0.3: barem 2 postojeća Aseprite MCP servera rade nepromijenjena uz `ASEPRITE_PATH=hsprite`.
- Zvjezdice: 1k nakon launcha v0.2, 5k do v1.0 (cilj, ne obećanje).
