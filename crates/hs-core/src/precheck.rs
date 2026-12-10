//! A structural check of `.aseprite` bytes before they reach the file-format parser, so damaged
//! or hostile files are rejected instead of causing huge allocations.
//!
//! It walks frames and chunks (see Aseprite's published file-format specification) and checks
//! that every size and count fits in the bytes that follow it, that compressed data does not
//! expand beyond its declared size, and that images stay within sane limits.

use std::io::Read;

use crate::{CoreError, Result};

/// Largest canvas accepted, in pixels (16384 × 16384).
pub const MAX_CANVAS_PIXELS: u64 = 1 << 28;
/// Largest decoded image (cel or tileset), in bytes.
const MAX_IMAGE_BYTES: u64 = 1 << 30;
const MAX_PALETTE: u64 = 65536;
const MAX_PROPERTY_DEPTH: u32 = 128;

fn bad<T>(msg: impl Into<String>) -> Result<T> {
    Err(CoreError::Parse(msg.into()))
}

/// A bounds-checked little-endian reader over a byte slice.
struct Cur<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Cur<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, pos: 0 }
    }
    fn left(&self) -> usize {
        self.b.len() - self.pos
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.left() {
            return bad("unexpected end of data");
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn string(&mut self) -> Result<()> {
        let n = self.u16()? as usize;
        self.take(n).map(|_| ())
    }
    /// A count whose items need at least `min_size` bytes each.
    fn count(&mut self, min_size: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        if n.saturating_mul(min_size.max(1)) > self.left() {
            return bad("a count is larger than the data");
        }
        Ok(n)
    }
}

/// Inflates `data`, failing if it produces more than `limit` bytes.
fn check_inflate(data: &[u8], limit: u64) -> Result<()> {
    let mut decoder = flate2::read::ZlibDecoder::new(data).take(limit + 1);
    let n = std::io::copy(&mut decoder, &mut std::io::sink()).unwrap_or(0);
    if n > limit {
        return bad("compressed data is larger than declared");
    }
    Ok(())
}

pub fn precheck(bytes: &[u8]) -> Result<()> {
    let mut c = Cur::new(bytes);
    let header = c.take(128)?;
    let mut h = Cur::new(header);
    let _file_size = h.u32()?;
    if h.u16()? != 0xA5E0 {
        return bad("not an .aseprite file (bad magic number)");
    }
    let frames = h.u16()?;
    let width = u64::from(h.u16()?);
    let height = u64::from(h.u16()?);
    let depth = h.u16()?;
    let header_flags = h.u32()?;
    let bpp: u64 = match depth {
        32 => 4,
        16 => 2,
        8 => 1,
        other => return bad(format!("unsupported color depth {other}")),
    };
    if width * height > MAX_CANVAS_PIXELS {
        return bad(format!(
            "the canvas ({width}×{height}) is larger than hsprite supports"
        ));
    }
    for _ in 0..frames {
        let frame_start = c.pos;
        let frame_bytes = c.u32()? as usize;
        if frame_bytes < 16 || frame_bytes - 4 > c.left() {
            return bad("a frame is larger than the file");
        }
        let mut f = Cur::new(&bytes[frame_start + 4..frame_start + frame_bytes]);
        c.pos = frame_start + frame_bytes;
        if f.u16()? != 0xF1FA {
            return bad("bad frame magic number");
        }
        let old_chunks = f.u16()?;
        f.take(4)?;
        let new_chunks = f.u32()?;
        let chunks = if new_chunks == 0 {
            u32::from(old_chunks)
        } else {
            new_chunks
        };
        // The parser reads exactly `chunks` chunks, so the frame must hold exactly that many.
        for _ in 0..chunks {
            if f.left() == 0 {
                return bad("a frame has fewer chunks than it declares");
            }
            let size = f.u32()? as usize;
            if size < 6 || size - 4 > f.left() {
                return bad("a chunk is larger than its frame");
            }
            let ty = f.u16()?;
            let data = f.take(size - 6)?;
            check_chunk(ty, data, bpp, header_flags)?;
        }
        if f.left() != 0 {
            return bad("a frame has more data than its chunks");
        }
    }
    Ok(())
}

fn check_chunk(ty: u16, data: &[u8], bpp: u64, header_flags: u32) -> Result<()> {
    let mut c = Cur::new(data);
    match ty {
        // Layer
        0x2004 => {
            c.u16()?;
            let kind = c.u16()?;
            c.take(12)?;
            c.string()?;
            if kind == 2 {
                c.u32()?;
            }
            if header_flags & 4 != 0 {
                c.take(16)?;
            }
        }
        // Cel extra
        0x2006 => {
            c.take(36)?;
        }
        // Tags
        0x2018 => {
            let n = c.u16()?;
            c.take(8)?;
            for _ in 0..n {
                c.take(17)?;
                c.string()?;
            }
        }
        // Cel
        0x2005 => {
            c.take(7)?;
            let kind = c.u16()?;
            c.take(7)?;
            match kind {
                0 => {
                    let need = u64::from(c.u16()?) * u64::from(c.u16()?) * bpp;
                    if need > c.left() as u64 {
                        return bad("a raw cel is larger than its data");
                    }
                }
                1 => {
                    c.u16()?;
                }
                2 => {
                    let need = u64::from(c.u16()?) * u64::from(c.u16()?) * bpp;
                    if need > MAX_IMAGE_BYTES {
                        return bad("a cel is too large");
                    }
                    check_inflate(&data[c.pos..], need)?;
                }
                3 => {
                    let need = u64::from(c.u16()?) * u64::from(c.u16()?) * 4;
                    c.take(28)?;
                    if need > MAX_IMAGE_BYTES {
                        return bad("a tilemap is too large");
                    }
                    check_inflate(&data[c.pos..], need)?;
                }
                _ => {}
            }
        }
        // Color profile
        0x2007 => {
            let kind = c.u16()?;
            c.take(14)?;
            if kind == 2 {
                let n = c.u32()? as usize;
                c.take(n)?;
            }
        }
        // External files
        0x2008 => {
            let n = c.count(14)?;
            c.take(8)?;
            for _ in 0..n {
                c.take(12)?;
                c.string()?;
            }
        }
        // Palette
        0x2019 => {
            let size = u64::from(c.u32()?);
            let first = u64::from(c.u32()?);
            let last = u64::from(c.u32()?);
            if size > MAX_PALETTE || last >= MAX_PALETTE || first > last {
                return bad("invalid palette size");
            }
            c.take(8)?;
            for _ in first..=last {
                let flags = c.u16()?;
                c.take(4)?;
                if flags & 1 != 0 {
                    c.string()?;
                }
            }
        }
        // User data
        0x2020 => {
            let flags = c.u32()?;
            if flags & 1 != 0 {
                c.string()?;
            }
            if flags & 2 != 0 {
                c.take(4)?;
            }
            if flags & 4 != 0 {
                let size = c.u32()? as usize;
                if size < 8 || size - 4 > c.left() {
                    return bad("user data properties are larger than the chunk");
                }
                let maps = c.count(8)?;
                for _ in 0..maps {
                    c.u32()?;
                    properties(&mut c, 0)?;
                }
            }
        }
        // Slice
        0x2022 => {
            let keys = c.count(20)?;
            let flags = c.u32()?;
            c.u32()?;
            c.string()?;
            let key_size =
                20 + if flags & 1 != 0 { 16 } else { 0 } + if flags & 2 != 0 { 8 } else { 0 };
            c.take(keys.saturating_mul(key_size))?;
        }
        // Tileset
        0x2023 => {
            c.u32()?;
            let flags = c.u32()?;
            let tiles = u64::from(c.u32()?);
            let tw = u64::from(c.u16()?);
            let th = u64::from(c.u16()?);
            c.take(16)?;
            c.string()?;
            let need = tiles * tw * th * bpp;
            if tiles > 1 << 20 || need > MAX_IMAGE_BYTES {
                return bad("a tileset is too large");
            }
            if flags & 1 != 0 {
                c.take(8)?;
            }
            if flags & 2 != 0 {
                let n = c.u32()? as usize;
                let compressed = c.take(n)?;
                check_inflate(compressed, need)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// One property map body: count, then (name, type, value) entries.
fn properties(c: &mut Cur<'_>, depth: u32) -> Result<()> {
    if depth > MAX_PROPERTY_DEPTH {
        return bad("user data properties are nested too deeply");
    }
    let n = c.count(4)?;
    for _ in 0..n {
        c.string()?;
        let ty = c.u16()?;
        value(c, ty, depth)?;
    }
    Ok(())
}

fn value(c: &mut Cur<'_>, ty: u16, depth: u32) -> Result<()> {
    let fixed = match ty {
        0x0001..=0x0003 => 1,
        0x0004 | 0x0005 => 2,
        0x0006 | 0x0007 | 0x000A | 0x000B => 4,
        0x0008 | 0x0009 | 0x000C | 0x000E | 0x000F => 8,
        0x0010 | 0x0013 => 16,
        0x000D => return c.string(),
        0x0011 => {
            if depth > MAX_PROPERTY_DEPTH {
                return bad("user data properties are nested too deeply");
            }
            let n = c.count(1)?;
            let elem = c.u16()?;
            for _ in 0..n {
                let t = if elem == 0 { c.u16()? } else { elem };
                value(c, t, depth + 1)?;
            }
            return Ok(());
        }
        0x0012 => return properties(c, depth + 1),
        other => return bad(format!("unknown property type {other:#x}")),
    };
    c.take(fixed).map(|_| ())
}
