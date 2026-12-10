//! Sprite-sheet layout and composition (`--sheet`, `--sheet-type`, paddings, trim, extrude, …).
//!
//! Layout rules follow the public CLI documentation. Exact positions are not part of the
//! contract (consumers read them from the JSON data), but grid layouts are expected to match
//! Aseprite; see `docs/decisions/0003-sprite-sheets.md`.

use hs_render::RgbaImage;

/// How frames are arranged in the sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetType {
    /// One row, left to right (the CLI default).
    #[default]
    Horizontal,
    /// One column, top to bottom.
    Vertical,
    /// Left to right, wrapping into rows.
    Rows,
    /// Top to bottom, wrapping into columns.
    Columns,
    /// Tightly packed, positions chosen by a rectangle packer.
    Packed,
}

impl SheetType {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "horizontal" => Self::Horizontal,
            "vertical" => Self::Vertical,
            "rows" => Self::Rows,
            "columns" => Self::Columns,
            "packed" => Self::Packed,
            _ => return None,
        })
    }
}

/// Options that shape the sheet.
#[derive(Clone, Debug, Default)]
pub struct SheetOptions {
    pub sheet_type: SheetType,
    /// Fixed sheet width in pixels (0 = automatic).
    pub width: u32,
    /// Fixed sheet height in pixels (0 = automatic).
    pub height: u32,
    /// Number of columns for `rows` (0 = automatic).
    pub columns: u32,
    /// Number of rows for `columns` (0 = automatic).
    pub rows: u32,
    /// Empty space around the whole sheet.
    pub border_padding: u32,
    /// Empty space between frames.
    pub shape_padding: u32,
    /// Empty space inside each frame's cell, around the image.
    pub inner_padding: u32,
    /// Repeat each image's edge pixels one pixel outward.
    pub extrude: bool,
    /// Store identical images once.
    pub merge_duplicates: bool,
    /// Remove transparent borders from each image.
    pub trim: bool,
    /// Ignore fully transparent images.
    pub ignore_empty: bool,
}

/// An image to place in the sheet, with its metadata for the JSON file.
#[derive(Clone, Debug)]
pub struct SheetItem {
    /// Full image (sprite canvas size, already scaled).
    pub image: RgbaImage,
    pub filename: String,
    pub duration: u32,
    /// When `image` is a crop of a larger canvas (`--trim-sprite`, `--crop`): the crop's
    /// position and the canvas size, so the JSON reports them like a trim.
    pub canvas: Option<((i32, i32), (u32, u32))>,
}

impl SheetItem {
    pub fn new(image: RgbaImage, filename: impl Into<String>, duration: u32) -> Self {
        Self {
            image,
            filename: filename.into(),
            duration,
            canvas: None,
        }
    }
}

/// Pixel rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Where one item ended up.
#[derive(Clone, Debug)]
pub struct PlacedFrame {
    pub filename: String,
    pub duration: u32,
    /// Rectangle in the sheet (`frame` in the JSON), including inner padding.
    pub frame: Rect,
    pub trimmed: bool,
    /// Part of the source image that the frame shows (`spriteSourceSize`).
    pub sprite_source: Rect,
    /// Size of the source image (`sourceSize`).
    pub source_size: (u32, u32),
}

/// The composed sheet and the frames placed on it.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub image: RgbaImage,
    pub frames: Vec<PlacedFrame>,
}

/// One distinct image to place (after trimming and merging).
struct Cell {
    image: RgbaImage,
    /// Size of the cell including inner padding and extrusion.
    w: u32,
    h: u32,
}

