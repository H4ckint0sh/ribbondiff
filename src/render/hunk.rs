//! Lines of a diff laid out diffbandit style: each side keeps its own lines with no padding,
//! and ribbons join the changed ranges wherever they sit on each side.
use super::ribbon::Ribbon;
use crate::diff::{compare_and_split, compare_lines, Range, SubBlock};
use crate::theme::Kind;
use unicode_width::UnicodeWidthChar;

/// One line on one side.
#[derive(Debug, Clone)]
pub struct Cell {
    pub text: String,
    pub num: usize,
    /// Colour behind the text.
    pub kind: Kind,
    /// Colour after the end of the text.
    pub fill: Kind,
    /// Kind of the ribbon that ends at this line, which colours the gutter.
    pub band: Kind,
    /// Changed character ranges.
    pub emph: Vec<(usize, usize)>,
    /// From this character on, the line was only added to.
    pub tail: Option<usize>,
    /// The other side has lines that attach below this one: underline it in their colour.
    pub under: Option<Kind>,
    /// Image that draws that line where the terminal's underline cannot be used.
    pub line: Option<u32>,
    /// Part of the selected change: its line number stands out.
    pub selected: bool,
    /// On the side of the change that `space` takes.
    pub cursor: bool,
}

impl Cell {
    pub fn new(text: String, num: usize, kind: Kind) -> Cell {
        Cell { text, num, kind, fill: kind, band: kind, emph: Vec::new(), tail: None, under: None, line: None, selected: false, cursor: false }
    }
}

#[derive(Default)]
pub struct Hunk {
    pub left: Vec<Cell>,
    pub right: Vec<Cell>,
    pub ribbons: Vec<Ribbon>,
    /// Unified order: context lines once (as right lines), removed before added.
    pub order: Vec<(bool, usize)>,
    /// First left and right line of each change.
    pub changes: Vec<(usize, usize)>,
    /// For each left line the right line it faces, or the one above; and the reverse.
    pub facing: (Vec<usize>, Vec<usize>),
}

/// Lines and the number of the first one.
type Numbered<'a> = (&'a [String], usize);

impl Hunk {
    /// Both files in full.
    pub fn from_files(old: &str, new: &str, ignore_ws: bool, word_diff: bool) -> Hunk {
        Hunk::from_lines((&lines(old), 1), (&lines(new), 1), ignore_ws, word_diff)
    }

    /// All of the given lines, compared.
    pub fn from_lines((a, a0): Numbered, (b, b0): Numbered, ignore_ws: bool, word_diff: bool) -> Hunk {
        Hunk::lay_out((a, a0), (b, b0), &compare(a, b, ignore_ws), 0..a.len(), word_diff)
    }

    /// The hunks of a diff with `context` unchanged lines around each change.
    pub fn split_files(old: &str, new: &str, context: usize, ignore_ws: bool, word_diff: bool) -> Vec<Hunk> {
        let (a, b) = (lines(old), lines(new));
        compare(&a, &b, ignore_ws)
            .chunk_by(|x, y| y.s1 - x.e1 <= 2 * context)
            .map(|c| {
                let rows = c[0].s1.saturating_sub(context)..(c[c.len() - 1].e1 + context).min(a.len());
                Hunk::lay_out((&a, 1), (&b, 1), c, rows, word_diff)
            })
            .collect()
    }

    /// Old lines `rows` and their counterparts; `changes` all lie within `rows`.
    fn lay_out((a, a0): Numbered, (b, b0): Numbered, changes: &[Range], rows: std::ops::Range<usize>, word_diff: bool) -> Hunk {
        let mut h = Hunk::default();
        let mut i = rows.start;
        // before the first change both sides run in step
        let mut j = changes.first().map_or(i, |c| c.s2 - (c.s1 - i));
        let end = Range { s1: rows.end, e1: rows.end, s2: 0, e2: 0 };
        for c in changes.iter().chain([&end]) {
            while i < c.s1 {
                h.order.push((false, h.right.len()));
                h.push(Some(Cell::new(a[i].clone(), a0 + i, Kind::Context)), Some(Cell::new(b[j].clone(), b0 + j, Kind::Context)));
                (i, j) = (i + 1, j + 1);
            }
            if c.e1 > c.s1 || c.e2 > c.s2 {
                h.change((&a[c.s1..c.e1], a0 + c.s1), (&b[c.s2..c.e2], b0 + c.s2), word_diff);
                (i, j) = (c.e1, c.e2);
            }
        }
        h
    }

