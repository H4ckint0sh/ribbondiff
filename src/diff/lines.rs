//! Line diff ported from diffbandit.nvim's `diff/smart_align.lua` (Apache-2.0), itself a
//! port of IntelliJ's ByLineRt / ChangeCorrector / ChunkOptimizer: match the important
//! lines first ignoring whitespace, re-diff the gaps, slide ambiguous boundaries to blank
//! lines, then realign whitespace-only pairs. All ranges are 0-based half-open.
use super::words::{changes_from_unchanged, diff, range, unchanged_from_changes, Range};

/// Lines with at most this many non-space bytes (braces, blanks) never drive the matching.
const UNIMPORTANT: usize = 3;

struct Line<'a> {
    text: &'a str,
    /// `text` without whitespace.
    iw: String,
}

type Eq<'a> = &'a dyn Fn(usize, usize) -> bool;

fn expand_forward(r: Range, eq: Eq) -> usize {
    (0..(r.e1 - r.s1).min(r.e2 - r.s2)).take_while(|i| eq(r.s1 + i, r.s2 + i)).count()
}

fn expand_backward(r: Range, eq: Eq) -> usize {
    (0..(r.e1 - r.s1).min(r.e2 - r.s2)).take_while(|i| eq(r.e1 - i - 1, r.e2 - i - 1)).count()
}

/// Trim equal head and tail pairs off `r`.
fn expand(mut r: Range, eq: Eq) -> Range {
    let f = expand_forward(r, eq);
    r.s1 += f;
    r.s2 += f;
    let b = expand_backward(r, eq);
    r.e1 -= b;
    r.e2 -= b;
    r
}

/// Collects matched regions in order; everything between them is a change.
#[derive(Default)]
struct Builder {
    i1: usize,
    i2: usize,
    changes: Vec<Range>,
}

impl Builder {
    fn equal(&mut self, s1: usize, s2: usize, e1: usize, e2: usize) {
        if s1 == e1 && s2 == e2 {
            return;
        }
        if self.i1 != s1 || self.i2 != s2 {
            self.changes.push(range(self.i1, s1, self.i2, s2));
        }
        (self.i1, self.i2) = (e1, e2);
    }

    fn finish(mut self, n1: usize, n2: usize) -> Vec<Range> {
        if self.i1 != n1 || self.i2 != n2 {
            self.changes.push(range(self.i1, n1, self.i2, n2));
        }
        self.changes
    }
}

fn trim_changes(changes: Vec<Range>, eq: Eq) -> Vec<Range> {
    changes.into_iter().map(|r| expand(r, eq)).filter(|r| r.s1 != r.e1 || r.s2 != r.e2).collect()
}

fn compare_smart(l1: &[Line], l2: &[Line]) -> Vec<Range> {
    let important = |l: &[Line]| -> Vec<usize> { (0..l.len()).filter(|&i| l[i].iw.len() > UNIMPORTANT).collect() };
    let (idx1, idx2) = (important(l1), important(l2));
    let big1: Vec<&str> = idx1.iter().map(|&i| l1[i].iw.as_str()).collect();
    let big2: Vec<&str> = idx2.iter().map(|&i| l2[i].iw.as_str()).collect();
    let eq = |a: usize, b: usize| l1[a].iw == l2[b].iw;

    let mut b = Builder::default();
    let gap = |b: &mut Builder, r: Range| {
        let ex = expand(r, &eq);
        b.equal(r.s1, r.s2, ex.s1, ex.s2);
        let in1: Vec<&str> = l1[ex.s1..ex.e1].iter().map(|l| l.iw.as_str()).collect();
        let in2: Vec<&str> = l2[ex.s2..ex.e2].iter().map(|l| l.iw.as_str()).collect();
        for u in unchanged_from_changes(&diff(&in1, &in2), in1.len(), in2.len()) {
            b.equal(ex.s1 + u.s1, ex.s2 + u.s2, ex.s1 + u.e1, ex.s2 + u.e2);
        }
        b.equal(ex.e1, ex.e2, r.e1, r.e2);
    };
    let (mut last1, mut last2) = (0, 0);
    for u in unchanged_from_changes(&diff(&big1, &big2), big1.len(), big2.len()) {
        for i in 0..u.e1 - u.s1 {
            let (o1, o2) = (idx1[u.s1 + i], idx2[u.s2 + i]);
            gap(&mut b, range(last1, o1, last2, o2));
            b.equal(o1, o2, o1 + 1, o2 + 1);
            (last1, last2) = (o1 + 1, o2 + 1);
        }
    }
    gap(&mut b, range(last1, l1.len(), last2, l2.len()));
    b.finish(l1.len(), l2.len())
}

