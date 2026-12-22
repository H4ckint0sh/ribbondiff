use super::gutter::Gutter;
use super::cells::row_string;
use crate::diff::{diff_blocks, Block, ChangeKind, Line};
use crate::theme::{paint, Theme};
use crossterm::style::Color;

pub struct View {
    pub left: Vec<Line>,
    pub right: Vec<Line>,
    pub blocks: Vec<Block>,
    pub scroll: usize,
    pub gutter_width: usize,
    pub theme: Theme,
    pub left_name: String,
    pub right_name: String,
}

impl View {
    pub fn load(left_doc: &str, right_doc: &str, ignore_ws: bool,
                left_name: &str, right_name: &str) -> Self {
        let left = crate::diff::lines(left_doc);
        let right = crate::diff::lines(right_doc);
        let blocks = diff_blocks(&left, &right, ignore_ws);
        View {
            left, right, blocks,
            scroll: 0,
            gutter_width: 9,
            theme: Theme::default(),
            left_name: left_name.to_string(),
            right_name: right_name.to_string(),
        }
    }

    pub fn build_gutter(&self, height: usize) -> Gutter {
        let mut g = Gutter::new(self.gutter_width, height);
        for b in &self.blocks {
            if b.kind == ChangeKind::Equal { continue; }
            g.route(b, b.left.start, b.right.start, self.scroll);
        }
        g
    }

    pub fn render_rows(&self, width: usize, height: usize) -> Vec<String> {
        let g = self.build_gutter(height);
        let mut rows = Vec::with_capacity(height);
        let pane_w = (width.saturating_sub(self.gutter_width)) / 2;

        for row in 0..height {
            let ly = self.scroll + row;
            let ry = self.scroll + row;

            let left_txt = self.left.get(ly)
                .map(|l| pad(&l.text, pane_w)).unwrap_or_else(|| " ".repeat(pane_w));
            let right_txt = self.right.get(ry)
                .map(|l| pad(&l.text, pane_w)).unwrap_or_else(|| " ".repeat(pane_w));
            let gut = row_string(&g, row, &self.theme);

            let lkind = line_kind(&self.blocks, ly, true);
            let rkind = line_kind(&self.blocks, ry, false);

            let lc = paint(&left_txt, color_for(lkind, &self.theme));
            let rc = paint(&right_txt, color_for(rkind, &self.theme));
            rows.push(format!("{}{}{}", lc, gut, rc));
        }
        rows
    }

    pub fn next_hunk(&mut self) {
        let cur = self.scroll;
        for b in &self.blocks {
            if b.kind == ChangeKind::Equal { continue; }
            let start = b.left.start.min(b.right.start);
            if start > cur { self.scroll = start; return; }
        }
    }

    pub fn prev_hunk(&mut self) {
        let cur = self.scroll;
        let mut best: Option<usize> = None;
        for b in &self.blocks {
            if b.kind == ChangeKind::Equal { continue; }
            let start = b.left.start.min(b.right.start);
            if start < cur { best = Some(start); }
        }
        if let Some(s) = best { self.scroll = s; }
    }

    pub fn scroll_down(&mut self, n: usize) {
        let max = self.left.len().max(self.right.len());
        self.scroll = (self.scroll + n).min(max.saturating_sub(1));
    }

    pub fn scroll_up(&mut self, n: usize) {
        self.scroll = self.scroll.saturating_sub(n);
    }

    pub fn goto_top(&mut self) { self.scroll = 0; }
    pub fn goto_bottom(&mut self) {
        let m = self.left.len().max(self.right.len());
        self.scroll = m.saturating_sub(1);
    }

    pub fn header(&self, width: usize) -> String {
        let l = format!(" {} ", self.left_name);
        let r = format!(" {} ", self.right_name);
        let gap = width.saturating_sub(l.len() + r.len());
        format!("{}{}{}", paint(&l, self.theme.header),
                          " ".repeat(gap), paint(&r, self.theme.header))
    }
}

fn pad(s: &str, w: usize) -> String {
    let mut out: String = s.chars().take(w).collect();
    let len = out.chars().count();
    if len < w { out.push_str(&" ".repeat(w - len)); }
    out
}

fn color_for(k: ChangeKind, t: &Theme) -> Color {
    match k {
        ChangeKind::Add => t.add,
        ChangeKind::Delete => t.delete,
        ChangeKind::Change => t.change,
        ChangeKind::Equal => t.plain,
    }
}

fn line_kind(blocks: &[Block], line: usize, is_left: bool) -> ChangeKind {
    for b in blocks {
        let r = if is_left { &b.left } else { &b.right };
        if line >= r.start && line < r.end { return b.kind; }
    }
    ChangeKind::Equal
}
