//! Structural edits: layers, frames, cels, tags, slices, canvas size and orientation.

use std::sync::Arc;

use crate::{
    AniDir, Cel, CelContent, ColorMode, CoreError, Frame, Image, Layer, LayerKind, Result, Rgba,
    Slice, SliceKey, Sprite, Tag,
};

impl Sprite {
    /// Raw bytes of a fully transparent pixel in this sprite's color mode.
    pub fn transparent_pixel(&self) -> Vec<u8> {
        match self.color_mode {
            ColorMode::Rgba => vec![0, 0, 0, 0],
            ColorMode::Grayscale => vec![0, 0],
            ColorMode::Indexed => vec![self.transparent_index],
        }
    }

    /// An image of the given size filled with the transparent pixel.
    pub fn blank_image(&self, width: u32, height: u32) -> Image {
        let px = self.transparent_pixel();
        let data = px
            .iter()
            .copied()
            .cycle()
            .take(width as usize * height as usize * px.len())
            .collect();
        Image {
            width,
            height,
            mode: self.color_mode,
            data,
        }
    }

    /// Re-indexes layers after an insertion or removal. `map(old) -> Some(new)` keeps a layer.
    fn remap_layers(&mut self, map: impl Fn(usize) -> Option<usize>) {
        let old = std::mem::take(&mut self.layers);
        let mut new: Vec<(usize, Layer)> = old
            .into_iter()
            .enumerate()
            .filter_map(|(i, mut l)| {
                let ni = map(i)?;
                l.parent = l.parent.and_then(&map);
                Some((ni, l))
            })
            .collect();
        new.sort_by_key(|(i, _)| *i);
        self.layers = new.into_iter().map(|(_, l)| l).collect();
        self.cels = std::mem::take(&mut self.cels)
            .into_iter()
            .filter_map(|((l, f), c)| map(l).map(|nl| ((nl, f), c)))
            .collect();
    }

    /// Index after the last descendant of `group` (or the end for the top level).
    fn end_of_children(&self, group: Option<usize>) -> usize {
        match group {
            None => self.layers.len(),
            Some(g) => {
                let mut end = g + 1;
                while end < self.layers.len() && self.is_ancestor_or_self(g, end) {
                    end += 1;
                }
                end
            }
        }
    }

    /// Adds a layer on top of the other children of `parent` (`None` = top level) and
    /// returns its index.
    pub fn add_layer(
        &mut self,
        name: impl Into<String>,
        kind: LayerKind,
        parent: Option<usize>,
    ) -> Result<usize> {
        if let Some(p) = parent
            && self.layers.get(p).is_none_or(|l| !l.is_group())
        {
            return Err(CoreError::Unsupported(format!("layer {p} is not a group")));
        }
        let at = self.end_of_children(parent);
        self.remap_layers(|i| Some(if i >= at { i + 1 } else { i }));
        let mut layer = Layer::new(name, kind);
        layer.parent = parent;
        layer.id = self.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        self.layers.insert(at, layer);
        Ok(at)
    }

    /// Removes a layer (and everything inside it, for groups).
    pub fn remove_layer(&mut self, index: usize) -> Result<()> {
        if index >= self.layers.len() {
            return Err(CoreError::Unsupported(format!("no layer {index}")));
        }
        let end = self.end_of_children(Some(index)).max(index + 1);
        let n = end - index;
        self.remap_layers(|i| {
            if i < index {
                Some(i)
            } else if i < end {
                None
            } else {
                Some(i - n)
            }
        });
        Ok(())
    }