    /// Add a pair of lines that face each other, or one line that faces nothing.
    fn push(&mut self, left: Option<Cell>, right: Option<Cell>) {
        if left.is_some() {
            self.facing.0.push(if right.is_some() { self.right.len() } else { self.right.len().saturating_sub(1) });
        }
        if right.is_some() {
            self.facing.1.push(if left.is_some() { self.left.len() } else { self.left.len().saturating_sub(1) });
        }
        self.left.extend(left);
        self.right.extend(right);
    }

    /// One changed block, with the colours and ribbons diffbandit gives it. Word matching
    /// (`compare_and_split`) finds the old and new lines that belong together. Lines left
    /// over next to changed ones are added or deleted lines inside the change's ribbon,
    /// except that lines deleted below a single change get a ribbon of their own.
    fn change(&mut self, (removed, old_num): Numbered, (added, new_num): Numbered, word_diff: bool) {
        let (m, n) = (removed.len(), added.len());
        let mut groups = if m > 0 && n > 0 { compare_and_split(&removed.join("\n"), &added.join("\n"), m, n) } else { Vec::new() };
        groups.retain(|g| g.lines.s1 < g.lines.e1 || g.lines.s2 < g.lines.e2);
        if groups.is_empty() {
            groups.push(SubBlock { lines: Range { s1: 0, e1: m, s2: 0, e2: n }, start1: 0, start2: 0, fragments: Vec::new() });
        }
        // byte offset of each line in the joined text
        let starts = |v: &[String]| -> Vec<usize> { v.iter().scan(0, |at, l| Some(std::mem::replace(at, *at + l.len() + 1))).collect() };
        let (starts1, starts2) = (starts(removed), starts(added));
        let (l0, r0) = (self.left.len(), self.right.len());
        self.changes.push((l0, r0));

        // runs of added or deleted lines, as the ribbons they would get
        let mut runs: Vec<Ribbon> = Vec::new();
        for g in &groups {
            let r = g.lines;
            let pairs = (r.e1 - r.s1).min(r.e2 - r.s2);
            for i in 0..pairs {
                let (li, ri) = (r.s1 + i, r.s2 + i);
                let mut left = Cell::new(removed[li].clone(), old_num + li, Kind::Change);
                let mut right = Cell::new(added[ri].clone(), new_num + ri, Kind::Change);
                for f in g.fragments.iter().filter(|_| word_diff) {
                    left.emph.extend(within(&left.text, starts1[li], g.start1 + f.s1, g.start1 + f.e1));
                    let Some((a, b)) = within(&right.text, starts2[ri], g.start2 + f.s2, g.start2 + f.e2) else { continue };
                    // purely added text up to the end of the line shows as an addition
                    if f.s1 == f.e1 && b == right.text.chars().count() {
                        right.tail = Some(right.tail.map_or(a, |t| t.min(a)));
                    } else {
                        right.emph.push((a, b));
                    }
                }
                self.push(Some(left), Some(right));
            }
            let mut single = |h: &mut Hunk, kind: Kind, left: Option<Cell>, right: Option<Cell>| {
                let (l, r) = (h.left.len() as f64, h.right.len() as f64);
                h.push(left, right);
                let (lb, rb) = (h.left.len() as f64, h.right.len() as f64);
                match runs.last_mut().filter(|x| x.kind == kind && x.lb == l && x.rb == r) {
                    Some(x) => (x.lb, x.rb) = (lb, rb),
                    None => runs.push(Ribbon { lt: l, lb, rt: r, rb, kind }),
                }
            };
            for li in r.s1 + pairs..r.e1 {
                single(self, Kind::Delete, Some(Cell::new(removed[li].clone(), old_num + li, Kind::Delete)), None);
            }
            for ri in r.s2 + pairs..r.e2 {
                single(self, Kind::Add, None, Some(Cell::new(added[ri].clone(), new_num + ri, Kind::Add)));
            }
        }

        let (l1, r1) = (self.left.len(), self.right.len());
        let changed = self.left[l0..].iter().any(|c| c.kind == Kind::Change);
        let mut whole = Ribbon { lt: l0 as f64, lb: l1 as f64, rt: r0 as f64, rb: r1 as f64, kind: Kind::Change };
        if changed {
            if let ([_], [run]) = (&groups[..], &runs[..]) {
                if run.kind == Kind::Delete {
                    whole.lb = run.lt;
                }
            }
            for c in self.left[l0..whole.lb as usize].iter_mut().chain(&mut self.right[r0..]) {
                c.band = Kind::Change;
            }
            // the last of a run of added lines is green only behind its text
            for run in runs.iter().filter(|r| r.kind == Kind::Add) {
                self.right[run.rb as usize - 1].fill = Kind::Change;
            }
            self.ribbons.push(whole);
            runs.retain(|r| r.lt >= whole.lb && r.kind == Kind::Delete);
        }
        for r in runs {
            let above = if r.kind == Kind::Add { self.left[..r.lt as usize].last_mut() } else { self.right[..r.rt as usize].last_mut() };
            if let Some(c) = above {
                c.under = Some(r.kind);
            }
            self.ribbons.push(r);
        }
        self.order.extend((l0..l1).map(|i| (true, i)));
        self.order.extend((r0..r1).map(|i| (false, i)));
    }

