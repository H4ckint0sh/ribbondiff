//! Ribbon geometry and drawing, ported from diffbandit.nvim's `connector/curves.lua`,
//! `connector/width.lua` and `kitty/raster.lua` (Apache-2.0), which model IntelliJ's diff
//! divider: two cubic curves (top and bottom edge) filled between.
use crate::config::Rgb;
use crate::theme::{Kind, Palette};

/// Joins left lines [lt, lb) to right lines [rt, rb), in rows from the top of the drawing.
/// An empty range is an insertion point between two rows. Values outside the drawing are
/// kept, so a ribbon that leaves the screen keeps its true shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ribbon {
    pub lt: f64,
    pub lb: f64,
    pub rt: f64,
    pub rb: f64,
    pub kind: Kind,
}

impl Ribbon {
    pub fn shifted(self, left: f64, right: f64) -> Ribbon {
        Ribbon { lt: self.lt - left, lb: self.lb - left, rt: self.rt - right, rb: self.rb - right, ..self }
    }

    pub fn visible(&self, rows: usize) -> bool {
        // an insertion line sits just above its boundary, so a boundary at `rows` still shows
        (self.lb > 0.0 || self.rb > 0.0) && (self.lt <= rows as f64 || self.rt <= rows as f64)
    }
}

/// Curve width in line heights: diffbandit's fixed width for short climbs, wider for steep
/// ones, where the gaps between ribbons would shrink to hairlines.
pub fn curve_lines(climb: f64, (least, most): (f64, f64)) -> f64 {
    (least + (climb - 6.0).max(0.0) * 0.1).min(most.max(least))
}

/// Width of the drawing. The band runs flat over the outer cells, so it joins the line
/// numbers without a kink, and curves only over the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub cols: usize,
    /// Curve start and width in columns.
    pub x0: f64,
    pub w: f64,
}

impl Shape {
    /// A curve `lines` line heights wide in the fewest cells that hold it, plus a flat cell
    /// on each side.
    pub fn for_cell((cw, ch): (usize, usize), lines: f64) -> Shape {
        let w = (lines * ch as f64 / cw as f64).clamp(1.0, 40.0);
        let inner = (w - 1e-9).ceil();
        Shape { cols: inner as usize + 2, x0: 1.0 + (inner - w) / 2.0, w }
    }

    /// How far an edge has moved from its left to its right height (0..1) at column `x`:
    /// IntelliJ's cubic with control points at 30% and 70% of the width.
    pub fn progress(&self, x: f64) -> f64 {
        let u = (x - self.x0) / self.w;
        if u <= 0.0 {
            return 0.0;
        }
        if u >= 1.0 {
            return 1.0;
        }
        const C: f64 = 0.3;
        let bx = |t: f64| 3.0 * C * (1.0 - t).powi(2) * t + 3.0 * (1.0 - C) * (1.0 - t) * t * t + t * t * t;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if bx(mid) < u { lo = mid } else { hi = mid }
        }
        3.0 * lo * lo - 2.0 * lo * lo * lo
    }
}

/// Insertion line: thickness, and the gap between its bottom and the row boundary, in the
/// same unit as the heights passed to `edges`.
#[derive(Clone, Copy, Debug)]
pub struct Stroke {
    pub thickness: f64,
    pub offset: f64,
}

/// Top and bottom of the ribbon at progress `s`, with row height `ch`. An empty side becomes
/// a line where the terminal draws the underline of the row above it, and the band is never
/// thinner than that line.
fn edges(r: &Ribbon, s: f64, ch: f64, line: Stroke) -> (f64, f64) {
    let side = |t: f64, b: f64| {
        if b > t { (t * ch, b * ch) } else { (t * ch - line.offset - line.thickness, t * ch - line.offset) }
    };
    let ((lt, lb), (rt, rb)) = (side(r.lt, r.lb), side(r.rt, r.rb));
    let (t, b) = (lt + (rt - lt) * s, lb + (rb - lb) * s);
    let pad = ((line.thickness - (b - t)) / 2.0).max(0.0);
    (t - pad, b + pad)
}