    /// Moves a layer one step up (`true`) or down among its siblings. Returns false if it
    /// is already at the edge. Groups move with their contents.
    pub fn move_layer(&mut self, index: usize, up: bool) -> Result<bool> {
        let layer = self
            .layers
            .get(index)
            .ok_or_else(|| CoreError::Unsupported(format!("no layer {index}")))?;
        let siblings = self.children(layer.parent);
        let pos = siblings.iter().position(|&s| s == index).unwrap_or(0);
        let other = if up {
            siblings.get(pos + 1).copied()
        } else {
            pos.checked_sub(1).map(|p| siblings[p])
        };
        let Some(other) = other else {
            return Ok(false);
        };
        // Swap the two blocks [lo_start, lo_end) and [hi_start, hi_end).
        let (lo, hi) = if index < other {
            (index, other)
        } else {
            (other, index)
        };
        let lo_end = self.end_of_children(Some(lo));
        let hi_end = self.end_of_children(Some(hi));
        let (lo_len, hi_len) = (lo_end - lo, hi_end - hi);
        self.remap_layers(|i| {
            Some(if (lo..lo_end).contains(&i) {
                i + hi_len
            } else if (hi..hi_end).contains(&i) {
                i - lo_len
            } else {
                i
            })
        });
        Ok(true)
    }

    /// Moves a layer (with its children) to the top of `parent`'s children (`None` = top
    /// level). Returns the layer's new index.
    pub fn set_layer_parent(&mut self, index: usize, parent: Option<usize>) -> Result<usize> {
        if index >= self.layers.len() {
            return Err(CoreError::Unsupported(format!("no layer {index}")));
        }
        if let Some(p) = parent {
            if self.layers.get(p).is_none_or(|l| !l.is_group()) {
                return Err(CoreError::Unsupported(format!("layer {p} is not a group")));
            }
            if self.is_ancestor_or_self(index, p) {
                return Err(CoreError::Unsupported(
                    "a layer cannot be moved into itself".into(),
                ));
            }
        }
        let end = self.end_of_children(Some(index)).max(index + 1);
        let len = end - index;
        let id = self.layers[index].id;
        // Target position in the list without the block.
        let target = self.end_of_children(parent);
        let target = if target > index { target - len } else { target };
        let old_parent = self.layers[index].parent;
        let mut order: Vec<usize> = (0..self.layers.len())
            .filter(|i| !(index..end).contains(i))
            .collect();
        let block: Vec<usize> = (index..end).collect();
        order.splice(target..target, block);
        let mut new_pos = vec![0; order.len()];
        for (new, &old) in order.iter().enumerate() {
            new_pos[old] = new;
        }
        self.remap_layers(|i| Some(new_pos[i]));
        let ni = self.layer_by_id(id).expect("moved layer");
        self.layers[ni].parent = parent.map(|p| new_pos[p]);
        let _ = old_parent;
        Ok(ni)
    }

    /// Inserts a frame at `at` (clamped to the end). With `copy_from`, the new frame gets
    /// linked copies of that frame's cels. Tags that span the position grow.
    pub fn insert_frame(
        &mut self,
        at: usize,
        duration_ms: u32,
        copy_from: Option<usize>,
    ) -> Result<usize> {
        let at = at.min(self.frames.len());
        let src = copy_from.map(|f| if f >= at { f + 1 } else { f });
        self.cels = std::mem::take(&mut self.cels)
            .into_iter()
            .map(|((l, f), mut c)| {
                if let Some(lf) = c.linked_from
                    && lf >= at
                {
                    c.linked_from = Some(lf + 1);
                }
                ((l, if f >= at { f + 1 } else { f }), c)
            })
            .collect();
        for t in &mut self.tags {
            if t.from >= at {
                t.from += 1;
            }
            if t.to >= at {
                t.to += 1;
            }
        }
        for s in &mut self.slices {
            for k in &mut s.keys {
                if k.frame >= at {
                    k.frame += 1;
                }
            }
        }
        self.frames.insert(at, Frame { duration_ms });
        if let Some(src) = src {
            let copies: Vec<_> = self
                .cels
                .iter()
                .filter(|((_, f), _)| *f == src)
                .map(|((l, _), c)| {
                    let mut c = c.clone();
                    c.linked_from = Some(c.linked_from.unwrap_or(src));
                    (*l, c)
                })
                .collect();
            for (l, c) in copies {
                self.cels.insert((l, at), c);
            }
        }
        Ok(at)
    }