/// Lays out and composes the sheet.
pub fn build_sheet(items: &[SheetItem], opts: &SheetOptions) -> Sheet {
    let inner = opts.inner_padding;
    let ext = u32::from(opts.extrude);

    // 1. Trim, drop empties, merge duplicates.
    let mut cells: Vec<Cell> = Vec::new();
    let mut frames: Vec<(usize, PlacedFrame)> = Vec::new();
    for item in items {
        let (iw, ih) = (item.image.width, item.image.height);
        let bounds = item.image.opaque_bounds();
        if opts.ignore_empty && bounds.is_none() {
            continue;
        }
        let (source, trimmed) = if opts.trim {
            // TODO(corpus): confirm how Aseprite represents a trimmed empty frame.
            let (x, y, w, h) = bounds.unwrap_or((0, 0, 1, 1));
            (
                Rect {
                    x: x as i32,
                    y: y as i32,
                    w,
                    h,
                },
                (w, h) != (iw, ih),
            )
        } else {
            (
                Rect {
                    x: 0,
                    y: 0,
                    w: iw,
                    h: ih,
                },
                false,
            )
        };
        let image = if trimmed {
            item.image.crop(source.x, source.y, source.w, source.h)
        } else {
            item.image.clone()
        };
        let (mut source, mut trimmed, mut source_size) = (source, trimmed, (iw, ih));
        if let Some(((ox, oy), size)) = item.canvas {
            source.x += ox;
            source.y += oy;
            trimmed |= size != (iw, ih);
            source_size = size;
        }
        let existing = if opts.merge_duplicates {
            cells.iter().position(|c| c.image == image)
        } else {
            None
        };
        let cell = existing.unwrap_or_else(|| {
            cells.push(Cell {
                w: image.width + 2 * (inner + ext),
                h: image.height + 2 * (inner + ext),
                image,
            });
            cells.len() - 1
        });
        frames.push((
            cell,
            PlacedFrame {
                filename: item.filename.clone(),
                duration: item.duration,
                frame: Rect::default(),
                trimmed,
                sprite_source: source,
                source_size,
            },
        ));
    }

    // 2. Positions of each distinct cell.
    let positions = layout(&cells, opts);
    let (sheet_w, sheet_h) = sheet_size(&cells, &positions, opts);

    // 3. Compose.
    let mut image = RgbaImage::new(sheet_w, sheet_h);
    for (cell, &(x, y)) in cells.iter().zip(&positions) {
        let ox = x + ext + inner;
        let oy = y + ext + inner;
        blit(&mut image, &cell.image, ox, oy);
        if opts.extrude {
            extrude(&mut image, &cell.image, ox, oy);
        }
    }

    let frames = frames
        .into_iter()
        .map(|(cell, mut f)| {
            let (x, y) = positions[cell];
            let c = &cells[cell];
            f.frame = Rect {
                x: (x + ext) as i32,
                y: (y + ext) as i32,
                w: c.w - 2 * ext,
                h: c.h - 2 * ext,
            };
            f
        })
        .collect();

    Sheet { image, frames }
}

fn layout(cells: &[Cell], opts: &SheetOptions) -> Vec<(u32, u32)> {
    let border = opts.border_padding;
    let gap = opts.shape_padding;
    let n = cells.len();
    if n == 0 {
        return Vec::new();
    }
    let max_w = cells.iter().map(|c| c.w).max().unwrap_or(0);
    let max_h = cells.iter().map(|c| c.h).max().unwrap_or(0);
    match opts.sheet_type {
        SheetType::Horizontal => {
            let mut x = border;
            cells
                .iter()
                .map(|c| {
                    let p = (x, border);
                    x += c.w + gap;
                    p
                })
                .collect()
        }
        SheetType::Vertical => {
            let mut y = border;
            cells
                .iter()
                .map(|c| {
                    let p = (border, y);
                    y += c.h + gap;
                    p
                })
                .collect()
        }
        SheetType::Rows => {
            let cols = grid_count(opts.columns, opts.width, max_w, border, gap, n);
            (0..n)
                .map(|i| {
                    let (c, r) = (i as u32 % cols, i as u32 / cols);
                    (border + c * (max_w + gap), border + r * (max_h + gap))
                })
                .collect()
        }
        SheetType::Columns => {
            let rows = grid_count(opts.rows, opts.height, max_h, border, gap, n);
            (0..n)
                .map(|i| {
                    let (r, c) = (i as u32 % rows, i as u32 / rows);
                    (border + c * (max_w + gap), border + r * (max_h + gap))
                })
                .collect()
        }
        SheetType::Packed => pack(cells, opts),
    }
}

