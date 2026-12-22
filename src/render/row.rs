//! Turns laid-out lines into terminal text.
use super::hunk::{Cell, Hunk};
use super::kitty::{id_color, placeholder, placeholders, Kitty, TILE_ROWS};
use super::ribbon::{block_cell, Ribbon, CELL_SHAPE};
use crate::config::Rgb;
use crate::theme::{Kind, Palette, Span};
use std::fmt::Write;
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub under: Option<Rgb>,
}

/// Builds one line of styled text, emitting codes only where the style changes.
pub struct Line<'a> {
    out: String,
    style: Style,
    color: bool,
    /// lazygit drops underline colours, and a terminal may adjust text colours for contrast, so
    /// there blanks show the line as an image instead: its id for each colour.
    line_images: Option<&'a [(Rgb, u32)]>,
}

impl Line<'_> {
    pub fn put(&mut self, text: &str, style: Style) {
        for c in text.chars() {
            self.push(c, style);
        }
    }

    fn push(&mut self, c: char, mut style: Style) {
        let mut glyph = [c, '\0', '\0'];
        if let (Some(images), Some(under)) = (self.line_images, style.under.take_if(|_| self.line_images.is_some())) {
            if c == ' ' {
                // the line looks the same in every column, so one image cell is enough
                let image = images.iter().find(|i| i.0 == under);
                glyph = image.map_or(['▁', '\0', '\0'], |_| placeholder(0, 0));
                style = Style { fg: Some(image.map_or(under, |i| id_color(i.1))), bg: style.bg, ..Style::default() };
            }
        }
        if self.color && style != self.style {
            self.out.push_str("\x1b[0");
            for (on, code) in [(style.bold, ";1"), (style.italic, ";3"), (style.under.is_some(), ";4")] {
                if on {
                    self.out.push_str(code);
                }
            }
            for (color, code) in [(style.fg, 38), (style.bg, 48), (style.under, 58)] {
                if let Some(Rgb(r, g, b)) = color {
                    write!(self.out, ";{code};2;{r};{g};{b}").expect("write to string");
                }
            }
            self.out.push('m');
            self.style = style;
        }
        self.out.extend(glyph.into_iter().filter(|c| *c != '\0'));
    }

    fn raw(&mut self, s: &str) {
        self.reset();
        self.out.push_str(s);
    }

    fn reset(&mut self) {
        if self.style != Style::default() {
            self.out.push_str("\x1b[0m");
            self.style = Style::default();
        }
    }

    pub fn finish(mut self) -> String {
        self.reset();
        self.out
    }
}

/// How to draw rows: colours, sizes and the ribbon column.
pub struct Painter {
    pub palette: Palette,
    pub color: bool,
    pub lazygit: bool,
    /// Images of the insertion line, by colour; only used in lazygit.
    pub line_images: Vec<(Rgb, u32)>,
    pub kitty: Option<Kitty>,
    /// Digits of the left and right line numbers, 0 = no line numbers.
    pub digits: [usize; 2],
    pub width: usize,
}

/// Colour behind a line number: the ribbon's, but deleted lines stay red inside a change.
fn gutter(c: &Cell) -> Kind {
    if c.kind == Kind::Delete { Kind::Delete } else { c.band }
}

/// Highlighted text of one side, line by line.
pub type Spans = [Vec<Span>];