    /// Removes a frame. Linked cels that pointed to it get their own copy of the pixels.
    pub fn remove_frame(&mut self, at: usize) -> Result<()> {
        if at >= self.frames.len() || self.frames.len() == 1 {
            return Err(CoreError::Unsupported(
                "cannot remove the only frame or a frame that does not exist".into(),
            ));
        }
        // Detach links to the removed frame first.
        for ((_, _), c) in self.cels.iter_mut() {
            if c.linked_from == Some(at) {
                c.linked_from = None;
            }
        }
        self.cels = std::mem::take(&mut self.cels)
            .into_iter()
            .filter(|((_, f), _)| *f != at)
            .map(|((l, f), mut c)| {
                if let Some(lf) = c.linked_from
                    && lf > at
                {
                    c.linked_from = Some(lf - 1);
                }
                ((l, if f > at { f - 1 } else { f }), c)
            })
            .collect();
        self.frames.remove(at);
        self.tags.retain(|t| !(t.from == at && t.to == at));
        for t in &mut self.tags {
            if t.from > at {
                t.from -= 1;
            }
            if t.to >= at && t.to > 0 {
                t.to -= 1;
            }
        }
        for s in &mut self.slices {
            s.keys.retain(|k| k.frame != at || at == 0);
            for k in &mut s.keys {
                if k.frame > at {
                    k.frame -= 1;
                }
            }
        }
        Ok(())
    }

    /// Replaces (or creates) the cel of an image layer.
    pub fn set_cel_image(
        &mut self,
        layer: usize,
        frame: usize,
        image: Image,
        x: i32,
        y: i32,
    ) -> Result<()> {
        self.check_image_layer(layer)?;
        if frame >= self.frames.len() {
            return Err(CoreError::Unsupported(format!("no frame {frame}")));
        }
        if image.mode != self.color_mode {
            return Err(CoreError::Unsupported(
                "image color mode differs from sprite".into(),
            ));
        }
        let (opacity, z_index) = self
            .cels
            .get(&(layer, frame))
            .map_or((255, 0), |c| (c.opacity, c.z_index));
        self.cels.insert(
            (layer, frame),
            Cel {
                content: CelContent::Image(Arc::new(image)),
                x,
                y,
                opacity,
                z_index,
                linked_from: None,
            },
        );
        Ok(())
    }

    /// Removes the cel of a layer at a frame.
    pub fn clear_cel(&mut self, layer: usize, frame: usize) {
        self.cels.remove(&(layer, frame));
    }

    fn check_image_layer(&self, layer: usize) -> Result<()> {
        match self.layers.get(layer).map(|l| l.kind) {
            Some(LayerKind::Image) => Ok(()),
            Some(_) => Err(CoreError::Unsupported(format!(
                "layer {layer} is not an image layer"
            ))),
            None => Err(CoreError::Unsupported(format!("no layer {layer}"))),
        }
    }

    /// A canvas-sized, unlinked image cel at (0, 0) for drawing; existing pixels are kept.
    pub fn canvas_cel_mut(&mut self, layer: usize, frame: usize) -> Result<&mut Image> {
        self.check_image_layer(layer)?;
        if frame >= self.frames.len() {
            return Err(CoreError::Unsupported(format!("no frame {frame}")));
        }
        let (w, h) = (self.width, self.height);
        let mut canvas = self.blank_image(w, h);
        let mut opacity = 255;
        let mut z_index = 0;
        if let Some(cel) = self.cels.get(&(layer, frame)) {
            opacity = cel.opacity;
            z_index = cel.z_index;
            if let CelContent::Image(img) = &cel.content {
                if cel.x == 0 && cel.y == 0 && img.width == w && img.height == h {
                    canvas = (**img).clone();
                } else {
                    paste(&mut canvas, img, cel.x, cel.y);
                }
            }
        }
        let cel = Cel {
            content: CelContent::Image(Arc::new(canvas)),
            x: 0,
            y: 0,
            opacity,
            z_index,
            linked_from: None,
        };
        self.cels.insert((layer, frame), cel);
        match &mut self
            .cels
            .get_mut(&(layer, frame))
            .expect("inserted")
            .content
        {
            CelContent::Image(img) => Ok(Arc::make_mut(img)),
            CelContent::Tilemap(_) => unreachable!("image layer"),
        }
    }

