//! Three-way merge. Changes that touch the same lines are still merged when the two sides
//! changed different words (diffbandit's "resolve simple conflicts"); the rest is left
//! between conflict markers.
use crate::diff::{compare_lines, diff, Range};

pub struct Merged {
    pub text: String,
    pub conflicts: usize,
}

/// A stretch of the merged file.
pub enum Piece {
    /// Unchanged on both sides.
    Same(String),
    Change(Change),
}

/// Lines that at least one side changed.
pub struct Change {
    pub base: String,
    /// The local and the remote version.
    pub sides: [String; 2],
    /// The merge of both, unless they conflict.
    pub auto: Option<String>,
}

pub fn pieces(base: &str, local: &str, remote: &str) -> Vec<Piece> {
    let split = |s: &'_ str| -> Vec<String> { s.split_inclusive('\n').map(str::to_string).collect() };
    let (b, l, r) = (split(base), split(local), split(remote));
    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    let (b, l, r) = (refs(&b), refs(&l), refs(&r));
    let (dl, dr) = (compare_lines(&b, &l, false), compare_lines(&b, &r, false));

    let mut out = Vec::new();
    let (mut il, mut ir, mut at) = (0, 0, 0);
    // where each side is at base line `at`
    let (mut pl, mut pr) = (0, 0);
    while il < dl.len() || ir < dr.len() {
        let start = dl.get(il).map_or(usize::MAX, |c| c.s1).min(dr.get(ir).map_or(usize::MAX, |c| c.s1));
        let same = start - at;
        out.push(Piece::Same(b[at..start].concat()));
        (pl, pr) = (pl + same, pr + same);
        // grow the region while either side has a change that overlaps or touches it
        let (mut end, first_l, first_r) = (start, il, ir);
        loop {
            if let Some(c) = dl.get(il).filter(|c| c.s1 <= end) {
                end = end.max(c.e1);
                il += 1;
            } else if let Some(c) = dr.get(ir).filter(|c| c.s1 <= end) {
                end = end.max(c.e1);
                ir += 1;
            } else {
                break;
            }
        }
        let side_end = |changes: &[Range], pos: usize| pos + (end - start) + changes.iter().map(|c| c.e2 - c.s2).sum::<usize>() - changes.iter().map(|c| c.e1 - c.s1).sum::<usize>();
        let (el, er) = (side_end(&dl[first_l..il], pl), side_end(&dr[first_r..ir], pr));
        let (base, local, remote) = (b[start..end].concat(), l[pl..el].concat(), r[pr..er].concat());
        out.push(Piece::Change(Change { auto: resolve(&base, &local, &remote), base, sides: [local, remote] }));
        (at, pl, pr) = (end, el, er);
    }
    out.push(Piece::Same(b[at..].concat()));
    out
}

/// Append `text` on a line of its own.
pub fn push_lines(out: &mut String, text: &str) {
    if !out.is_empty() && !out.ends_with('\n') && !text.is_empty() {
        out.push('\n');
    }
    out.push_str(text);
}

/// Append both sides between conflict markers.
pub fn push_conflict(out: &mut String, sides: &[String; 2]) {
    for part in ["<<<<<<< LOCAL\n", &sides[0], "=======\n", &sides[1], ">>>>>>> REMOTE\n"] {
        push_lines(out, part);
    }
}

/// What the conflict markers in a file call its two sides.
pub fn marker_labels(text: &str) -> [Option<&str>; 2] {
    ["<<<<<<< ", ">>>>>>> "].map(|m| text.lines().find_map(|l| l.strip_prefix(m)))
}

pub fn merge3(base: &str, local: &str, remote: &str) -> Merged {
    let mut out = Merged { text: String::new(), conflicts: 0 };
    for p in pieces(base, local, remote) {
        match p {
            Piece::Same(t) | Piece::Change(Change { auto: Some(t), .. }) => out.text.push_str(&t),
            Piece::Change(c) => {
                out.conflicts += 1;
                push_conflict(&mut out.text, &c.sides);
            }
        }
    }
    out
}

/// Words, and every other character on its own.
fn tokens(s: &str) -> Vec<&str> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let len = if word(c) { rest.find(|c| !word(c)).unwrap_or(rest.len()) } else { c.len_utf8() };
        let (a, b) = rest.split_at(len);
        out.push(a);
        rest = b;
    }
    out
}

/// Both sides' edits of `base` when one side is unchanged, both made the same edit, or
/// their word edits neither overlap nor touch; None for a real conflict.
fn resolve(base: &str, local: &str, remote: &str) -> Option<String> {
    if local == base || local == remote {
        return Some(remote.to_string());
    }
    if remote == base {
        return Some(local.to_string());
    }
    let (b, l, r) = (tokens(base), tokens(local), tokens(remote));
    let mut edits: Vec<(Range, &[&str])> = diff(&b, &l).into_iter().map(|c| (c, &l[c.s2..c.e2])).collect();
    edits.extend(diff(&b, &r).into_iter().map(|c| (c, &r[c.s2..c.e2])));
    edits.sort_by_key(|(c, _)| (c.s1, c.e1));
    let mut out = String::new();
    let mut at = 0;
    for (i, (c, text)) in edits.iter().enumerate() {
        if i > 0 && c.s1 <= edits[i - 1].0.e1 {
            return None;
        }
        out.extend(b[at..c.s1].iter().copied());
        out.extend(text.iter().copied());
        at = c.e1;
    }
    out.extend(b[at..].iter().copied());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(b: &str, l: &str, r: &str) -> (String, usize) {
        let m = merge3(b, l, r);
        (m.text, m.conflicts)
    }

    const BASE: &str = "one1\ntwo2\nthree\nfour\nfive\nsixx\n";

    #[test]
    fn takes_both_sides_separate_changes() {
        let l = BASE.replace("one1\n", "one1\ninserted\n");
        let r = BASE.replace("five\n", "FIVE\n").replace("sixx\n", "");
        assert_eq!(merge(BASE, &l, &r), ("one1\ninserted\ntwo2\nthree\nfour\nFIVE\n".into(), 0));
    }

    #[test]
    fn merges_different_words_of_one_line() {
        assert_eq!(merge("foo(a, b)\n", "foo(a, b, c)\n", "bar(a, b)\n"), ("bar(a, b, c)\n".into(), 0));
    }

    #[test]
    fn keeps_both_versions_of_a_real_conflict() {
        let (t, n) = merge("x = 1\n", "x = 2\n", "x = 3");
        assert_eq!((t.as_str(), n), ("<<<<<<< LOCAL\nx = 2\n=======\nx = 3\n>>>>>>> REMOTE\n", 1));
    }

    #[test]
    fn one_sided_edits_give_exactly_that_side() {
        for side in ["", "one1\n", "new\none1\ntwo2\nfive\nsixx\nend", BASE] {
            assert_eq!(merge(BASE, side, BASE), (side.into(), 0));
            assert_eq!(merge(BASE, BASE, side), (side.into(), 0));
            assert_eq!(merge(BASE, side, side), (side.into(), 0));
        }
    }

    #[test]
    fn finds_the_names_of_the_sides() {
        assert_eq!(marker_labels("a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> feature/x\n"), [Some("HEAD"), Some("feature/x")]);
        assert_eq!(marker_labels("a\n"), [None, None]);
    }
}
