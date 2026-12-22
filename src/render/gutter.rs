use crate::diff::{Block, ChangeKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GutterCell {
    Blank, Vertical, Horizontal,
    CornerTL, CornerTR, CornerBL, CornerBR,
    WedgeRight, WedgeLeft,
}

#[derive(Clone)]
pub struct Gutter {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Vec<GutterCell>>,
    pub kinds: Vec<Vec<ChangeKind>>,
}

impl Gutter {
    pub fn new(width: usize, height: usize) -> Self {
        Gutter {
            width, height,
            cells: vec![vec![GutterCell::Blank; width]; height],
            kinds: vec![vec![ChangeKind::Equal; width]; height],
        }
    }

    pub fn route(&mut self, block: &Block, y_left: usize, y_right: usize, scroll: usize) {
        let yl = y_left.saturating_sub(scroll);
        let yr = y_right.saturating_sub(scroll);
        let kind = block.kind;
        match kind {
            ChangeKind::Equal => {}
            ChangeKind::Delete => {
                if yl < self.height { self.set(yl, 0, GutterCell::WedgeRight, kind); }
                self.curve(yl, yr, kind);
            }
            ChangeKind::Add => {
                if yr < self.height { self.set(yr, self.width - 1, GutterCell::WedgeLeft, kind); }
                self.curve(yl, yr, kind);
            }
            ChangeKind::Change => { self.curve(yl, yr, kind); }
        }
    }

    fn set(&mut self, y: usize, x: usize, c: GutterCell, k: ChangeKind) {
        if y < self.height && x < self.width {
            self.cells[y][x] = c;
            self.kinds[y][x] = k;
        }
    }

    fn curve(&mut self, y1: usize, y2: usize, kind: ChangeKind) {
        let (lo, hi) = (y1.min(y2), y1.max(y2));
        let mid = self.width / 2;
        for y in lo..=hi.min(self.height.saturating_sub(1)) {
            self.set(y, mid, GutterCell::Vertical, kind);
        }
        if y1 < self.height {
            let corner = if y1 <= y2 { GutterCell::CornerTL } else { GutterCell::CornerBL };
            self.set(y1, mid, corner, kind);
        }
        if y2 < self.height {
            let corner = if y2 >= y1 { GutterCell::CornerBR } else { GutterCell::CornerTR };
            self.set(y2, mid, corner, kind);
        }
    }
}