    /// The same hunk with its sides swapped.
    pub fn mirrored(self) -> Hunk {
        let ribbons = self.ribbons.into_iter().map(|r| Ribbon { lt: r.rt, lb: r.rb, rt: r.lt, rb: r.lb, ..r }).collect();
        let changes = self.changes.into_iter().map(|(l, r)| (r, l)).collect();
        Hunk { left: self.right, right: self.left, ribbons, changes, facing: (self.facing.1, self.facing.0), order: Vec::new() }
    }

    /// Put `next` below this hunk. For the side-by-side view only: `order` is not kept.
    pub fn append(&mut self, next: Hunk) {
        let (l, r) = (self.left.len(), self.right.len());
        for x in &next.ribbons {
            // the line this insertion attaches to is the last one so far
            if x.lb == 0.0 {
                self.left.iter_mut().last().into_iter().for_each(|c| c.under = Some(x.kind));
            }
            if x.rb == 0.0 {
                self.right.iter_mut().last().into_iter().for_each(|c| c.under = Some(x.kind));
            }
        }
        self.ribbons.extend(next.ribbons.iter().map(|x| x.shifted(-(l as f64), -(r as f64))));
        self.changes.extend(next.changes.iter().map(|c| (c.0 + l, c.1 + r)));
        self.facing.0.extend(next.facing.0.iter().map(|x| x + r));
        self.facing.1.extend(next.facing.1.iter().map(|x| x + l));
        self.left.extend(next.left);
        self.right.extend(next.right);
        self.order.clear();
    }

    pub fn rows(&self) -> usize {
        self.left.len().max(self.right.len())
    }

    /// Added and removed line counts.
    pub fn stats(&self) -> (usize, usize) {
        let changed = |v: &[Cell]| v.iter().filter(|c| c.kind != Kind::Context).count();
        (changed(&self.right), changed(&self.left))
    }
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(printable).collect()
}

fn compare(a: &[String], b: &[String], ignore_ws: bool) -> Vec<Range> {
    fn strs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    compare_lines(&strs(a), &strs(b), ignore_ws)
}

/// Bytes `from..to` of the block as characters of the line that starts at byte `at`.
fn within(line: &str, at: usize, from: usize, to: usize) -> Option<(usize, usize)> {
    let (a, b) = (from.max(at), to.min(at + line.len()));
    let chars = |byte: usize| line.get(..byte - at).map_or(0, |s| s.chars().count());
    (a < b).then(|| (chars(a), chars(b)))
}

