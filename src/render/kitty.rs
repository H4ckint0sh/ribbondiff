// src/render/kitty.rs
//! Kitty graphics protocol: transmit rasterized ribbon images,
//! display via Unicode placeholders (works in tmux with passthrough).

use std::io::Write;

pub const CHUNK_SIZE: usize = 4096;
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// Diacritic table for row/column encoding (kitty spec).
/// Index 0 → U+0305, 1 → U+030D, etc.
const DIACRITICS: [char; 297] = [/* 297-entry table from kitty docs */];

pub struct KittyRenderer {
    pub image_id: u32,
    pub cell_px: (u32, u32), // measured via CSI 16 t, else 20x40 estimate
}

impl KittyRenderer {
    /// Encode RGBA8 pixels as a kitty APC sequence (chunked base64).
    pub fn transmit_rgba(&self, w: &mut impl Write, pixels: &[u8],
                         img_w: u32, img_h: u32) -> std::io::Result<()> {
        let encoded = base64_encode(pixels);
        let mut pos = 0;
        w.write_all(b"\x1b_Ga=T,f=32,q=2,i=")?;
        write!(w, "{}", self.image_id)?;
        write!(w, ",s={},v={}", img_w, img_h)?;
        while pos < encoded.len() {
            let end = (pos + CHUNK_SIZE).min(encoded.len());
            let more = if end < encoded.len() { 1 } else { 0 };
            write!(w, ",m={};", more)?;
            w.write_all(&encoded.as_bytes()[pos..end])?;
            w.write_all(b"\x1b\\")?;
            pos = end;
        }
        Ok(())
    }

    /// Create virtual placement (no cell grid yet).
    pub fn virtual_placement(&self, w: &mut impl Write,
                             cols: u32, rows: u32) -> std::io::Result<()> {
        write!(w, "\x1b_Ga=p,U=1,i={},c={},r={}\x1b\\",
               self.image_id, cols, rows)
    }

    /// Emit one row of placeholder cells. Row/col encoded via diacritics;
    /// image ID encoded in foreground color (24-bit).
    pub fn placeholder_row(&self, w: &mut impl Write,
                           row: usize, cols: usize) -> std::io::Result<()> {
        write!(w, "\x1b[38;2;{};{};{}m",
               (self.image_id >> 16) & 0xFF,
               (self.image_id >> 8) & 0xFF,
               self.image_id & 0xFF)?;
        for col in 0..cols {
            w.write_all(PLACEHOLDER.encode_utf8(&mut [0; 4]).as_bytes())?;
            if let Some(&d) = DIACRITICS.get(row) { write!(w, "{}", d)?; }
            if let Some(&d) = DIACRITICS.get(col) { write!(w, "{}", d)?; }
        }
        w.write_all(b"\x1b[39m")
    }
}

fn base64_encode(data: &[u8]) -> String { /* standard base64 */ }