    /// Frames whose cels on `layer` share content with the cel at `frame` (the source and
    /// every cel linked to it), source first.
    pub fn linked_group(&self, layer: usize, frame: usize) -> Vec<usize> {
        let source = self
            .cel(layer, frame)
            .and_then(|c| c.linked_from)
            .unwrap_or(frame);
        let mut group = vec![source];
        group.extend(
            self.cels
                .iter()
                .filter(|((l, f), c)| *l == layer && *f != source && c.linked_from == Some(source))
                .map(|((_, f), _)| *f),
        );
        group
    }

    /// Copies the source cel's content and position to every cel linked to it.
    fn sync_links(&mut self, layer: usize, source: usize) {
        let Some(src) = self.cels.get(&(layer, source)).cloned() else {
            return;
        };
        for ((l, _), c) in self.cels.iter_mut() {
            if *l == layer && c.linked_from == Some(source) {
                c.content = src.content.clone();
                c.x = src.x;
                c.y = src.y;
            }
        }
    }

    /// Runs `f` on a canvas-sized image of the cel at (`layer`, `frame`), creating the cel if
    /// needed. Linked cels stay linked and see the change.
    pub fn edit_canvas<R>(
        &mut self,
        layer: usize,
        frame: usize,
        f: impl FnOnce(&mut Image) -> R,
    ) -> Result<R> {
        self.check_image_layer(layer)?;
        let source = self.linked_group(layer, frame)[0];
        let linked_from = self.cel(layer, source).and_then(|c| c.linked_from);
        let r = f(self.canvas_cel_mut(layer, source)?);
        if let Some(c) = self.cels.get_mut(&(layer, source)) {
            c.linked_from = linked_from;
        }
        self.sync_links(layer, source);
        Ok(r)
    }

    /// Runs `f` on the cel's own image (cel coordinates). Linked cels see the change.
    pub fn edit_cel_image<R>(
        &mut self,
        layer: usize,
        frame: usize,
        f: impl FnOnce(&mut Image) -> R,
    ) -> Result<R> {
        let source = self.linked_group(layer, frame)[0];
        let cel = self.cels.get_mut(&(layer, source)).ok_or_else(|| {
            CoreError::Unsupported(format!("no cel in layer {layer}, frame {frame}"))
        })?;
        let CelContent::Image(img) = &mut cel.content else {
            return Err(CoreError::Unsupported("tilemap cels have no image".into()));
        };
        let r = f(Arc::make_mut(img));
        self.sync_links(layer, source);
        Ok(r)
    }

