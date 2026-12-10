//! Generates the `.aseprite` inputs in `corpus/generated/`.
//!
//! The expected outputs for these files are produced by real Aseprite (see `corpus/regen.sh`),
//! never by hand and never by hsprite itself.
//!
//! Run with: `cargo run -p corpus-gen`

use std::path::Path;

use aseprite::{AsepriteFile, BlendMode, CelOptions, ColorMode, LayerOptions, Pixels};

const W: u16 = 16;
const H: u16 = 12;

/// Channel values that hit the edge cases of the blend formulas.
const LEVELS: [u8; 8] = [0, 1, 64, 127, 128, 200, 254, 255];

fn backdrop() -> Pixels {
    let mut data = Vec::new();
    for y in 0..H as usize {
        let a = match y {
            0..=5 => 255,
            6..=8 => 128,
            _ => 40,
        };
        for x in 0..W as usize {
            data.extend([
                LEVELS[(x + y) % 8],
                LEVELS[(x * 3 + y) % 8],
                LEVELS[(x * 5 + y * 2) % 8],
                a,
            ]);
        }
    }
    Pixels::new(data, W, H, ColorMode::Rgba).unwrap()
}

fn source() -> Pixels {
    let mut data = Vec::new();
    for y in 0..H as usize {
        for x in 0..W as usize {
            let a = match x {
                0..=7 => 255,
                8..=11 => 128,
                _ => 64,
            };
            data.extend([
                LEVELS[(x * 7 + y * 3 + 1) % 8],
                LEVELS[(y * 5 + x + 2) % 8],
                LEVELS[(x + y * 7 + 5) % 8],
                a,
            ]);
        }
    }
    Pixels::new(data, W, H, ColorMode::Rgba).unwrap()
}

fn save(f: &AsepriteFile, dir: &Path, name: &str) {
    let mut bytes = Vec::new();
    f.write_to(&mut bytes).unwrap();
    std::fs::write(dir.join(format!("{name}.aseprite")), bytes).unwrap();
    println!("wrote {name}.aseprite");
}

/// One file per blend mode. Frame 0: cel opacity 255, frame 1: 128, frame 2: 37.
fn blend_files(dir: &Path) {
    let modes = [
        ("normal", BlendMode::Normal),
        ("multiply", BlendMode::Multiply),
        ("screen", BlendMode::Screen),
        ("overlay", BlendMode::Overlay),
        ("darken", BlendMode::Darken),
        ("lighten", BlendMode::Lighten),
        ("color-dodge", BlendMode::ColorDodge),
        ("color-burn", BlendMode::ColorBurn),
        ("hard-light", BlendMode::HardLight),
        ("soft-light", BlendMode::SoftLight),
        ("difference", BlendMode::Difference),
        ("exclusion", BlendMode::Exclusion),
        ("hue", BlendMode::Hue),
        ("saturation", BlendMode::Saturation),
        ("color", BlendMode::Color),
        ("luminosity", BlendMode::Luminosity),
        ("addition", BlendMode::Addition),
        ("subtract", BlendMode::Subtract),
        ("divide", BlendMode::Divide),
    ];
    for (name, mode) in modes {
        let mut f = AsepriteFile::new(W, H, ColorMode::Rgba);
        let back = f.add_layer("back");
        let top = f.add_layer_with(
            "top",
            LayerOptions {
                blend_mode: mode,
                ..Default::default()
            },
        );
        for (frame, opacity) in [255u8, 128, 37].into_iter().enumerate() {
            f.add_frame(100);
            f.set_cel(back, frame, backdrop(), 0, 0).unwrap();
            f.set_cel_with(
                top,
                frame,
                CelOptions {
                    pixels: source(),
                    opacity,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        save(&f, dir, &format!("blend-{name}"));
    }
}

/// Layer opacity multiplied with cel opacity.
fn opacity_file(dir: &Path) {
    let mut f = AsepriteFile::new(W, H, ColorMode::Rgba);
    let back = f.add_layer("back");
    let top = f.add_layer_with(
        "top",
        LayerOptions {
            opacity: 200,
            ..Default::default()
        },
    );
    for (frame, opacity) in [255u8, 100].into_iter().enumerate() {
        f.add_frame(100);
        f.set_cel(back, frame, backdrop(), 0, 0).unwrap();
        f.set_cel_with(
            top,
            frame,
            CelOptions {
                pixels: source(),
                opacity,
                ..Default::default()
            },
        )
        .unwrap();
    }
    save(&f, dir, "layer-opacity");
}

/// Three overlapping squares; frames change the cels' z-index.
fn zindex_file(dir: &Path) {
    let square =
        |c: [u8; 4]| Pixels::new((0..36).flat_map(|_| c).collect(), 6, 6, ColorMode::Rgba).unwrap();
    let mut f = AsepriteFile::new(12, 12, ColorMode::Rgba);
    let layers = [f.add_layer("a"), f.add_layer("b"), f.add_layer("c")];
    let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    let z_per_frame: [[i16; 3]; 4] = [[0, 0, 0], [0, 1, 0], [0, 0, -2], [2, 0, 0]];
    for (frame, zs) in z_per_frame.iter().enumerate() {
        f.add_frame(100);
        for (i, layer) in layers.iter().enumerate() {
            f.set_cel_with(
                *layer,
                frame,
                CelOptions {
                    pixels: square(colors[i]),
                    x: (i * 3) as i16,
                    y: (i * 3) as i16,
                    z_index: zs[i],
                    ..Default::default()
                },
            )
            .unwrap();
        }
    }
    save(&f, dir, "z-index");
}

/// Grayscale sprite with a multiply layer.
fn grayscale_file(dir: &Path) {
    let gray = |seed: usize, alpha: u8| {
        let data = (0..W as usize * H as usize)
            .flat_map(|i| [LEVELS[(i * seed + i / W as usize) % 8], alpha])
            .collect();
        Pixels::new(data, W, H, ColorMode::Grayscale).unwrap()
    };
    let mut f = AsepriteFile::new(W, H, ColorMode::Grayscale);
    let back = f.add_layer("back");
    let top = f.add_layer_with(
        "top",
        LayerOptions {
            blend_mode: BlendMode::Multiply,
            opacity: 180,
            ..Default::default()
        },
    );
    f.add_frame(100);
    f.set_cel(back, 0, gray(3, 255), 0, 0).unwrap();
    f.set_cel(top, 0, gray(5, 200), 0, 0).unwrap();
    save(&f, dir, "grayscale-multiply");
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/generated");
    std::fs::create_dir_all(&dir).unwrap();
    blend_files(&dir);
    opacity_file(&dir);
    zindex_file(&dir);
    grayscale_file(&dir);
}