impl Painter {
    pub fn line(&self) -> Line<'_> {
        Line { out: String::new(), style: Style::default(), color: self.color, line_images: self.lazygit.then_some(&self.line_images) }
    }

    pub fn conn_cols(&self) -> usize {
        match &self.kitty {
            Some(k) => k.shape.cols,
            None if self.color => CELL_SHAPE.cols,
            None => 3,
        }
    }

    fn num_cols(&self) -> usize {
        self.digits.iter().map(|d| if *d == 0 { 0 } else { d + 1 }).sum()
    }

    /// Text columns of the left and right side.
    pub fn text_cols(&self) -> (usize, usize) {
        let rest = self.width.saturating_sub(self.conn_cols() + self.num_cols() + 2).max(2);
        (rest / 2, rest - rest / 2)
    }

    fn separator(&self, l: &mut Line, cell: Option<&Cell>) {
        let band = cell.and_then(|c| self.palette.band(c.band));
        let under = cell.and_then(|c| c.under).and_then(|k| self.palette.band(k));
        match band {
            // a band runs through the separator
            Some(_) => l.push(' ', Style { bg: band, ..Style::default() }),
            // in lazygit only blanks can carry the line
            None => l.push(if self.lazygit && under.is_some() { ' ' } else { '│' }, Style { fg: Some(self.palette.separator), under, ..Style::default() }),
        }
    }

    fn number(&self, l: &mut Line, cell: Option<&Cell>, left: bool) {
        let w = self.digits[if left { 0 } else { 1 }];
        if w == 0 {
            return;
        }
        let num = cell.map_or(String::new(), |c| c.num.to_string());
        let text = if left { format!(" {num:<w$}") } else { format!("{num:>w$} ") };
        let style = cell.map_or(Style::default(), |c| Style {
            // numbers of added and deleted lines stand out, changed ones do not
            fg: Some(match gutter(c) {
                k if c.cursor || (c.selected && k != Kind::Conflict) => self.palette.header,
                // a line next to the conflict, only in its background
                Kind::Conflict if !c.selected => self.palette.on_strong(self.palette.line_number),
                Kind::Add | Kind::Delete | Kind::Conflict => self.palette.fg,
                _ => self.palette.line_number,
            }),
            bg: self.palette.band(gutter(c)),
            bold: c.selected,
            under: c.under.and_then(|k| self.palette.band(k)),
            ..Style::default()
        });
        l.put(&text, style);
    }

    /// Make the ribbon column fit ribbons that climb up to `climb` rows.
    pub fn fit_ribbons(&mut self, climb: impl Iterator<Item = f64>) {
        // a narrow terminal needs its columns for the text
        let climb = if self.width < 100 { 0.0 } else { climb.fold(0.0, f64::max) };
        if let Some(k) = &mut self.kitty {
            k.fit(climb);
        }
    }

    /// Make the number columns fit these hunks.
    pub fn fit_numbers<'a>(&mut self, hunks: impl Iterator<Item = &'a Hunk> + Clone) {
        let digits = |cells: &mut dyn Iterator<Item = &'a Cell>| cells.map(|c| c.num).max().unwrap_or(1).to_string().len();
        self.digits = [digits(&mut hunks.clone().flat_map(|h| &h.left)), digits(&mut hunks.flat_map(|h| &h.right))];
    }

    /// Highlighted text in exactly `width` columns, skipping the first `skip` columns.
    fn text(&self, l: &mut Line, cell: Option<&Cell>, spans: &[Span], width: usize, skip: usize) {
        let Some(cell) = cell else { return l.put(&" ".repeat(width), Style::default()) };
        let p = &self.palette;
        let under = cell.under.and_then(|k| p.band(k));
        let bg = |i: usize| {
            if cell.tail.is_some_and(|t| i >= t) {
                Some(p.add)
            } else if cell.emph.iter().any(|(a, b)| (*a..*b).contains(&i)) {
                Some(p.emphasis(cell.kind))
            } else {
                p.band(cell.kind)
            }
        };
        let total: usize = cell.text.chars().map(|c| c.width().unwrap_or(0)).sum();
        let cut = total > skip + width;
        let room = if cut { width.saturating_sub(1) } else { width };
        let (mut i, mut col, mut used) = (0, 0, 0);
        'spans: for s in spans {
            for c in s.text.chars() {
                let w = c.width().unwrap_or(0);
                let bg = bg(i);
                let fg = match cell.kind {
                    Kind::Conflict if bg == Some(p.emphasis(cell.kind)) => p.fg,
                    Kind::Conflict => p.on_strong(s.fg),
                    _ => s.fg,
                };
                let style = Style { fg: Some(fg), bg, bold: s.bold, italic: s.italic, under };
                if col >= skip {
                    if used + w > room {
                        break 'spans;
                    }
                    l.push(c, style);
                    used += w;
                } else if col + w > skip {
                    // half of a wide character is scrolled away
                    l.push(' ', style);
                    used += 1;
                }
                col += w;
                i += 1;
            }
        }
        let end = if cell.tail.is_some() { Some(p.add) } else { p.band(cell.fill) };
        let style = Style { fg: Some(p.line_number), bg: end, under, ..Style::default() };
        while used < room {
            l.push(' ', style);
            used += 1;
        }
        if cut && width > 0 {
            l.push('…', style);
        }
    }

    /// The ribbon column for `rows` rows, and the ids of the images it uses.
    pub fn connectors(&mut self, ribbons: &[Ribbon], rows: usize) -> (Vec<String>, Vec<u32>) {
        let cols = self.conn_cols();
        let mut out = Vec::with_capacity(rows);
        let mut ids = Vec::new();
        for top in (0..rows).step_by(TILE_ROWS) {
            let n = TILE_ROWS.min(rows - top);
            let tile: Vec<Ribbon> = ribbons.iter().map(|r| r.shifted(top as f64, top as f64)).filter(|r| r.visible(n)).collect();
            if tile.is_empty() || !self.color {
                out.extend(std::iter::repeat_n(" ".repeat(cols), n));
                continue;
            }
            // if the terminal stops taking images, block characters still show the ribbons
            if let Some(id) = self.kitty.as_mut().and_then(|k| k.send(&tile, n, &self.palette).ok()) {
                out.extend((0..n).map(|y| placeholders(id, y, cols)));
                ids.push(id);
                continue;
            }
            for y in 0..n {
                let mut l = self.line();
                for x in 0..cols {
                    let (glyph, kind) = block_cell(x, y, &tile);
                    let c = self.palette.band(kind);
                    match glyph {
                        None => l.push(' ', Style { bg: c, ..Style::default() }),
                        Some(' ') => l.push(' ', Style::default()),
                        Some(g) => l.push(g, Style { fg: c, ..Style::default() }),
                    }
                }
                out.push(l.finish());
            }
        }
        (out, ids)
    }

    /// `text│num ribbon num│text`: the numbers sit next to the ribbons, like diffbandit's.
    pub fn side_by_side(&self, l: Option<(&Cell, &[Span])>, r: Option<(&Cell, &[Span])>, conn: &str, skip: usize) -> String {
        let (lw, rw) = self.text_cols();
        let (lc, rc) = (l.map(|l| l.0), r.map(|r| r.0));
        let mut line = self.line();
        self.text(&mut line, lc, l.map_or(&[], |l| l.1), lw, skip);
        self.separator(&mut line, lc);
        self.number(&mut line, lc, true);
        if self.color {
            line.raw(conn);
        } else {
            let mark = |c: Option<&Cell>| match c.map(|c| c.kind) {
                Some(Kind::Change) => '~',
                Some(Kind::Delete) => '-',
                Some(Kind::Conflict) => '!',
                Some(Kind::Add) => '+',
                _ => ' ',
            };
            line.put(&format!("{} {}", mark(lc), mark(rc)), Style::default());
        }
        self.number(&mut line, rc, false);
        self.separator(&mut line, rc);
        self.text(&mut line, rc, r.map_or(&[], |r| r.1), rw, skip);
        line.finish()
    }

    /// Text columns of the three panes of a merge.
    pub fn merge_cols(&self) -> [usize; 3] {
        // around the text: 3 separators and line numbers, 2 arrows and 2 ribbon columns
        let nums: usize = [0, 1, 1].iter().map(|i| self.digits[*i]).map(|d| if d == 0 { 0 } else { d + 1 }).sum();
        let rest = self.width.saturating_sub(2 * self.conn_cols() + nums + 6).max(3);
        [rest / 3, rest - 2 * (rest / 3), rest / 3]
    }

    /// `local│num» ribbon num│result│ribbon «num│remote`; an arrow marks where a change can be taken.
    pub fn merge_row(&self, panes: [Option<(&Cell, &[Span])>; 3], conn: [&str; 2], arrows: [bool; 2], skip: usize) -> String {
        let [lw, mw, rw] = self.merge_cols();
        let cell = |i: usize| panes[i].map(|p| p.0);
        let spans = |i: usize| panes[i].map_or(&[][..], |p| p.1);
        let arrow = |line: &mut Line, on: bool, glyph: char, c: Option<&Cell>| {
            let bg = c.and_then(|c| self.palette.band(gutter(c)));
            let under = c.and_then(|c| c.under).and_then(|k| self.palette.band(k));
            line.push(if on { glyph } else { ' ' }, Style { fg: Some(self.palette.header), bg, bold: true, under, ..Style::default() });
        };
        let mut line = self.line();
        self.text(&mut line, cell(0), spans(0), lw, skip);
        self.separator(&mut line, cell(0));
        self.number(&mut line, cell(0), true);
        arrow(&mut line, arrows[0], '»', cell(0));
        line.raw(conn[0]);
        self.number(&mut line, cell(1), false);
        self.separator(&mut line, cell(1));
        self.text(&mut line, cell(1), spans(1), mw, skip);
        self.separator(&mut line, cell(1));
        line.raw(conn[1]);
        arrow(&mut line, arrows[1], '«', cell(2));
        self.number(&mut line, cell(2), false);
        self.separator(&mut line, cell(2));
        self.text(&mut line, cell(2), spans(2), rw, skip);
        line.finish()
    }

    /// One full-width line: `[num] num│text`, with a +/- mark when there is no colour.
    pub fn single(&self, cell: &Cell, spans: &[Span], nums: &[Option<usize>]) -> String {
        let mut line = self.line();
        let band = self.palette.band(cell.kind);
        let mut used = 1;
        let w = self.digits[0].max(self.digits[1]);
        if w > 0 {
            for n in nums {
                let n = n.map_or(String::new(), |n| n.to_string());
                let fg = if band.is_none() { self.palette.line_number } else { self.palette.fg };
                line.put(&format!("{n:>w$} "), Style { fg: Some(fg), bg: band, ..Style::default() });
                used += w + 1;
            }
        }
        if self.color {
            let plain = Cell { under: None, ..cell.clone() };
            self.separator(&mut line, Some(&plain));
            self.text(&mut line, Some(&plain), spans, self.width.saturating_sub(used), 0);
        } else {
            line.push(' ', Style::default());
            self.text(&mut line, Some(cell), spans, self.width.saturating_sub(used), 0);
        }
        line.finish()
    }

    /// Every row of `hunk` side by side.
    pub fn hunk(&mut self, hunk: &Hunk, left: &Spans, right: &Spans) -> String {
        if self.lazygit && self.line_images.is_empty() {
            for kind in [Kind::Add, Kind::Delete] {
                let line = Ribbon { lt: 1.0, lb: 1.0, rt: 1.0, rb: 1.0, kind };
                let id = self.kitty.as_mut().and_then(|k| k.send(&[line], 1, &self.palette).ok());
                self.line_images.extend(self.palette.band(kind).zip(id));
            }
        }
        let (conn, _) = self.connectors(&hunk.ribbons, hunk.rows());
        let mut out = String::new();
        for (y, conn) in conn.iter().enumerate() {
            let l = hunk.left.get(y).map(|c| (c, left[y].as_slice()));
            let r = hunk.right.get(y).map(|c| (c, right[y].as_slice()));
            out.push_str(&self.side_by_side(l, r, conn, 0));
            out.push('\n');
        }
        out
    }

    /// `text` cut or padded to `width` columns in one style.
    pub fn fitted(&self, text: &str, width: usize, style: Style) -> String {
        let mut line = self.line();
        line.put(&fit(text, width), style);
        line.finish()
    }

    /// A line of differently styled parts, each with its width.
    pub fn parts(&self, parts: &[(&str, usize, Style)]) -> String {
        let mut line = self.line();
        for (text, width, style) in parts {
            line.put(&fit(text, *width), *style);
        }
        line.finish()
    }

    /// Title bar: file name(s) and line counts.
    pub fn title(&self, old: &str, new: &str, (added, removed): (usize, usize)) -> String {
        let p = &self.palette;
        let name = match (old, new) {
            ("/dev/null", n) => format!("{n}  new file"),
            (o, "/dev/null") => format!("{o}  deleted"),
            (o, n) if o == n => n.to_string(),
            (o, n) => format!("{o} → {n}"),
        };
        let (plus, minus) = (format!("+{added}"), format!("-{removed} "));
        let base = Style { bg: Some(p.header_bg), ..Style::default() };
        let mut line = self.line();
        let left = self.width.saturating_sub(plus.len() + minus.len() + 1);
        line.put(&fit(&format!(" {}", crate::render::hunk::printable(&name)), left), Style { fg: Some(p.header), bold: true, ..base });
        line.put(&plus, Style { fg: Some(p.fg), bg: Some(p.add), ..base });
        line.put(" ", base);
        line.put(&minus, Style { fg: Some(p.fg), bg: Some(p.delete), ..base });
        line.finish()
    }
}