    /// Shrinks every image cel to the bounds of its visible pixels and drops empty cels,
    /// as Aseprite stores them.
    pub fn trim_cels(&mut self) {
        let transparent = self.transparent_pixel();
        let keys: Vec<_> = self.cels.keys().copied().collect();
        for key in keys {
            let Some(cel) = self.cels.get(&key) else {
                continue;
            };
            if cel.linked_from.is_some() {
                continue;
            }
            let CelContent::Image(img) = &cel.content else {
                continue;
            };
            match visible_bounds(img, &transparent) {
                None => {
                    // Keep cels that other cels link to.
                    let linked = self
                        .cels
                        .iter()
                        .any(|((l, _), c)| *l == key.0 && c.linked_from == Some(key.1));
                    if !linked {
                        self.cels.remove(&key);
                    }
                }
                Some((x, y, w, h)) if (x, y, w, h) != (0, 0, img.width, img.height) => {
                    let cropped = crop(img, x as i32, y as i32, w, h, &transparent);
                    let (cx, cy) = (cel.x + x as i32, cel.y + y as i32);
                    let content = CelContent::Image(Arc::new(cropped));
                    // Linked cels share content and position with their source.
                    for (k, cel) in self.cels.iter_mut() {
                        if *k == key || (k.0 == key.0 && cel.linked_from == Some(key.1)) {
                            cel.content = content.clone();
                            cel.x = cx;
                            cel.y = cy;
                        }
                    }
                }
                Some(_) => {}
            }
        }
    }

    /// Adds a tag; returns its index.
    pub fn add_tag(
        &mut self,
        name: impl Into<String>,
        from: usize,
        to: usize,
        direction: AniDir,
    ) -> Result<usize> {
        if from > to || to >= self.frames.len() {
            return Err(CoreError::Unsupported(format!(
                "tag range {from}..={to} is outside the {} frames",
                self.frames.len()
            )));
        }
        self.tags.push(Tag {
            name: name.into(),
            from,
            to,
            direction,
            repeat: 0,
            color: None,
            data: None,
        });
        Ok(self.tags.len() - 1)
    }

    /// Adds (or replaces) a slice with one key at frame 0.
    pub fn set_slice(&mut self, name: impl Into<String>, x: i32, y: i32, w: u32, h: u32) {
        let name = name.into();
        self.slices.retain(|s| s.name != name);
        self.slices.push(Slice {
            name,
            keys: vec![SliceKey {
                frame: 0,
                x,
                y,
                width: w,
                height: h,
                center: None,
                pivot: None,
            }],
            color: None,
            data: None,
        });
    }