/// Draw `ribbons` as `rows` rows of `cell`-sized cells: straight-alpha RGBA, width, height.
/// Each pixel column takes 4 samples of the curve and exact vertical coverage.
pub fn rasterize(ribbons: &[Ribbon], shape: Shape, rows: usize, cell: (usize, usize), line: Stroke, color: impl Fn(Kind) -> Option<Rgb>) -> (Vec<u8>, usize, usize) {
    const SUB: usize = 4;
    let (cw, ch) = cell;
    let (w, h) = (shape.cols * cw, rows * ch);
    let mut px = vec![0u8; w * h * 4];
    let s: Vec<f64> = (0..w * SUB).map(|i| shape.progress((i as f64 + 0.5) / (SUB * cw) as f64)).collect();
    let line = Stroke { thickness: (line.thickness * ch as f64).max(1.0), offset: line.offset * ch as f64 };
    for r in ribbons {
        let Some(c) = color(r.kind) else { continue };
        for x in 0..w {
            let spans: [(f64, f64); SUB] = std::array::from_fn(|k| edges(r, s[x * SUB + k], ch as f64, line));
            let lo = spans.iter().map(|p| p.0).fold(f64::MAX, f64::min).max(0.0);
            let hi = spans.iter().map(|p| p.1).fold(f64::MIN, f64::max).min(h as f64);
            if hi <= lo {
                continue;
            }
            for py in lo.floor() as usize..hi.ceil() as usize {
                let y = py as f64;
                let cov = spans.iter().map(|(t, b)| (b.min(y + 1.0) - t.max(y)).max(0.0)).sum::<f64>() / SUB as f64;
                blend(&mut px[(py * w + x) * 4..][..4], c, cov);
            }
        }
    }
    (px, w, h)
}

/// Straight-alpha source-over of colour `c` at coverage `a`.
fn blend(px: &mut [u8], c: Rgb, a: f64) {
    if a <= 0.0 {
        return;
    }
    let under = px[3] as f64 / 255.0 * (1.0 - a);
    let out = a + under;
    for (p, v) in px.iter_mut().zip([c.0, c.1, c.2]) {
        *p = ((v as f64 * a + *p as f64 * under) / out).round() as u8;
    }
    px[3] = (out * 255.0).round() as u8;
}

/// Shape used when ribbons are drawn with block characters.
pub const CELL_SHAPE: Shape = Shape { cols: 7, x0: 1.0, w: 5.0 };

/// Block character and its colour for cell (`x`, `y`), for terminals without images: the
/// cell is sampled 8x8 against the ribbon covering it most and matched to the closest block
/// element. `None` as the character means a fully covered cell.
pub fn block_cell(x: usize, y: usize, ribbons: &[Ribbon]) -> (Option<char>, Kind) {
    let s: [f64; 8] = std::array::from_fn(|i| CELL_SHAPE.progress(x as f64 + (i as f64 + 0.5) / 8.0));
    let line = Stroke { thickness: 1.0 / 8.0, offset: 0.0 };
    let mask = |r: &Ribbon| -> [bool; 64] {
        std::array::from_fn(|j| {
            let (t, b) = edges(r, s[j % 8], 1.0, line);
            let at = y as f64 + ((j / 8) as f64 + 0.5) / 8.0;
            t <= at && at < b
        })
    };
    let count = |m: &[bool; 64]| m.iter().filter(|b| **b).count();
    let best = ribbons.iter().map(|r| (mask(r), r.kind)).max_by_key(|(m, _)| count(m)).filter(|(m, _)| count(m) > 0);
    let Some((covered, kind)) = best else { return (Some(' '), Kind::Context) };

    const LOWER: [char; 7] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇'];
    const LEFT: [char; 7] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    type Glyph = (Option<char>, Box<dyn Fn(usize, usize) -> bool>);
    let mut glyphs: Vec<Glyph> = vec![
        (Some(' '), Box::new(|_, _| false)),
        (None, Box::new(|_, _| true)),
        (Some('▔'), Box::new(|_, y| y < 1)),
        (Some('▀'), Box::new(|_, y| y < 4)),
        (Some('▕'), Box::new(|x, _| x >= 7)),
        (Some('▐'), Box::new(|x, _| x >= 4)),
        (Some('◢'), Box::new(|x, y| x + y > 7)),
        (Some('◣'), Box::new(|x, y| y > x)),
        (Some('◤'), Box::new(|x, y| x + y < 7)),
        (Some('◥'), Box::new(|x, y| x > y)),
    ];
    for i in 1..8 {
        glyphs.push((Some(LOWER[i - 1]), Box::new(move |_, y| y >= 8 - i)));
        glyphs.push((Some(LEFT[i - 1]), Box::new(move |x, _| x < i)));
    }
    let misses = |g: &Glyph| (0..64).filter(|j| g.1(j % 8, j / 8) != covered[*j]).count();
    (glyphs.iter().min_by_key(|g| misses(g)).and_then(|g| g.0), kind)
}

