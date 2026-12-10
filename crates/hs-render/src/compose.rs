use hs_core::{CelContent, ColorMode, Image, LayerKind, Rgba, Sprite};

use crate::{RgbaImage, blend_pixel, mul_un8};

/// Which layers take part in a render.
#[derive(Clone, Debug, Default)]
pub struct RenderOptions {
    /// Render hidden layers too (`--all-layers`).
    pub include_hidden: bool,
    /// If set, only these layers (and the children of these groups) are rendered.
    /// Selected layers count as visible even if they are hidden in the file.
    pub only_layers: Option<Vec<usize>>,
    /// Layers (and the children of these groups) that are never rendered.
    pub exclude_layers: Vec<usize>,
}

/// Composites all participating layers of `frame` into a new image of the sprite's size.
pub fn render_frame(sprite: &Sprite, frame: usize, opts: &RenderOptions) -> RgbaImage {
    let mut canvas = RgbaImage::new(sprite.width, sprite.height);
    if frame < sprite.frames.len() {
        let ctx = Ctx {
            sprite,
            frame,
            opts,
        };
        ctx.compose_children(None, &mut canvas);
    }
    canvas
}

/// Whether layer `i` and all the groups above it take part in a render with these options.
pub fn layer_is_rendered(sprite: &Sprite, opts: &RenderOptions, i: usize) -> bool {
    let ctx = Ctx {
        sprite,
        frame: 0,
        opts,
    };
    let mut cur = Some(i);
    while let Some(c) = cur {
        if !ctx.participates(c) {
            return false;
        }
        cur = sprite.layers[c].parent;
    }
    true
}

struct Ctx<'a> {
    sprite: &'a Sprite,
    frame: usize,
    opts: &'a RenderOptions,
}