    /// Changes the canvas to the rectangle (x, y, w, h) of the current canvas. Cels keep
    /// their pixels; only their positions move. Slices move too.
    pub fn crop_canvas(&mut self, x: i32, y: i32, w: u32, h: u32) -> Result<()> {
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > crate::MAX_CANVAS_PIXELS {
            return Err(CoreError::Unsupported(format!(
                "invalid canvas size {w}×{h}"
            )));
        }
        if w == 0 || h == 0 {
            return Err(CoreError::Unsupported("canvas cannot be empty".into()));
        }
        for c in self.cels.values_mut() {
            c.x -= x;
            c.y -= y;
        }
        for s in &mut self.slices {
            for k in &mut s.keys {
                k.x -= x;
                k.y -= y;
            }
        }
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// Nearest-neighbour resize of everything (canvas, cels, tiles, slices) by `factor`.
    pub fn scale(&mut self, factor: f64) -> Result<()> {
        self.scale_xy(factor, factor)
    }

    /// Resizes everything with separate horizontal and vertical factors (nearest neighbour).
    pub fn scale_xy(&mut self, fx: f64, fy: f64) -> Result<()> {
        for factor in [fx, fy] {
            if !(factor > 0.0 && factor.is_finite()) {
                return Err(CoreError::Unsupported(format!("invalid scale {factor}")));
            }
        }
        if fx == 1.0 && fy == 1.0 {
            return Ok(());
        }
        let (nw, nh) = (
            (self.width as f64 * fx).round(),
            (self.height as f64 * fy).round(),
        );
        if nw * nh > crate::MAX_CANVAS_PIXELS as f64 {
            return Err(CoreError::Unsupported(format!(
                "the scaled canvas ({nw}×{nh}) would be too large"
            )));
        }
        let scx = |v: i32| (v as f64 * fx).round() as i32;
        let scy = |v: i32| (v as f64 * fy).round() as i32;
        let sux = |v: u32| ((v as f64 * fx).round() as u32).max(1);
        let suy = |v: u32| ((v as f64 * fy).round() as u32).max(1);
        self.width = sux(self.width);
        self.height = suy(self.height);
        for c in self.cels.values_mut() {
            c.x = scx(c.x);
            c.y = scy(c.y);
            if let CelContent::Image(img) = &mut c.content {
                *img = Arc::new(scale_image(img, sux(img.width), suy(img.height)));
            }
        }
        for t in &mut self.tilesets {
            let (w, h) = (sux(t.tile_width), suy(t.tile_height));
            for tile in &mut t.tiles {
                *tile = Arc::new(scale_image(tile, w, h));
            }
            t.tile_width = w;
            t.tile_height = h;
        }
        for s in &mut self.slices {
            for k in &mut s.keys {
                k.x = scx(k.x);
                k.y = scy(k.y);
                k.width = sux(k.width);
                k.height = suy(k.height);
                k.center = k
                    .center
                    .map(|(x, y, w, h)| (scx(x), scy(y), sux(w), suy(h)));
                k.pivot = k.pivot.map(|(x, y)| (scx(x), scy(y)));
            }
        }
        // Linked cels share images; rescaling each copy is fine because links are rebuilt
        // from `linked_from` when saving.
        Ok(())
    }

    /// Mirrors the whole sprite horizontally (`true`) or vertically.
    pub fn flip(&mut self, horizontal: bool) {
        let (w, h) = (self.width as i32, self.height as i32);
        for c in self.cels.values_mut() {
            if let CelContent::Image(img) = &mut c.content {
                if horizontal {
                    c.x = w - c.x - img.width as i32;
                } else {
                    c.y = h - c.y - img.height as i32;
                }
                *img = Arc::new(flip_image(img, horizontal));
            }
        }
    }

    /// Rotates the canvas and every image cel clockwise by `quarter_turns` × 90°.
    /// Tilemap cels and slices are left as they are.
    pub fn rotate(&mut self, quarter_turns: u32) {
        let q = quarter_turns % 4;
        if q == 0 {
            return;
        }
        let (w, h) = (self.width as i32, self.height as i32);
        for c in self.cels.values_mut() {
            if let CelContent::Image(img) = &mut c.content {
                let (iw, ih) = (img.width as i32, img.height as i32);
                (c.x, c.y) = match q {
                    1 => (h - c.y - ih, c.x),
                    2 => (w - c.x - iw, h - c.y - ih),
                    _ => (c.y, w - c.x - iw),
                };
                *img = Arc::new(rotate_image(img, q));
            }
        }
        if q % 2 == 1 {
            std::mem::swap(&mut self.width, &mut self.height);
        }
    }

    /// Sets the palette from colors (at most 256).
    pub fn set_palette(&mut self, colors: Vec<Rgba>) -> Result<()> {
        if colors.len() > 256 {
            return Err(CoreError::Unsupported(format!(
                "a palette holds at most 256 colors ({} given)",
                colors.len()
            )));
        }
        self.palette = colors;
        Ok(())
    }
}

/// Bounds (x, y, w, h) of pixels that differ from `transparent`; for RGBA and grayscale any
/// pixel with alpha > 0 counts.
pub(crate) fn visible_bounds(img: &Image, transparent: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let bpp = img.mode.bytes_per_pixel();
    let visible = |i: usize| -> bool {
        let px = &img.data[i * bpp..(i + 1) * bpp];
        match img.mode {
            ColorMode::Rgba => px[3] != 0,
            ColorMode::Grayscale => px[1] != 0,
            ColorMode::Indexed => px != transparent,
        }
    };
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..img.height {
        for x in 0..img.width {
            if visible((y * img.width + x) as usize) {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0 != u32::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// Copies a rectangle out of `img`; outside parts are filled with `transparent`.
pub(crate) fn crop(img: &Image, x: i32, y: i32, w: u32, h: u32, transparent: &[u8]) -> Image {
    let bpp = img.mode.bytes_per_pixel();
    let mut data = Vec::with_capacity(w as usize * h as usize * bpp);
    for dy in 0..h as i32 {
        for dx in 0..w as i32 {
            let (sx, sy) = (x + dx, y + dy);
            if sx >= 0 && sy >= 0 && (sx as u32) < img.width && (sy as u32) < img.height {
                let i = (sy as usize * img.width as usize + sx as usize) * bpp;
                data.extend_from_slice(&img.data[i..i + bpp]);
            } else {
                data.extend_from_slice(transparent);
            }
        }
    }
    Image {
        width: w,
        height: h,
        mode: img.mode,
        data,
    }
}

/// Pastes `src` into `dst` at (x, y), overwriting (no blending).
pub(crate) fn paste(dst: &mut Image, src: &Image, x: i32, y: i32) {
    let bpp = dst.mode.bytes_per_pixel();
    for sy in 0..src.height as i32 {
        for sx in 0..src.width as i32 {
            let (dx, dy) = (x + sx, y + sy);
            if dx < 0 || dy < 0 || dx as u32 >= dst.width || dy as u32 >= dst.height {
                continue;
            }
            let si = (sy as usize * src.width as usize + sx as usize) * bpp;
            let di = (dy as usize * dst.width as usize + dx as usize) * bpp;
            dst.data[di..di + bpp].copy_from_slice(&src.data[si..si + bpp]);
        }
    }
}

pub(crate) fn scale_image(img: &Image, w: u32, h: u32) -> Image {
    let bpp = img.mode.bytes_per_pixel();
    let mut data = Vec::with_capacity(w as usize * h as usize * bpp);
    for y in 0..h {
        let sy = ((y as u64 * img.height as u64) / h as u64) as usize;
        for x in 0..w {
            let sx = ((x as u64 * img.width as u64) / w as u64) as usize;
            let i = (sy * img.width as usize + sx) * bpp;
            data.extend_from_slice(&img.data[i..i + bpp]);
        }
    }
    Image {
        width: w,
        height: h,
        mode: img.mode,
        data,
    }
}

/// Rotates an image clockwise by `q` quarter turns.
pub(crate) fn rotate_image(img: &Image, q: u32) -> Image {
    let bpp = img.mode.bytes_per_pixel();
    let (w, h) = (img.width, img.height);
    let (nw, nh) = if q % 2 == 1 { (h, w) } else { (w, h) };
    let mut data = Vec::with_capacity(img.data.len());
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match q % 4 {
                1 => (y, h - 1 - x),
                2 => (w - 1 - x, h - 1 - y),
                3 => (w - 1 - y, x),
                _ => (x, y),
            };
            let i = (sy as usize * w as usize + sx as usize) * bpp;
            data.extend_from_slice(&img.data[i..i + bpp]);
        }
    }
    Image {
        width: nw,
        height: nh,
        mode: img.mode,
        data,
    }
}

pub(crate) fn flip_image(img: &Image, horizontal: bool) -> Image {
    let bpp = img.mode.bytes_per_pixel();
    let mut data = Vec::with_capacity(img.data.len());
    for y in 0..img.height {
        for x in 0..img.width {
            let (sx, sy) = if horizontal {
                (img.width - 1 - x, y)
            } else {
                (x, img.height - 1 - y)
            };
            let i = (sy as usize * img.width as usize + sx as usize) * bpp;
            data.extend_from_slice(&img.data[i..i + bpp]);
        }
    }
    Image {
        width: img.width,
        height: img.height,
        mode: img.mode,
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite() -> Sprite {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba);
        s.add_layer("a", LayerKind::Image, None).unwrap();
        let g = s.add_layer("g", LayerKind::Group, None).unwrap();
        s.add_layer("b", LayerKind::Image, Some(g)).unwrap();
        s
    }

    #[test]
    fn add_layer_keeps_tree_order() {
        let mut s = sprite();
        let names: Vec<_> = s.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["a", "g", "b"]);
        let c = s.add_layer("c", LayerKind::Image, Some(1)).unwrap();
        assert_eq!(c, 3);
        let top = s.add_layer("top", LayerKind::Image, None).unwrap();
        assert_eq!(top, 4);
        let inner = s.add_layer("inner", LayerKind::Image, None).unwrap();
        assert_eq!(s.layers[inner].name, "inner");
        assert_eq!(s.layers[3].parent, Some(1));
    }

    #[test]
    fn remove_group_removes_children_and_cels() {
        let mut s = sprite();
        let img = s.blank_image(1, 1);
        s.set_cel_image(2, 0, img.clone(), 0, 0).unwrap();
        s.set_cel_image(0, 0, img, 0, 0).unwrap();
        s.add_layer("top", LayerKind::Image, None).unwrap();
        s.remove_layer(1).unwrap();
        let names: Vec<_> = s.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["a", "top"]);
        assert_eq!(s.cels.len(), 1);
    }

    #[test]
    fn move_layer_swaps_blocks() {
        let mut s = sprite();
        assert!(s.move_layer(0, true).unwrap());
        let names: Vec<_> = s.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["g", "b", "a"]);
        assert_eq!(s.layers[1].parent, Some(0));
        assert!(!s.move_layer(2, true).unwrap());
    }