/// Merge touching change blocks and slide ambiguous boundaries to blank/unimportant lines.
fn optimize(l1: &[Line], l2: &[Line], changes: &[Range], eq: Eq) -> Vec<Range> {
    let (n1, n2) = (l1.len(), l2.len());
    let mut out: Vec<Range> = Vec::new();
    for u in unchanged_from_changes(changes, n1, n2) {
        out.push(u);
        while let [.., a, b] = out[..] {
            if a.e1 != b.s1 && a.e2 != b.s2 {
                break;
            }
            let (c1, c2) = (a.e1 - a.s1, b.e1 - b.s1);
            let fwd = expand_forward(range(a.e1, (a.e1 + c2).min(n1), a.e2, (a.e2 + c2).min(n2)), eq);
            let bwd = expand_backward(range(b.s1.saturating_sub(c1), b.s1, b.s2.saturating_sub(c1), b.s2), eq);
            if fwd == 0 && bwd == 0 {
                break;
            }
            if fwd == c2 {
                out.truncate(out.len() - 2);
                out.push(range(a.s1, a.e1 + c2, a.s2, a.e2 + c2));
            } else if bwd == c1 {
                out.truncate(out.len() - 2);
                out.push(range(b.s1 - c1, b.e1, b.s2 - c1, b.e2));
            } else {
                let k = shift(l1, l2, fwd, bwd, a, b);
                let mv = |x: usize| x.wrapping_add_signed(k);
                out.truncate(out.len() - 2);
                out.push(range(a.s1, mv(a.e1), a.s2, mv(a.e2)));
                out.push(range(mv(b.s1), b.e1, mv(b.s2), b.e2));
                break;
            }
        }
    }
    changes_from_unchanged(&out, n1, n2)
}

/// How far to slide the boundary between unchanged ranges `a` and `b`: to a blank line in
/// the unchanged text, then in the changed text, then the same for unimportant lines.
fn shift(l1: &[Line], l2: &[Line], fwd: usize, bwd: usize, a: Range, b: Range) -> isize {
    let next = |l: &[Line], at: usize, max: usize| l[at..].iter().take(fwd + 1).position(|x| x.iw.len() <= max);
    let prev = |l: &[Line], end: usize, max: usize| l[..end].iter().rev().take(bwd + 1).position(|x| x.iw.len() <= max);
    let (touch, other) = if a.e1 == b.s1 { ((l1, b.s1, b.s1), (l2, a.e2, b.s2)) } else { ((l2, b.s2, b.s2), (l1, a.e1, b.s1)) };
    for max in [0, UNIMPORTANT] {
        for (lines, from, to) in [touch, other] {
            match (next(lines, from, max), prev(lines, to, max)) {
                (None, None) => {}
                (Some(0), _) | (_, Some(0)) => return 0,
                (Some(f), _) => return f as isize,
                (None, Some(p)) => return -(p as isize),
            }
        }
    }
    0
}

/// The matching ignored whitespace: inside each run of lines equal but for whitespace, pick
/// the pairing with the most exact matches.
fn realign_exact(l1: &[Line], l2: &[Line], changes: &[Range]) -> Vec<Range> {
    let (n1, n2) = (l1.len(), l2.len());
    let same = |i: usize, j: usize| l1[i].text == l2[j].text;
    let mut b = Builder::default();
    let mut sample: Option<&str> = None;
    let (mut last1, mut last2) = (0, 0);
    let mut flush = |b: &mut Builder, sample: &mut Option<&str>, end1: usize, end2: usize| {
        let Some(s) = sample.take() else { return };
        let sub1: Vec<usize> = (last1.max(b.i1)..end1).filter(|&i| l1[i].iw == s).collect();
        let sub2: Vec<usize> = (last2.max(b.i2)..end2).filter(|&i| l2[i].iw == s).collect();
        last1 = sub1.last().map_or(last1, |i| i + 1);
        last2 = sub2.last().map_or(last2, |i| i + 1);
        for (i, j) in best_pairs(&sub1, &sub2, &same) {
            b.equal(i, j, i + 1, j + 1);
        }
    };
    for u in unchanged_from_changes(changes, n1, n2) {
        for (i, j) in (u.s1..u.e1).zip(u.s2..u.e2) {
            if sample == Some(l1[i].iw.as_str()) {
                continue;
            }
            flush(&mut b, &mut sample, i, j);
            if same(i, j) {
                b.equal(i, j, i + 1, j + 1);
            } else {
                sample = Some(&l1[i].iw);
            }
        }
    }
    flush(&mut b, &mut sample, n1, n2);
    trim_changes(b.finish(n1, n2), &same)
}