/// Cut `s` to `width` columns, marking the cut with `…`, or pad it with spaces.
pub fn fit(s: &str, width: usize) -> String {
    let w = |s: &str| s.chars().map(|c| c.width().unwrap_or(0)).sum::<usize>();
    if w(s) <= width {
        return format!("{s}{}", " ".repeat(width - w(s)));
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if used + cw + 1 > width {
            break;
        }
        out.push(c);
        used += cw;
    }
    if width > 0 {
        out.push('…');
        used += 1;
    }
    out + &" ".repeat(width.saturating_sub(used))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::theme::Highlighter;

    fn width(s: &str) -> usize {
        let mut skip = false;
        s.chars()
            .filter(|c| {
                if *c == '\x1b' {
                    skip = true;
                }
                let keep = !skip;
                if *c == 'm' {
                    skip = false;
                }
                keep
            })
            .map(|c| c.width().unwrap_or(0))
            .sum()
    }

    #[test]
    fn every_row_is_exactly_as_wide_as_the_terminal() {
        let hl = Highlighter::new(&Config::default()).unwrap();
        let h = Hunk::from_files("fn a() {}\nlet wide = \"日本語日本語日本語\";\nx\n", "fn a() {}\nlet wide = \"日本語日本\";\nnew line here\nand one more\nx\n", false, true);
        let sides = [&h.left, &h.right].map(|v| hl.lines("a.rs", v.iter().map(|c| c.text.as_str())));
        for width_ in [40, 57, 120] {
            for color in [false, true] {
                for digits in [[0, 0], [2, 3]] {
                    let mut p = Painter { palette: hl.palette.clone(), color, lazygit: false, line_images: Vec::new(), kitty: None, digits, width: width_ };
                    for l in p.hunk(&h, &sides[0], &sides[1]).lines() {
                        assert_eq!(width(l), width_, "{l:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn lazygit_shows_the_line_in_blanks_without_underline() {
        let hl = Highlighter::new(&Config::default()).unwrap();
        let line_images = vec![(Rgb(1, 2, 3), 0x040506)];
        let p = Painter { palette: hl.palette, color: true, lazygit: true, line_images, kitty: None, digits: [0; 2], width: 80 };
        let mut l = p.line();
        l.put("a b", Style { fg: Some(Rgb(9, 9, 9)), under: Some(Rgb(1, 2, 3)), ..Style::default() });
        l.put(" ", Style { under: Some(Rgb(7, 7, 7)), ..Style::default() });
        assert_eq!(l.finish(), "\x1b[0;38;2;9;9;9ma\x1b[0;38;2;4;5;6m\u{10EEEE}\u{305}\u{305}\x1b[0;38;2;9;9;9mb\x1b[0;38;2;7;7;7m▁\x1b[0m");
    }

    #[test]
    fn fit_cuts_and_pads() {
        assert_eq!(fit("abcdef", 4), "abc…");
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("日本語", 4), "日… ");
        assert_eq!(fit("ab", 0), "");
    }
}