    #[test]
    fn frames_insert_and_remove() {
        let mut s = sprite();
        let img = s.blank_image(1, 1);
        s.set_cel_image(0, 0, img, 1, 1).unwrap();
        s.insert_frame(1, 50, Some(0)).unwrap();
        assert_eq!(s.frames.len(), 2);
        assert_eq!(s.cel(0, 1).unwrap().linked_from, Some(0));
        s.add_tag("t", 0, 1, AniDir::Forward).unwrap();
        s.insert_frame(0, 70, None).unwrap();
        assert_eq!((s.tags[0].from, s.tags[0].to), (1, 2));
        assert_eq!(s.cel(0, 2).unwrap().linked_from, Some(1));
        s.remove_frame(1).unwrap();
        assert_eq!(
            s.cel(0, 1).unwrap().linked_from,
            None,
            "link to removed frame detached"
        );
        assert_eq!((s.tags[0].from, s.tags[0].to), (1, 1));
    }

    #[test]
    fn canvas_cel_and_trim() {
        let mut s = sprite();
        {
            let img = s.canvas_cel_mut(0, 0).unwrap();
            let i = (2 * 4 + 1) * 4;
            img.data[i..i + 4].copy_from_slice(&[9, 9, 9, 255]);
        }
        s.trim_cels();
        let cel = s.cel(0, 0).unwrap();
        assert_eq!((cel.x, cel.y), (1, 2));
        let CelContent::Image(img) = &cel.content else {
            panic!()
        };
        assert_eq!((img.width, img.height), (1, 1));
        s.canvas_cel_mut(2, 0).unwrap();
        s.trim_cels();
        assert!(s.cel(2, 0).is_none(), "empty cel removed");
    }

    #[test]
    fn scale_and_crop() {
        let mut s = sprite();
        let mut img = s.blank_image(2, 1);
        img.data[0..4].copy_from_slice(&[1, 2, 3, 255]);
        s.set_cel_image(0, 0, img, 1, 1).unwrap();
        s.scale(2.0).unwrap();
        assert_eq!((s.width, s.height), (8, 8));
        let c = s.cel(0, 0).unwrap();
        assert_eq!((c.x, c.y), (2, 2));
        s.crop_canvas(2, 2, 4, 4).unwrap();
        assert_eq!((s.cel(0, 0).unwrap().x, s.width), (0, 4));
        s.flip(true);
        assert_eq!(s.cel(0, 0).unwrap().x, 0);
    }
}