/// Colours of image pixels in Display P3: Ghostty on macOS converts text colours from sRGB
/// but shows image pixels as they are, so the same value would look different in a ribbon.
pub fn srgb_to_display_p3(c: Rgb) -> Rgb {
    const M: [[f64; 3]; 3] = [[0.8224621, 0.1775380, 0.0], [0.0331941, 0.9668058, 0.0], [0.0170827, 0.0723974, 0.9105199]];
    let lin = [c.0, c.1, c.2].map(|v| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let [r, g, b] = M.map(|m| {
        let v = (m[0] * lin[0] + m[1] * lin[1] + m[2] * lin[2]).clamp(0.0, 1.0);
        let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    });
    Rgb(r, g, b)
}

/// Image colour of `kind`.
pub fn image_color(p: &Palette, kind: Kind, p3: bool) -> Option<Rgb> {
    p.band(kind).map(|c| if p3 { srgb_to_display_p3(c) } else { c })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: Stroke = Stroke { thickness: 1.0 / 18.0, offset: 1.0 / 18.0 };

    fn draw(r: Ribbon) -> (Vec<u8>, usize, usize) {
        rasterize(&[r], Shape::for_cell((9, 18), 1.45), 6, (9, 18), LINE, |_| Some(Rgb(10, 20, 30)))
    }

    /// Fully covered pixel rows of column `x`.
    fn solid(px: &[u8], w: usize, h: usize, x: usize) -> Vec<usize> {
        (0..h).filter(|y| px[(y * w + x) * 4 + 3] == 255).collect()
    }

    #[test]
    fn band_fills_whole_rows_at_both_edges() {
        let (px, w, h) = draw(Ribbon { lt: 1.0, lb: 2.0, rt: 2.0, rb: 5.0, kind: Kind::Change });
        for x in 0..9 {
            assert_eq!(solid(&px, w, h, x), (18..36).collect::<Vec<_>>());
            assert_eq!(solid(&px, w, h, w - 1 - x), (36..90).collect::<Vec<_>>());
        }
        // nothing but the ribbon colour is ever drawn
        assert!(px.chunks(4).all(|p| p[3] == 0 || p[..3] == [10, 20, 30]));
    }

    #[test]
    fn insertion_side_ends_as_a_line_at_the_underline() {
        let (px, w, h) = draw(Ribbon { lt: 2.0, lb: 2.0, rt: 2.0, rb: 5.0, kind: Kind::Add });
        assert_eq!(solid(&px, w, h, 0), vec![34]);
        assert_eq!(solid(&px, w, h, w - 1), (36..90).collect::<Vec<_>>());
    }

    #[test]
    fn tiles_join_exactly() {
        let r = Ribbon { lt: 0.0, lb: 3.0, rt: 2.0, rb: 6.0, kind: Kind::Change };
        let shape = Shape::for_cell((9, 18), 1.45);
        let part = |r: Ribbon, rows| rasterize(&[r], shape, rows, (9, 18), LINE, |_| Some(Rgb(1, 2, 3))).0;
        let mut joined = part(r, 2);
        joined.extend(part(r.shifted(2.0, 2.0), 4));
        assert!(joined == part(r, 6));
    }

    #[test]
    fn curve_is_monotonic_and_flat_outside_the_middle() {
        let s = Shape::for_cell((16, 34), 1.45);
        assert_eq!((s.progress(1.0), s.progress(s.cols as f64 - 1.0)), (0.0, 1.0));
        assert!((s.progress(s.cols as f64 / 2.0) - 0.5).abs() < 1e-6);
        assert!((0..100).all(|i| s.progress(i as f64 / 10.0) <= s.progress((i + 1) as f64 / 10.0)));
    }

    #[test]
    fn only_steep_ribbons_widen_the_curve() {
        assert_eq!([0.0, 6.0, 16.0, 500.0].map(|c| curve_lines(c, (1.45, 4.0))), [1.45, 1.45, 2.45, 4.0]);
        assert_eq!(curve_lines(500.0, (1.45, 0.0)), 1.45);
    }

    #[test]
    fn block_cells_follow_the_band() {
        let r = [Ribbon { lt: 0.0, lb: 2.0, rt: 0.0, rb: 2.0, kind: Kind::Change }];
        assert!((0..CELL_SHAPE.cols).all(|x| block_cell(x, 0, &r) == (None, Kind::Change)));
        assert!((0..CELL_SHAPE.cols).all(|x| block_cell(x, 3, &r) == (Some(' '), Kind::Context)));
    }
}