/// Order-preserving pairs that are exactly equal: position by position when the lists are
/// long or equally long (as in the original), else the longest common subsequence.
fn best_pairs(a: &[usize], b: &[usize], eq: Eq) -> Vec<(usize, usize)> {
    if a.len() == b.len() || a.len().max(b.len()) > 10 {
        return a.iter().copied().zip(b.iter().copied()).filter(|&(i, j)| eq(i, j)).collect();
    }
    let mut t = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            t[i][j] = if eq(a[i], b[j]) { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if eq(a[i], b[j]) {
            out.push((a[i], b[j]));
            (i, j) = (i + 1, j + 1);
        } else if t[i + 1][j] >= t[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Changed line ranges between two files.
pub fn compare_lines(a: &[&str], b: &[&str], ignore_whitespace: bool) -> Vec<Range> {
    fn lines<'a>(v: &[&'a str]) -> Vec<Line<'a>> {
        v.iter().map(|text| Line { text, iw: text.split_whitespace().collect() }).collect()
    }
    let (l1, l2) = (lines(a), lines(b));
    let changes = compare_smart(&l1, &l2);
    if ignore_whitespace {
        let eq = |i: usize, j: usize| l1[i].iw == l2[j].iw;
        return trim_changes(optimize(&l1, &l2, &changes, &eq), &eq);
    }
    let changes = optimize(&l1, &l2, &changes, &|i, j| l1[i].text == l2[j].text);
    realign_exact(&l1, &l2, &changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmp(a: &str, b: &str, iw: bool) -> Vec<Range> {
        compare_lines(&a.lines().collect::<Vec<_>>(), &b.lines().collect::<Vec<_>>(), iw)
    }

    #[test]
    fn inserted_function_is_one_block() {
        let a = "fn a() {\n    one();\n}\n\nfn c() {\n    three();\n}";
        let b = "fn a() {\n    one();\n}\n\nfn b() {\n    two();\n}\n\nfn c() {\n    three();\n}";
        assert_eq!(cmp(a, b, false), vec![range(4, 4, 4, 8)]);
    }

    #[test]
    fn whitespace_changes_count_unless_ignored() {
        assert_eq!(cmp("alpha beta\nx", "  alpha beta\nx", false), vec![range(0, 1, 0, 1)]);
        assert_eq!(cmp("alpha beta\nx", "  alpha beta\nx", true), vec![]);
    }

    /// On generated files: the lines between the changes pair up and are equal.
    #[test]
    fn unchanged_lines_really_match() {
        let pool = ["", "}", "  }", "let a = 1;", "  let a = 1;", "call(b);", "return x;", "{"];
        let mut seed = 7u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as usize % n
        };
        for _ in 0..3000 {
            let (n, m) = (next(14), next(14));
            let a: Vec<&str> = (0..n).map(|_| pool[next(pool.len())]).collect();
            let b: Vec<&str> = (0..m).map(|_| pool[next(pool.len())]).collect();
            for iw in [false, true] {
                let ch = compare_lines(&a, &b, iw);
                for u in unchanged_from_changes(&ch, n, m) {
                    assert_eq!(u.e1 - u.s1, u.e2 - u.s2, "{a:?} {b:?} {ch:?}");
                    for (i, j) in (u.s1..u.e1).zip(u.s2..u.e2) {
                        assert!(a[i] == b[j] || iw && a[i].trim() == b[j].trim(), "{a:?} {b:?} {ch:?}");
                    }
                }
            }
        }
    }
}