impl Ctx<'_> {
    /// Whether layer `i` is drawn at all.
    fn participates(&self, i: usize) -> bool {
        let s = self.sprite;
        let layer = &s.layers[i];
        if layer.reference {
            return false;
        }
        if self
            .opts
            .exclude_layers
            .iter()
            .any(|&e| s.is_ancestor_or_self(e, i))
        {
            return false;
        }
        match &self.opts.only_layers {
            Some(only) => {
                let selected_or_inside = only.iter().any(|&o| s.is_ancestor_or_self(o, i));
                let leads_to_selected = only.iter().any(|&o| s.is_ancestor_or_self(i, o));
                if !(selected_or_inside || leads_to_selected) {
                    return false;
                }
                // Explicitly selected layers and the groups above them are forced visible.
                let forced = only.contains(&i) || leads_to_selected;
                forced || self.opts.include_hidden || self.visible_below_selection(i, only)
            }
            None => self.opts.include_hidden || layer.visible,
        }
    }

    /// Visibility of a layer inside a selected group: its own flag and those of the groups
    /// between it and the selected group.
    fn visible_below_selection(&self, i: usize, only: &[usize]) -> bool {
        let s = self.sprite;
        let mut cur = Some(i);
        while let Some(c) = cur {
            if only.contains(&c) {
                return true;
            }
            if !s.layers[c].visible {
                return false;
            }
            cur = s.layers[c].parent;
        }
        true
    }

    fn layer_opacity(&self, i: usize) -> u8 {
        if self.sprite.layer_opacity_valid {
            self.sprite.layers[i].opacity
        } else {
            255
        }
    }

    /// Draws the children of `parent` onto `canvas`, ordered by layer index + cel z-index.
    fn compose_children(&self, parent: Option<usize>, canvas: &mut RgbaImage) {
        let s = self.sprite;
        let mut order: Vec<(i64, i64, usize)> = s
            .children(parent)
            .into_iter()
            .enumerate()
            .map(|(pos, i)| {
                let z = s.cel(i, self.frame).map_or(0, |c| c.z_index as i64);
                (pos as i64 + z, z, i)
            })
            .collect();
        order.sort();

        for (_, _, i) in order {
            if !self.participates(i) {
                continue;
            }
            let layer = &s.layers[i];
            match layer.kind {
                LayerKind::Group => {
                    if s.group_blend_valid {
                        let mut buf = RgbaImage::new(canvas.width, canvas.height);
                        self.compose_children(Some(i), &mut buf);
                        blend_image(canvas, &buf, 0, 0, self.layer_opacity(i), layer.blend_mode);
                    } else {
                        self.compose_children(Some(i), canvas);
                    }
                }
                LayerKind::Image | LayerKind::Tilemap { .. } => self.draw_cel(i, canvas),
            }
        }
    }

    fn draw_cel(&self, i: usize, canvas: &mut RgbaImage) {
        let s = self.sprite;
        let Some(cel) = s.cel(i, self.frame) else {
            return;
        };
        let layer = &s.layers[i];
        let opacity = mul_un8(cel.opacity, self.layer_opacity(i));
        if opacity == 0 {
            return;
        }
        let transparent = (s.color_mode == ColorMode::Indexed && !layer.background)
            .then_some(s.transparent_index);
        match &cel.content {
            CelContent::Image(img) => draw_image(
                canvas,
                img,
                cel.x,
                cel.y,
                opacity,
                layer.blend_mode,
                &s.palette,
                transparent,
                (false, false, false),
            ),
            CelContent::Tilemap(map) => {
                let LayerKind::Tilemap { tileset } = layer.kind else {
                    return;
                };
                let Some(ts) = s.tilesets.get(tileset) else {
                    return;
                };
                for ty in 0..map.height {
                    for tx in 0..map.width {
                        let (id, fx, fy, fd) = map.tile(tx, ty);
                        let Some(tile) = ts.tiles.get(id as usize) else {
                            continue;
                        };
                        draw_image(
                            canvas,
                            tile,
                            cel.x + (tx * ts.tile_width) as i32,
                            cel.y + (ty * ts.tile_height) as i32,
                            opacity,
                            layer.blend_mode,
                            &s.palette,
                            transparent,
                            (fx, fy, fd),
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_image(
    canvas: &mut RgbaImage,
    img: &Image,
    x: i32,
    y: i32,
    opacity: u8,
    mode: hs_core::BlendMode,
    palette: &[Rgba],
    transparent: Option<u8>,
    (flip_x, flip_y, flip_d): (bool, bool, bool),
) {
    for v in 0..img.height {
        let cy = y + v as i32;
        if cy < 0 || cy as u32 >= canvas.height {
            continue;
        }
        for u in 0..img.width {
            let cx = x + u as i32;
            if cx < 0 || cx as u32 >= canvas.width {
                continue;
            }
            // TODO(corpus): confirm flip order for tiles against Aseprite output.
            let mut sx = if flip_x { img.width - 1 - u } else { u };
            let mut sy = if flip_y { img.height - 1 - v } else { v };
            if flip_d {
                std::mem::swap(&mut sx, &mut sy);
                if sx >= img.width || sy >= img.height {
                    continue;
                }
            }
            let src = img.rgba_at(sx, sy, palette, transparent);
            if src.a == 0 {
                continue;
            }
            let (px, py) = (cx as u32, cy as u32);
            let out = blend_pixel(canvas.get(px, py), src, opacity, mode);
            canvas.put(px, py, out);
        }
    }
}

fn blend_image(
    canvas: &mut RgbaImage,
    src: &RgbaImage,
    x: i32,
    y: i32,
    opacity: u8,
    mode: hs_core::BlendMode,
) {
    for v in 0..src.height {
        let cy = y + v as i32;
        if cy < 0 || cy as u32 >= canvas.height {
            continue;
        }
        for u in 0..src.width {
            let cx = x + u as i32;
            if cx < 0 || cx as u32 >= canvas.width {
                continue;
            }
            let c = src.get(u, v);
            if c.a == 0 {
                continue;
            }
            let (px, py) = (cx as u32, cy as u32);
            let out = blend_pixel(canvas.get(px, py), c, opacity, mode);
            canvas.put(px, py, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hs_core::{BlendMode, Cel, CelContent, ColorMode, Image, Layer, LayerKind, Rgba, Sprite};

    use super::*;

    fn solid(w: u32, h: u32, c: Rgba) -> Arc<Image> {
        let data = (0..w * h).flat_map(|_| [c.r, c.g, c.b, c.a]).collect();
        Arc::new(Image::from_raw(w, h, ColorMode::Rgba, data).unwrap())
    }

    fn cel(img: Arc<Image>, x: i32, y: i32) -> Cel {
        Cel {
            content: CelContent::Image(img),
            x,
            y,
            opacity: 255,
            z_index: 0,
            linked_from: None,
        }
    }

    const RED: Rgba = Rgba::new(255, 0, 0, 255);
    const BLUE: Rgba = Rgba::new(0, 0, 255, 255);

    fn two_layers() -> Sprite {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba);
        s.layers.push(Layer::new("bottom", LayerKind::Image));
        s.layers.push(Layer::new("top", LayerKind::Image));
        s.cels.insert((0, 0), cel(solid(4, 4, RED), 0, 0));
        s.cels.insert((1, 0), cel(solid(2, 2, BLUE), 1, 1));
        s
    }

    #[test]
    fn top_layer_covers_bottom() {
        let img = render_frame(&two_layers(), 0, &RenderOptions::default());
        assert_eq!(img.get(0, 0), RED);
        assert_eq!(img.get(1, 1), BLUE);
        assert_eq!(img.get(2, 2), BLUE);
        assert_eq!(img.get(3, 3), RED);
    }

    #[test]
    fn hidden_layers_are_skipped_unless_requested() {
        let mut s = two_layers();
        s.layers[1].visible = false;
        assert_eq!(
            render_frame(&s, 0, &RenderOptions::default()).get(1, 1),
            RED
        );
        let all = RenderOptions {
            include_hidden: true,
            ..Default::default()
        };
        assert_eq!(render_frame(&s, 0, &all).get(1, 1), BLUE);
    }

    #[test]
    fn z_index_moves_cel_below() {
        let mut s = two_layers();
        s.cels.get_mut(&(1, 0)).unwrap().z_index = -1;
        assert_eq!(
            render_frame(&s, 0, &RenderOptions::default()).get(1, 1),
            RED
        );
    }

    #[test]
    fn only_layers_selects_and_forces_visible() {
        let mut s = two_layers();
        s.layers[1].visible = false;
        let opts = RenderOptions {
            only_layers: Some(vec![1]),
            ..Default::default()
        };
        let img = render_frame(&s, 0, &opts);
        assert_eq!(img.get(0, 0), Rgba::TRANSPARENT);
        assert_eq!(img.get(1, 1), BLUE);
    }

    #[test]
    fn isolated_group_applies_group_opacity_once() {
        let mut s = Sprite::new(1, 1, ColorMode::Rgba);
        let mut g = Layer::new("g", LayerKind::Group);
        g.opacity = 128;
        s.layers.push(g);
        let mut a = Layer::new("a", LayerKind::Image);
        a.parent = Some(0);
        let mut b = Layer::new("b", LayerKind::Image);
        b.parent = Some(0);
        s.layers.push(a);
        s.layers.push(b);
        s.cels.insert((1, 0), cel(solid(1, 1, RED), 0, 0));
        s.cels.insert((2, 0), cel(solid(1, 1, BLUE), 0, 0));
        let img = render_frame(&s, 0, &RenderOptions::default());
        assert_eq!(img.get(0, 0), Rgba::new(0, 0, 255, 128));
    }

    #[test]
    fn indexed_transparent_index_except_background() {
        let mut s = Sprite::new(2, 1, ColorMode::Indexed);
        s.palette = vec![Rgba::new(0, 0, 0, 255), RED];
        s.transparent_index = 0;
        s.layers.push(Layer::new("l", LayerKind::Image));
        let img = Arc::new(Image::from_raw(2, 1, ColorMode::Indexed, vec![0, 1]).unwrap());
        s.cels.insert((0, 0), cel(img, 0, 0));
        let out = render_frame(&s, 0, &RenderOptions::default());
        assert_eq!(out.get(0, 0), Rgba::TRANSPARENT);
        assert_eq!(out.get(1, 0), RED);
        s.layers[0].background = true;
        let out = render_frame(&s, 0, &RenderOptions::default());
        assert_eq!(out.get(0, 0), Rgba::new(0, 0, 0, 255));
    }

    #[test]
    fn layer_blend_mode_is_used() {
        let mut s = two_layers();
        s.layers[1].blend_mode = BlendMode::Addition;
        assert_eq!(
            render_frame(&s, 0, &RenderOptions::default()).get(1, 1),
            Rgba::new(255, 0, 255, 255)
        );
    }
}