/// Number of cells per row (or column) for grid layouts.
fn grid_count(explicit: u32, extent: u32, cell: u32, border: u32, gap: u32, n: usize) -> u32 {
    if explicit > 0 {
        return explicit;
    }
    if extent > 0 && cell > 0 {
        let usable = extent.saturating_sub(2 * border) + gap;
        return (usable / (cell + gap)).max(1);
    }
    // TODO(corpus): confirm Aseprite's automatic grid size.
    ((n as f64).sqrt().ceil() as u32).max(1)
}

/// Shelf packer: tallest cells first, rows as wide as needed for a roughly square sheet.
fn pack(cells: &[Cell], opts: &SheetOptions) -> Vec<(u32, u32)> {
    let border = opts.border_padding;
    let gap = opts.shape_padding;
    let area: u64 = cells
        .iter()
        .map(|c| (c.w + gap) as u64 * (c.h + gap) as u64)
        .sum();
    let max_w = cells.iter().map(|c| c.w).max().unwrap_or(1);
    let target = if opts.width > 0 {
        opts.width.saturating_sub(2 * border)
    } else {
        ((area as f64).sqrt().ceil() as u32).max(max_w)
    };

    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by(|&a, &b| {
        cells[b]
            .h
            .cmp(&cells[a].h)
            .then(cells[b].w.cmp(&cells[a].w))
            .then(a.cmp(&b))
    });
    let mut pos = vec![(0, 0); cells.len()];
    let (mut x, mut y, mut shelf_h) = (0u32, 0u32, 0u32);
    for i in order {
        let c = &cells[i];
        if x > 0 && x + c.w > target {
            x = 0;
            y += shelf_h + gap;
            shelf_h = 0;
        }
        pos[i] = (border + x, border + y);
        x += c.w + gap;
        shelf_h = shelf_h.max(c.h);
    }
    pos
}

fn sheet_size(cells: &[Cell], pos: &[(u32, u32)], opts: &SheetOptions) -> (u32, u32) {
    let border = opts.border_padding;
    let mut w = 0;
    let mut h = 0;
    for (c, &(x, y)) in cells.iter().zip(pos) {
        w = w.max(x + c.w);
        h = h.max(y + c.h);
    }
    if cells.is_empty() {
        (w, h) = (1, 1);
    } else {
        w += border;
        h += border;
    }
    // A fixed size grows the sheet but never crops it.
    (w.max(opts.width), h.max(opts.height))
}

fn blit(dst: &mut RgbaImage, src: &RgbaImage, x: u32, y: u32) {
    for v in 0..src.height {
        for u in 0..src.width {
            let (dx, dy) = (x + u, y + v);
            if dx < dst.width && dy < dst.height {
                dst.put(dx, dy, src.get(u, v));
            }
        }
    }
}