/// Tabs become spaces and control characters visible symbols, so that a file's content can
/// never move the cursor or change the terminal's state.
pub fn printable(line: &str) -> String {
    const TAB: usize = 4;
    let mut out = String::with_capacity(line.len());
    let mut col = 0;
    for c in line.strip_suffix('\r').unwrap_or(line).chars() {
        match c {
            '\t' => {
                let n = TAB - col % TAB;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\0'..='\x1f' => {
                out.push(char::from_u32(0x2400 + c as u32).expect("control picture"));
                col += 1;
            }
            '\x7f'..='\u{9f}' => {
                out.push('\u{2421}');
                col += 1;
            }
            _ => {
                out.push(c);
                col += c.width().unwrap_or(0);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_are_unpadded_and_ribbons_join_real_positions() {
        let h = Hunk::from_files("a1234\nd1234\ne1234\n", "a1234\nb5678\nc9999\nd1234\n", false, true);
        assert_eq!((h.left.len(), h.right.len()), (3, 4));
        assert_eq!(h.left[0].under, Some(Kind::Add));
        assert_eq!(h.ribbons[0], Ribbon { lt: 1.0, lb: 1.0, rt: 1.0, rb: 3.0, kind: Kind::Add });
        assert_eq!(h.ribbons[1], Ribbon { lt: 2.0, lb: 3.0, rt: 4.0, rb: 4.0, kind: Kind::Delete });
        assert_eq!(h.right[3].under, Some(Kind::Delete));
        assert_eq!(h.stats(), (2, 1));
        assert_eq!(h.facing, (vec![0, 3, 3], vec![0, 0, 0, 1]));
    }

    fn kinds(v: &[Cell]) -> Vec<Kind> {
        v.iter().map(|c| c.kind).collect()
    }

    #[test]
    fn lines_pair_by_their_words_inside_one_ribbon() {
        let h = Hunk::from_files("    return value + 1\n", "    // comment\n    log(value)\n    return value + 2\n", false, true);
        assert_eq!(kinds(&h.right), [Kind::Add, Kind::Add, Kind::Change]);
        assert_eq!((h.right[0].fill, h.right[1].fill), (Kind::Add, Kind::Change));
        assert_eq!((&h.left[0].emph[..], &h.right[2].emph[..]), (&[(19, 20)][..], &[(19, 20)][..]));
        assert_eq!(h.ribbons, [Ribbon { lt: 0.0, lb: 1.0, rt: 0.0, rb: 3.0, kind: Kind::Change }]);
    }

    #[test]
    fn lines_deleted_below_a_change_get_their_own_ribbon() {
        let h = Hunk::from_files("w = a or 1\nh = b or 1\nr = w * h\nsame line\n", "r = (a or 1) * (b or 1)\nsame line\n", false, true);
        assert_eq!(kinds(&h.left), [Kind::Change, Kind::Delete, Kind::Delete, Kind::Context]);
        assert_eq!(
            h.ribbons,
            [
                Ribbon { lt: 0.0, lb: 1.0, rt: 0.0, rb: 1.0, kind: Kind::Change },
                Ribbon { lt: 1.0, lb: 3.0, rt: 1.0, rb: 1.0, kind: Kind::Delete },
            ]
        );
        assert_eq!(h.right[0].under, Some(Kind::Delete));
    }

    #[test]
    fn text_added_at_the_end_of_a_line_is_its_tail() {
        let h = Hunk::from_files("let a = b\n", "let a = b + cde\n", false, true);
        assert_eq!((h.right[0].tail, h.right[0].emph.len()), (Some(9), 0));
    }

    #[test]
    fn appended_and_mirrored_hunks_keep_their_geometry() {
        let mut h = Hunk::from_files("same\n", "same\n", false, true);
        h.append(Hunk::from_files("", "new1\nnew2\n", false, true).mirrored());
        assert_eq!((h.left.len(), h.right.len(), h.right[0].under), (3, 1, Some(Kind::Add)));
        assert_eq!(h.ribbons, [Ribbon { lt: 1.0, lb: 3.0, rt: 1.0, rb: 1.0, kind: Kind::Add }]);
    }

    #[test]
    fn hunks_keep_context_and_line_numbers() {
        let old: String = (1..=40).map(|i| format!("line {i}\n")).collect();
        let new = old.replace("line 10\n", "line ten\n").replace("line 30\n", "");
        let h = Hunk::split_files(&old, &new, 3, false, true);
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].left[0].num, h[0].left.len()), (7, 7));
        assert_eq!((h[1].left[0].num, h[1].left.len(), h[1].right.len()), (27, 7, 6));
        assert_eq!((h[1].left[6].num, h[1].right[5].num), (33, 32));
        assert_eq!(Hunk::split_files(&old, &new, 40, false, true).len(), 1);
        assert!(Hunk::split_files(&old, &old, 3, false, true).is_empty());
    }

    #[test]
    fn control_characters_cannot_reach_the_terminal() {
        assert_eq!(printable("a\tb\x1b[2J\r"), "a   b\u{241b}[2J");
        assert_eq!(printable("\u{9b}x"), "\u{2421}x");
    }
}
