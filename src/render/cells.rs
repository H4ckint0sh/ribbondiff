use super::gutter::{Gutter, GutterCell};
use crate::diff::ChangeKind;
use crate::theme::{paint, Theme};

pub fn row_string(g: &Gutter, y: usize, t: &Theme) -> String {
    let mut s = String::new();
    if y >= g.height { return " ".repeat(g.width); }
    for x in 0..g.width {
        let c = g.cells[y][x];
        let k = g.kinds[y][x];
        let (glyph, color) = match c {
            GutterCell::Blank => (" ", t.plain),
            GutterCell::Vertical => ("│", t.connector),
            GutterCell::Horizontal => ("─", t.connector),
            GutterCell::CornerTL => ("╭", t.connector),
            GutterCell::CornerTR => ("╮", t.connector),
            GutterCell::CornerBL => ("╰", t.connector),
            GutterCell::CornerBR => ("╯", t.connector),
            GutterCell::WedgeRight => ("▶", match k {
                ChangeKind::Delete => t.delete, _ => t.add,
            }),
            GutterCell::WedgeLeft => ("◀", match k {
                ChangeKind::Add => t.add, _ => t.delete,
            }),
        };
        s.push_str(&paint(glyph, color));
    }
    s
}