/// Copies the outermost pixels of `src` (placed at x, y) one pixel outward, corners included.
fn extrude(dst: &mut RgbaImage, src: &RgbaImage, x: u32, y: u32) {
    if src.width == 0 || src.height == 0 {
        return;
    }
    let (w, h) = (src.width as i64, src.height as i64);
    for v in -1..=h {
        for u in -1..=w {
            if (0..w).contains(&u) && (0..h).contains(&v) {
                continue;
            }
            let c = src.get(u.clamp(0, w - 1) as u32, v.clamp(0, h - 1) as u32);
            let (dx, dy) = (x as i64 + u, y as i64 + v);
            if dx >= 0 && dy >= 0 && (dx as u32) < dst.width && (dy as u32) < dst.height {
                dst.put(dx as u32, dy as u32, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use hs_core::Rgba;

    use super::*;

    fn item(w: u32, h: u32, name: &str, paint: &[(u32, u32)]) -> SheetItem {
        let mut image = RgbaImage::new(w, h);
        for &(x, y) in paint {
            image.put(x, y, Rgba::new(255, 0, 0, 255));
        }
        SheetItem::new(image, name, 100)
    }

    #[test]
    fn horizontal_default() {
        let items = [item(4, 3, "a", &[(0, 0)]), item(4, 3, "b", &[(1, 1)])];
        let s = build_sheet(&items, &SheetOptions::default());
        assert_eq!((s.image.width, s.image.height), (8, 3));
        assert_eq!(
            s.frames[1].frame,
            Rect {
                x: 4,
                y: 0,
                w: 4,
                h: 3
            }
        );
        assert_eq!(s.image.get(5, 1).a, 255);
    }

    #[test]
    fn rows_with_padding() {
        let items: Vec<_> = (0..5).map(|i| item(2, 2, &i.to_string(), &[])).collect();
        let opts = SheetOptions {
            sheet_type: SheetType::Rows,
            columns: 2,
            border_padding: 1,
            shape_padding: 1,
            ..Default::default()
        };
        let s = build_sheet(&items, &opts);
        assert_eq!(
            s.frames[3].frame,
            Rect {
                x: 4,
                y: 4,
                w: 2,
                h: 2
            }
        );
        assert_eq!((s.image.width, s.image.height), (7, 10));
    }

    #[test]
    fn trim_and_merge() {
        let items = [
            item(5, 5, "a", &[(2, 2), (3, 3)]),
            item(5, 5, "b", &[(1, 1), (2, 2)]),
        ];
        let opts = SheetOptions {
            trim: true,
            merge_duplicates: true,
            ..Default::default()
        };
        let s = build_sheet(&items, &opts);
        assert!(s.frames[0].trimmed);
        assert_eq!(
            s.frames[0].sprite_source,
            Rect {
                x: 2,
                y: 2,
                w: 2,
                h: 2
            }
        );
        assert_eq!(
            s.frames[1].sprite_source,
            Rect {
                x: 1,
                y: 1,
                w: 2,
                h: 2
            }
        );
        assert_eq!(
            s.frames[0].frame, s.frames[1].frame,
            "same pixels share a cell"
        );
        assert_eq!((s.image.width, s.image.height), (2, 2));
    }

    #[test]
    fn ignore_empty() {
        let items = [item(2, 2, "a", &[]), item(2, 2, "b", &[(0, 0)])];
        let opts = SheetOptions {
            ignore_empty: true,
            ..Default::default()
        };
        let s = build_sheet(&items, &opts);
        assert_eq!(s.frames.len(), 1);
        assert_eq!(s.frames[0].filename, "b");
    }

    #[test]
    fn extrude_and_inner_padding() {
        let items = [item(2, 2, "a", &[(0, 0), (1, 0), (0, 1), (1, 1)])];
        let opts = SheetOptions {
            extrude: true,
            inner_padding: 1,
            ..Default::default()
        };
        let s = build_sheet(&items, &opts);
        // cell = 2 + 2*inner + 2*extrude = 6; frame excludes extrusion.
        assert_eq!((s.image.width, s.image.height), (6, 6));
        assert_eq!(
            s.frames[0].frame,
            Rect {
                x: 1,
                y: 1,
                w: 4,
                h: 4
            }
        );
        assert_eq!(s.image.get(1, 1).a, 255, "extruded pixel");
        assert_eq!(s.image.get(0, 0).a, 0);
    }

    #[test]
    fn packed_fits_everything_without_overlap() {
        let items: Vec<_> = (0..7)
            .map(|i| item(3 + i % 3, 2 + i % 2, &i.to_string(), &[]))
            .collect();
        let s = build_sheet(
            &items,
            &SheetOptions {
                sheet_type: SheetType::Packed,
                shape_padding: 1,
                ..Default::default()
            },
        );
        for (i, a) in s.frames.iter().enumerate() {
            for b in &s.frames[i + 1..] {
                let (a, b) = (a.frame, b.frame);
                let overlap = a.x < b.x + b.w as i32
                    && b.x < a.x + a.w as i32
                    && a.y < b.y + b.h as i32
                    && b.y < a.y + a.h as i32;
                assert!(!overlap, "{a:?} overlaps {b:?}");
            }
        }
    }
}
