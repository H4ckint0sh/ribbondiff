//! Line pairing and word-level differences inside one changed block, ported from
//! diffbandit.nvim (github.com/CoreyKaylor/diffbandit.nvim @ b9b06f5, Apache-2.0):
//! `lua/diffbandit/diff/myers_lcs.lua` and the two-way part of `diff/word_diff.lua`.
//! Those are themselves ports of IntelliJ Community's diff engine (Apache-2.0):
//! com.intellij.util.diff.{Diff, MyersLCS, Reindexer} and ByWordRt /
//! ChunkOptimizer.WordChunkOptimizer / LineFragmentSplitter / ByCharRt.
//!
//! `compare_and_split` matches the *words* of a whole block once, splits the block
//! into sub-blocks of old/new lines that belong together (the row pairing IntelliJ
//! and diffbandit show), and gives each sub-block's changed character ranges.
//! Offsets are byte offsets; all ranges are 0-based half-open.

use std::collections::HashMap;
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub s1: usize,
    pub e1: usize,
    pub s2: usize,
    pub e2: usize,
}

pub(super) fn range(s1: usize, e1: usize, s2: usize, e2: usize) -> Range {
    Range { s1, e1, s2, e2 }
}

// ---------------------------------------------------------------------------
// myers_lcs.lua: IntelliJ's Diff.buildChanges -> Reindexer.discardUnique ->
// MyersLCS (bidirectional middle snake) -> Reindexer.reindex.

struct Myers<'a> {
    first: &'a [u32],
    second: &'a [u32],
    changes1: Vec<bool>,
    changes2: Vec<bool>,
    vf: Vec<isize>,
    vb: Vec<isize>,
}

impl Myers<'_> {
    fn common_forward(&self, old: isize, new: isize, max: isize) -> isize {
        let max = max.min((self.first.len() as isize - old).min(self.second.len() as isize - new));
        let (mut x, mut y) = (old, new);
        while x - old < max && self.first[x as usize] == self.second[y as usize] {
            x += 1;
            y += 1;
        }
        x - old
    }

    fn common_backward(&self, old: isize, new: isize, max: isize) -> isize {
        let max = max.min(old.min(new) + 1);
        let (mut x, mut y) = (old, new);
        while old - x < max && self.first[x as usize] == self.second[y as usize] {
            x -= 1;
            y -= 1;
        }
        old - x
    }

    fn add_unchanged(&mut self, s1: isize, s2: isize, count: isize) {
        for i in s1..s1 + count {
            self.changes1[i as usize] = false;
        }
        for i in s2..s2 + count {
            self.changes2[i as usize] = false;
        }
    }

    fn execute(&mut self, old_start: isize, old_end: isize, new_start: isize, new_end: isize, estimate: isize) {
        if !(old_start < old_end && new_start < new_end) {
            return;
        }
        let old_len = old_end - old_start;
        let new_len = new_end - new_start;
        self.vf[(new_len + 1) as usize] = 0;
        self.vb[(new_len + 1) as usize] = 0;
        let half_d = (estimate + 1) / 2;
        let (mut xx, mut kk, mut td) = (-1isize, -1isize, -1isize);
        let parity = |a: isize, b: isize| (a + b) % 2;

        'search: for d in 0..=half_d {
            let l = new_len + (-d).max(-new_len + parity(d, new_len));
            let r = new_len + d.min(old_len - parity(d, old_len));

            let mut k = l;
            while k <= r {
                let ku = k as usize;
                let mut x = if k == l || (k != r && self.vf[ku - 1] < self.vf[ku + 1]) {
                    self.vf[ku + 1]
                } else {
                    self.vf[ku - 1] + 1
                };
                let y = x - k + new_len;
                x += self.common_forward(old_start + x, new_start + y, (old_end - old_start - x).min(new_end - new_start - y));
                self.vf[ku] = x;
                k += 2;
            }

            if (old_len - new_len) % 2 != 0 {
                let mut k = l;
                while k <= r {
                    if old_len - (d - 1) <= k && k <= old_len + (d - 1) && self.vf[k as usize] + self.vb[(new_len + old_len - k) as usize] >= old_len {
                        xx = self.vf[k as usize];
                        kk = k;
                        td = 2 * d - 1;
                        break;
                    }
                    k += 2;
                }
                if td >= 0 {
                    break 'search;
                }
            }

            let mut k = l;
            while k <= r {
                let ku = k as usize;
                let mut x = if k == l || (k != r && self.vb[ku - 1] < self.vb[ku + 1]) {
                    self.vb[ku + 1]
                } else {
                    self.vb[ku - 1] + 1
                };
                let y = x - k + new_len;
                x += self.common_backward(old_end - 1 - x, new_end - 1 - y, (old_end - old_start - x).min(new_end - new_start - y));
                self.vb[ku] = x;
                k += 2;
            }

            if (old_len - new_len) % 2 == 0 {
                let mut k = l;
                while k <= r {
                    if old_len - d <= k && k <= old_len + d && self.vf[(old_len + new_len - k) as usize] + self.vb[k as usize] >= old_len {
                        xx = old_len - self.vb[k as usize];
                        kk = old_len + new_len - k;
                        td = 2 * d;
                        break;
                    }
                    k += 2;
                }
                if td >= 0 {
                    break 'search;
                }
            }
        }

        if td > 1 {
            let yy = xx - kk + new_len;
            let old_diff = (td + 1) / 2;
            if xx > 0 && yy > 0 {
                self.execute(old_start, old_start + xx, new_start, new_start + yy, old_diff);
            }
            if old_start + xx < old_end && new_start + yy < new_end {
                self.execute(old_start + xx, old_end, new_start + yy, new_end, td - old_diff);
            }
        } else if td >= 0 {
            let (mut x, mut y) = (old_start, new_start);
            while x < old_end && y < new_end {
                let common = self.common_forward(x, y, (old_end - x).min(new_end - y));
                if common > 0 {
                    self.add_unchanged(x, y, common);
                    x += common;
                    y += common;
                } else if old_end - old_start > new_end - new_start {
                    x += 1;
                } else {
                    y += 1;
                }
            }
        }
    }
}

/// MyersLCS over two int arrays: `true` marks a changed element. Runs with an
/// unbounded estimate (the original only bounds it to bail out on huge inputs).
fn myers_lcs(first: &[u32], second: &[u32]) -> (Vec<bool>, Vec<bool>) {
    let total = first.len() + second.len();
    let mut m = Myers {
        first,
        second,
        changes1: vec![true; first.len()],
        changes2: vec![true; second.len()],
        vf: vec![0; total + 2],
        vb: vec![0; total + 2],
    };
    if !first.is_empty() && !second.is_empty() {
        m.execute(0, first.len() as isize, 0, second.len() as isize, total as isize);
    }
    (m.changes1, m.changes2)
}

/// Reindexer.discardUnique: keep elements that occur on the other side.
fn discard(needed: &std::collections::HashSet<u32>, items: &[u32]) -> (Vec<u32>, Vec<usize>) {
    let mut kept = Vec::new();
    let mut old_indices = Vec::new();
    for (i, v) in items.iter().enumerate() {
        if needed.contains(v) {
            kept.push(*v);
            old_indices.push(i);
        }
    }
    (kept, old_indices)
}

/// Reindexer.reindex: map change sets on the discarded arrays back to the originals
/// (discarded elements are always changed).
fn reindex(idx1: &[usize], len1: usize, idx2: &[usize], len2: usize, dc1: Vec<bool>, dc2: Vec<bool>) -> (Vec<bool>, Vec<bool>) {
    let (d1, d2) = (idx1.len(), idx2.len());
    if d1 == len1 && d2 == len2 {
        return (dc1, dc2);
    }
    let mut c1 = vec![false; len1];
    let mut c2 = vec![false; len2];
    let increment = |indexes: &[usize], i: usize, set: &mut Vec<bool>, length: usize| {
        let to = if i + 1 < indexes.len() { indexes[i + 1] } else { length };
        for item in set.iter_mut().take(to).skip(indexes[i] + 1) {
            *item = true;
        }
        i + 1
    };
    let (mut x, mut y) = (0, 0);
    while x < d1 || y < d2 {
        if x < d1 && y < d2 && !dc1[x] && !dc2[y] {
            x = increment(idx1, x, &mut c1, len1);
            y = increment(idx2, y, &mut c2, len2);
        } else if x < d1 && dc1[x] {
            c1[idx1[x]] = true;
            x = increment(idx1, x, &mut c1, len1);
        } else if y < d2 && dc2[y] {
            c2[idx2[y]] = true;
            y = increment(idx2, y, &mut c2, len2);
        } else {
            break; // unreachable for a valid LCS (unchanged counts match)
        }
    }
    let lead1 = if d1 == 0 { len1 } else { idx1[0] };
    let lead2 = if d2 == 0 { len2 } else { idx2[0] };
    c1[..lead1].iter_mut().for_each(|b| *b = true);
    c2[..lead2].iter_mut().for_each(|b| *b = true);
    (c1, c2)
}

/// Walk change sets into change ranges.
fn collect_changes(c1: &[bool], c2: &[bool], shift: usize) -> Vec<Range> {
    let (len1, len2) = (c1.len(), c2.len());
    let mut out = Vec::new();
    let (mut x, mut y) = (0, 0);
    let mut add = |x: &mut usize, y: &mut usize, dx: usize, dy: usize| {
        if dx != 0 || dy != 0 {
            out.push(range(shift + *x, shift + *x + dx, shift + *y, shift + *y + dy));
            *x += dx;
            *y += dy;
        }
    };
    while x < len1 && y < len2 {
        while x < len1 && y < len2 && !c1[x] && !c2[y] {
            x += 1;
            y += 1;
        }
        let (mut dx, mut dy) = (0, 0);
        while x + dx < len1 && c1[x + dx] {
            dx += 1;
        }
        while y + dy < len2 && c2[y + dy] {
            dy += 1;
        }
        add(&mut x, &mut y, dx, dy);
    }
    if x != len1 || y != len2 {
        let (dx, dy) = (len1 - x, len2 - y);
        add(&mut x, &mut y, dx, dy);
    }
    out
}

/// IntelliJ's Diff.buildChanges: change ranges between two sequences.
pub fn diff<'a, T: Eq + Hash>(items1: &'a [T], items2: &'a [T]) -> Vec<Range> {
    let (n1, n2) = (items1.len(), items2.len());
    let mut start = 0;
    while start < n1.min(n2) && items1[start] == items2[start] {
        start += 1;
    }
    let mut cut = 0;
    while cut < n1.min(n2) - start && items1[n1 - 1 - cut] == items2[n2 - 1 - cut] {
        cut += 1;
    }
    let (t1, t2) = (n1 - start - cut, n2 - start - cut);
    if t1 == 0 || t2 == 0 {
        if t1 == 0 && t2 == 0 {
            return Vec::new();
        }
        return vec![range(start, start + t1, start, start + t2)];
    }

    let mut ids: HashMap<&'a T, u32> = HashMap::new();
    let mut id_of = |v: &'a T| -> u32 {
        let next = ids.len() as u32;
        *ids.entry(v).or_insert(next)
    };
    let ints1: Vec<u32> = items1[start..start + t1].iter().map(&mut id_of).collect();
    let ints2: Vec<u32> = items2[start..start + t2].iter().map(&mut id_of).collect();

    let set2: std::collections::HashSet<u32> = ints2.iter().copied().collect();
    let (side1, idx1) = discard(&set2, &ints1);
    let set1: std::collections::HashSet<u32> = side1.iter().copied().collect();
    let (side2, idx2) = discard(&set1, &ints2);
    if side1.is_empty() && side2.is_empty() {
        return vec![range(start, start + t1, start, start + t2)];
    }
    let (dc1, dc2) = myers_lcs(&side1, &side2);
    let (c1, c2) = reindex(&idx1, t1, &idx2, t2, dc1, dc2);
    collect_changes(&c1, &c2, start)
}

pub(super) fn unchanged_from_changes(changes: &[Range], n1: usize, n2: usize) -> Vec<Range> {
    let mut out = Vec::new();
    let (mut l1, mut l2) = (0, 0);
    for c in changes {
        if c.s1 > l1 || c.s2 > l2 {
            out.push(range(l1, c.s1, l2, c.s2));
        }
        l1 = c.e1;
        l2 = c.e2;
    }
    if l1 < n1 || l2 < n2 {
        out.push(range(l1, n1, l2, n2));
    }
    out
}

pub(super) fn changes_from_unchanged(unchanged: &[Range], n1: usize, n2: usize) -> Vec<Range> {
    let mut out = Vec::new();
    let (mut l1, mut l2) = (0, 0);
    for u in unchanged {
        if u.s1 > l1 || u.s2 > l2 {
            out.push(range(l1, u.s1, l2, u.s2));
        }
        l1 = u.e1;
        l2 = u.e2;
    }
    if l1 < n1 || l2 < n2 {
        out.push(range(l1, n1, l2, n2));
    }
    out
}

// ---------------------------------------------------------------------------
// word_diff.lua (two-way part).

#[derive(Clone, Debug)]
struct Word<'a> {
    s: usize,
    e: usize,
    newline: bool,
    key: &'a str,
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// TrimUtil.isPunctuation: ASCII punctuation except '_'.
fn is_punctuation(b: u8) -> bool {
    b != b'_' && (b.is_ascii_punctuation())
}

/// Scripts written without spaces get one word per character.
fn is_continuous_script(c: char) -> bool {
    let cp = c as u32;
    (0x2E80..=0x9FFF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0x20000..=0x2FA1F).contains(&cp)
        || (0x0E00..=0x0E7F).contains(&cp)
        || (0xA980..=0xA9DF).contains(&cp)
}

/// ByWordRt.getInlineChunks: words (maximal runs of word characters) and newlines.
fn tokenize<'a>(text: &'a str) -> Vec<Word<'a>> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let flush = |out: &mut Vec<Word<'a>>, start: &mut Option<usize>, end: usize| {
        if let Some(s) = start.take() {
            out.push(Word { s, e: end, newline: false, key: &text[s..end] });
        }
    };
    for (i, c) in text.char_indices() {
        if c.is_ascii() {
            let b = c as u8;
            if b == b'\n' || is_space(b) || is_punctuation(b) {
                flush(&mut out, &mut start, i);
                if b == b'\n' {
                    out.push(Word { s: i, e: i + 1, newline: true, key: "\n" });
                }
            } else if start.is_none() {
                start = Some(i);
            }
        } else if is_continuous_script(c) {
            flush(&mut out, &mut start, i);
            let e = i + c.len_utf8();
            out.push(Word { s: i, e, newline: false, key: &text[i..e] });
        } else if start.is_none() {
            start = Some(i);
        }
    }
    flush(&mut out, &mut start, text.len());
    out
}

fn has_whitespace_between(text: &str, from: usize, to: usize) -> bool {
    text.as_bytes()[from.min(to)..to].iter().any(|b| is_space(*b))
}

fn get<'a, T>(v: &'a [T], i: isize) -> Option<&'a T> {
    if i < 0 { None } else { v.get(i as usize) }
}

/// ChunkOptimizer.WordChunkOptimizer: slide word-match boundaries to whitespace.
fn optimize_word_chunks(text1: &str, text2: &str, w1: &[Word], w2: &[Word], unchanged: Vec<Range>) -> Vec<Range> {
    let (n1, n2) = (w1.len(), w2.len());
    let eq = |i1: usize, i2: usize| w1[i1].key == w2[i2].key;
    let is_separated = |text: &str, a: &Word, b: &Word| a.newline || b.newline || has_whitespace_between(text, a.e, b.s);
    let edge_shift = |text: &str, words: &[Word], offset: isize, count: usize, ltr: bool| -> isize {
        for i in 0..count as isize {
            let (a, b) = if ltr { (get(words, offset + i), get(words, offset + i + 1)) } else { (get(words, offset - i - 1), get(words, offset - i)) };
            match (a, b) {
                (Some(a), Some(b)) => {
                    if is_separated(text, a, b) {
                        return i + 1;
                    }
                }
                _ => return -1,
            }
        }
        -1
    };
    let get_shift = |touch_left: bool, fwd: usize, bwd: usize, r2: &Range| -> isize {
        let (words, text, start) = if touch_left { (w1, text1, r2.s1) } else { (w2, text2, r2.s2) };
        let start = start as isize;
        match (get(words, start - 1), get(words, start)) {
            (Some(before), Some(at)) if !is_separated(text, before, at) => {}
            _ => return 0,
        }
        let left = edge_shift(text, words, start, fwd, true);
        if left > 0 {
            return left;
        }
        let right = edge_shift(text, words, start - 1, bwd, false);
        if right > 0 {
            return -right;
        }
        0
    };

    let mut ranges: Vec<Range> = Vec::new();
    for u in unchanged {
        ranges.push(u);
        loop {
            if ranges.len() < 2 {
                break;
            }
            let (r1, r2) = (ranges[ranges.len() - 2], ranges[ranges.len() - 1]);
            if r1.e1 != r2.s1 && r1.e2 != r2.s2 {
                break;
            }
            let count1 = r1.e1 - r1.s1;
            let count2 = r2.e1 - r2.s1;
            let mut fwd = 0;
            let (e1, e2) = ((r1.e1 + count2).min(n1), (r1.e2 + count2).min(n2));
            while r1.e1 + fwd < e1 && r1.e2 + fwd < e2 && eq(r1.e1 + fwd, r1.e2 + fwd) {
                fwd += 1;
            }
            let mut bwd = 0;
            let (s1, s2) = (r2.s1.saturating_sub(count1), r2.s2.saturating_sub(count1));
            while r2.s1 - bwd > s1 && r2.s2 - bwd > s2 && eq(r2.s1 - bwd - 1, r2.s2 - bwd - 1) {
                bwd += 1;
            }
            if fwd == 0 && bwd == 0 {
                break;
            }
            if fwd == count2 {
                ranges.truncate(ranges.len() - 2);
                ranges.push(range(r1.s1, r1.e1 + count2, r1.s2, r1.e2 + count2));
            } else if bwd == count1 {
                ranges.truncate(ranges.len() - 2);
                ranges.push(range(r2.s1 - count1, r2.e1, r2.s2 - count1, r2.e2));
            } else {
                let shift = get_shift(r1.e1 == r2.s1, fwd, bwd, &r2);
                if shift != 0 {
                    ranges.truncate(ranges.len() - 2);
                    let sh = |v: usize| (v as isize + shift) as usize;
                    ranges.push(range(r1.s1, sh(r1.e1), r1.s2, sh(r1.e2)));
                    ranges.push(range(sh(r2.s1), r2.e1, sh(r2.s2), r2.e2));
                }
                break;
            }
        }
    }
    ranges
}

#[derive(Clone, Copy)]
struct Chunk {
    words: Range,
    offsets: Range,
    has_equal_words: bool,
    has_words_inside: bool,
    is_equal_iw: bool,
}

fn strip_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// LineFragmentSplitter: split the block at matched newlines / matched first words
/// of lines, merging per the original rules. Returns (word range, offset range).
fn split_word_blocks(text1: &str, text2: &str, w1: &[Word], w2: &[Word], unchanged: &[Range]) -> Vec<(Range, Range)> {
    let (n1, n2) = (w1.len() as isize, w2.len() as isize);
    let offset = |words: &[Word], text: &str, i: isize| -> usize {
        if i == -1 {
            0
        } else if i == words.len() as isize {
            text.len()
        } else {
            words[i as usize].e
        }
    };
    let create = |s1: isize, s2: isize, e1: isize, e2: isize, heq: bool| -> Chunk {
        let offsets = range(offset(w1, text1, s1), offset(w1, text1, e1), offset(w2, text2, s2), offset(w2, text2, e2));
        let words = range(
            (s1 + 1).max(0) as usize,
            (e1 + 1).min(n1) as usize,
            (s2 + 1).max(0) as usize,
            (e2 + 1).min(n2) as usize,
        );
        let inside = w1[words.s1..words.e1.max(words.s1)].iter().any(|w| !w.newline)
            || w2[words.s2..words.e2.max(words.s2)].iter().any(|w| !w.newline);
        Chunk {
            words,
            offsets,
            has_equal_words: heq,
            has_words_inside: inside,
            is_equal_iw: strip_ws(&text1[offsets.s1..offsets.e1]) == strip_ws(&text2[offsets.s2..offsets.e2]),
        }
    };
    let should_merge = |a: &Chunk, b: &Chunk| {
        (!a.has_equal_words && !b.has_equal_words) || (a.is_equal_iw && b.is_equal_iw) || !a.has_words_inside || !b.has_words_inside
    };
    let merge = |a: &Chunk, b: &Chunk| Chunk {
        words: range(a.words.s1, b.words.e1, a.words.s2, b.words.e2),
        offsets: range(a.offsets.s1, b.offsets.e1, a.offsets.s2, b.offsets.e2),
        has_equal_words: a.has_equal_words || b.has_equal_words,
        has_words_inside: a.has_words_inside || b.has_words_inside,
        is_equal_iw: a.is_equal_iw && b.is_equal_iw,
    };

    let mut result = Vec::new();
    let (mut last1, mut last2) = (-1isize, -1isize);
    let mut pending: Option<Chunk> = None;
    let mut add_line_chunk = |e1: isize, e2: isize, heq: bool, last1: &mut isize, last2: &mut isize, pending: &mut Option<Chunk>| {
        if *last1 > e1 || *last2 > e2 {
            return;
        }
        let mut chunk = create(*last1, *last2, e1, e2, heq);
        let o = chunk.offsets;
        if o.s1 == o.e1 && o.s2 == o.e2 {
            return;
        }
        if let Some(p) = pending.take() {
            if should_merge(&p, &chunk) {
                chunk = merge(&p, &chunk);
            } else {
                result.push((p.words, p.offsets));
            }
        }
        *pending = Some(chunk);
        *last1 = e1;
        *last2 = e2;
    };
    let first_in_line = |words: &[Word], i: usize| i == 0 || words[i - 1].newline;

    let mut heq = false;
    for r in unchanged {
        for i in 0..r.e1 - r.s1 {
            let (i1, i2) = (r.s1 + i, r.s2 + i);
            if w1[i1].newline && w2[i2].newline {
                add_line_chunk(i1 as isize, i2 as isize, heq, &mut last1, &mut last2, &mut pending);
                heq = false;
            } else {
                if first_in_line(w1, i1) && first_in_line(w2, i2) {
                    add_line_chunk(i1 as isize - 1, i2 as isize - 1, heq, &mut last1, &mut last2, &mut pending);
                }
                heq = true;
            }
        }
    }
    add_line_chunk(n1, n2, heq, &mut last1, &mut last2, &mut pending);
    if let Some(p) = pending {
        result.push((p.words, p.offsets));
    }
    result
}

/// DiffIterableUtil.ChangeBuilder: everything between marked-equal regions is a change.
struct Builder {
    i1: usize,
    i2: usize,
    n1: usize,
    n2: usize,
    changes: Vec<Range>,
}

impl Builder {
    fn new(n1: usize, n2: usize) -> Self {
        Builder { i1: 0, i2: 0, n1, n2, changes: Vec::new() }
    }
    fn mark_equal(&mut self, s1: usize, s2: usize, e1: usize, e2: usize) {
        if s1 == e1 && s2 == e2 {
            return;
        }
        if self.i1 != s1 || self.i2 != s2 {
            self.changes.push(range(self.i1, s1, self.i2, s2));
        }
        self.i1 = e1;
        self.i2 = e2;
    }
    fn finish(mut self) -> Vec<Range> {
        if self.i1 != self.n1 || self.i2 != self.n2 {
            self.changes.push(range(self.i1, self.n1, self.i2, self.n2));
        }
        self.changes
    }
}

/// ByCharRt.comparePunctuation: matched (unchanged) punctuation char ranges.
fn compare_punctuation(text1: &str, text2: &str) -> Vec<Range> {
    let (len1, len2) = (text1.len(), text2.len());
    let punct = |t: &str| -> Vec<(u8, usize)> { t.bytes().enumerate().filter(|(_, b)| is_punctuation(*b)).map(|(i, b)| (b, i)).collect() };
    let (p1, p2) = (punct(text1), punct(text2));
    if p1.is_empty() || p2.is_empty() {
        return Vec::new();
    }
    let c1: Vec<u8> = p1.iter().map(|p| p.0).collect();
    let c2: Vec<u8> = p2.iter().map(|p| p.0).collect();
    let unchanged = unchanged_from_changes(&diff(&c1, &c2), c1.len(), c2.len());
    if unchanged.is_empty() {
        return Vec::new();
    }
    let mut b = Builder::new(len1, len2);
    for r in unchanged {
        for i in 0..r.e1 - r.s1 {
            let (o1, o2) = (p1[r.s1 + i].1, p2[r.s2 + i].1);
            b.mark_equal(o1, o2, o1 + 1, o2 + 1);
        }
    }
    unchanged_from_changes(&b.finish(), len1, len2)
}

/// ByWordRt.AdjustmentPunctuationMatcher: char-level changes from matched words,
/// pairing the punctuation between them.
fn match_adjustment_delimiters(text1: &str, text2: &str, w1: &[Word], w2: &[Word], unchanged: &[Range]) -> Vec<Range> {
    let (len1, len2) = (text1.len(), text2.len());
    let (n1, n2) = (w1.len(), w2.len());
    let mut b = Builder::new(len1, len2);

    let match_range = |b: &mut Builder, s1: usize, s2: usize, e1: usize, e2: usize| {
        if s1 == e1 && s2 == e2 {
            return;
        }
        for ch in compare_punctuation(&text1[s1..e1], &text2[s2..e2]) {
            b.mark_equal(s1 + ch.s1, s2 + ch.s2, s1 + ch.e1, s2 + ch.e2);
        }
    };
    // comparePunctuation2Side: one gap against two concatenated gaps.
    #[allow(clippy::too_many_arguments)]
    let match_complex = |b: &mut Builder, one: &str, one_start: usize, a: &str, a_start: usize, bb: &str, b_start: usize, mirrored: bool| {
        let merged = format!("{}{}", a, bb);
        let seam = a.len();
        for ch in compare_punctuation(one, &merged) {
            let mut pieces = Vec::new();
            if ch.e2 <= seam {
                pieces.push((ch.s1, ch.e1, ch.s2, ch.e2, a_start));
            } else if ch.s2 >= seam {
                pieces.push((ch.s1, ch.e1, ch.s2 - seam, ch.e2 - seam, b_start));
            } else {
                let len_a = seam - ch.s2;
                pieces.push((ch.s1, ch.s1 + len_a, ch.s2, seam, a_start));
                pieces.push((ch.s1 + len_a, ch.e1, 0, ch.e2 - seam, b_start));
            }
            for (os1, oe1, os2, oe2, base) in pieces {
                if mirrored {
                    b.mark_equal(base + os2, one_start + os1, base + oe2, one_start + oe1);
                } else {
                    b.mark_equal(one_start + os1, base + os2, one_start + oe1, base + oe2);
                }
            }
        }
    };
    let match_backward = |b: &mut Builder, last: &mut Option<Range>, i1: usize, i2: usize| {
        let s1 = if i1 == 0 { 0 } else { w1[i1 - 1].e };
        let s2 = if i2 == 0 { 0 } else { w2[i2 - 1].e };
        let e1 = if i1 == n1 { len1 } else { w1[i1].s };
        let e2 = if i2 == n2 { len2 } else { w2[i2].s };
        let l = last.take().expect("match_forward precedes match_backward");
        if l.s1 == s1 && l.s2 == s2 {
            match_range(b, s1, s2, e1, e2);
        } else if l.s1 < s1 && l.s2 < s2 {
            match_range(b, l.s1, l.s2, l.e1, l.e2);
            match_range(b, s1, s2, e1, e2);
        } else if l.s1 == s1 && l.e1 == e1 {
            match_complex(b, &text1[s1..e1], s1, &text2[l.s2..l.e2], l.s2, &text2[s2..e2], s2, false);
        } else if l.s2 == s2 && l.e2 == e2 {
            match_complex(b, &text2[s2..e2], s2, &text1[l.s1..l.e1], l.s1, &text1[s1..e1], s1, true);
        }
    };
    let match_forward = |i1: isize, i2: isize| -> Range {
        let s1 = if i1 == -1 { 0 } else { w1[i1 as usize].e };
        let s2 = if i2 == -1 { 0 } else { w2[i2 as usize].e };
        let e1 = if (i1 + 1) as usize == n1 { len1 } else { w1[(i1 + 1) as usize].s };
        let e2 = if (i2 + 1) as usize == n2 { len2 } else { w2[(i2 + 1) as usize].s };
        range(s1, e1, s2, e2)
    };

    let mut last = Some(match_forward(-1, -1));
    for r in unchanged {
        for i in 0..r.e1 - r.s1 {
            let (i1, i2) = (r.s1 + i, r.s2 + i);
            match_backward(&mut b, &mut last, i1, i2);
            b.mark_equal(w1[i1].s, w2[i2].s, w1[i1].e, w2[i2].e);
            last = Some(match_forward(i1 as isize, i2 as isize));
        }
    }
    match_backward(&mut b, &mut last, n1, n2);
    b.finish()
}

/// ByWordRt.DefaultCorrector: trim equal whitespace off each change's edges.
fn default_corrector(changes: Vec<Range>, text1: &str, text2: &str) -> Vec<Range> {
    let (t1, t2) = (text1.as_bytes(), text2.as_bytes());
    changes
        .into_iter()
        .filter_map(|r| {
            let mut end_cut = 0;
            while r.s1 < r.e1 - end_cut && r.s2 < r.e2 - end_cut && t1[r.e1 - end_cut - 1] == t2[r.e2 - end_cut - 1] && is_space(t1[r.e1 - end_cut - 1]) {
                end_cut += 1;
            }
            let mut start_cut = 0;
            while r.s1 + start_cut < r.e1 - end_cut
                && r.s2 + start_cut < r.e2 - end_cut
                && t1[r.s1 + start_cut] == t2[r.s2 + start_cut]
                && is_space(t1[r.s1 + start_cut])
            {
                start_cut += 1;
            }
            let out = range(r.s1 + start_cut, r.e1 - end_cut, r.s2 + start_cut, r.e2 - end_cut);
            (out.s1 != out.e1 || out.s2 != out.e2).then_some(out)
        })
        .collect()
}

/// One sub-block of a changed block: old lines `lines.s1..lines.e1` pair with new
/// lines `lines.s2..lines.e2` (block-local), and `fragments` are the changed byte
/// ranges relative to the sub-block texts, which start at `start1` / `start2`.
#[derive(Debug, PartialEq)]
pub struct SubBlock {
    pub lines: Range,
    pub start1: usize,
    pub start2: usize,
    pub fragments: Vec<Range>,
}

/// ByWordRt.compareAndSplit: `text1`/`text2` are the block's old/new lines joined
/// with '\n' (no trailing newline), `count1`/`count2` their line counts.
pub fn compare_and_split(text1: &str, text2: &str, count1: usize, count2: usize) -> Vec<SubBlock> {
    let w1 = tokenize(text1);
    let w2 = tokenize(text2);
    let k1: Vec<&str> = w1.iter().map(|w| w.key).collect();
    let k2: Vec<&str> = w2.iter().map(|w| w.key).collect();
    let unchanged = unchanged_from_changes(&diff(&k1, &k2), w1.len(), w2.len());
    let unchanged = optimize_word_chunks(text1, text2, &w1, &w2, unchanged);
    let changed = changes_from_unchanged(&unchanged, w1.len(), w2.len());
    let blocks = split_word_blocks(text1, text2, &w1, &w2, &unchanged);

    let mut result = Vec::new();
    let (mut line1, mut line2) = (0, 0);
    let mut index = 0;
    for (bi, (w, o)) in blocks.iter().enumerate() {
        while index < changed.len() && (changed[index].e1 < w.s1 || changed[index].e2 < w.s2) {
            index += 1;
        }
        // SubiterableDiffIterable: clip block-wide changes to this sub-block
        let mut local = Vec::new();
        for r in &changed[index..] {
            if r.e1 < w.s1 || r.e2 < w.s2 {
                continue;
            }
            if r.s1 > w.e1 || r.s2 > w.e2 {
                break;
            }
            let nr = range(r.s1.max(w.s1) - w.s1, r.e1.min(w.e1) - w.s1, r.s2.max(w.s2) - w.s2, r.e2.min(w.e2) - w.s2);
            if nr.s1 != nr.e1 || nr.s2 != nr.e2 {
                local.push(nr);
            }
        }
        let sub1 = &text1[o.s1..o.e1];
        let sub2 = &text2[o.s2..o.e2];
        let shift = |ws: &[Word<'_>], from: usize, to: usize, base: usize| -> Vec<Word<'static>> {
            ws[from..to].iter().map(|x| Word { s: x.s - base, e: x.e - base, newline: x.newline, key: "" }).collect()
        };
        let sw1 = shift(&w1, w.s1, w.e1, o.s1);
        let sw2 = shift(&w2, w.s2, w.e2, o.s2);
        let sub_unchanged = unchanged_from_changes(&local, sw1.len(), sw2.len());
        let fragments = match_adjustment_delimiters(sub1, sub2, &sw1, &sw2, &sub_unchanged);
        let fragments = default_corrector(fragments, sub1, sub2);

        let (e1, e2) = if bi + 1 != blocks.len() {
            (
                line1 + w1[w.s1..w.e1].iter().filter(|x| x.newline).count(),
                line2 + w2[w.s2..w.e2].iter().filter(|x| x.newline).count(),
            )
        } else {
            (count1, count2)
        };
        result.push(SubBlock { lines: range(line1, e1, line2, e2), start1: o.s1, start2: o.s2, fragments });
        line1 = e1;
        line2 = e2;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_finds_minimal_changes() {
        let a = ["a", "b", "c", "d"];
        let b = ["a", "x", "c", "d", "e"];
        assert_eq!(diff(&a, &b), vec![range(1, 2, 1, 2), range(4, 4, 4, 5)]);
        assert_eq!(diff(&a, &a), vec![]);
        assert_eq!(diff(&["a"], &["b"]), vec![range(0, 1, 0, 1)]);
    }

    #[test]
    fn tokenize_splits_words_and_newlines() {
        let w = tokenize("let x = foo(1);\nbar");
        let keys: Vec<_> = w.iter().map(|w| w.key).collect();
        assert_eq!(keys, ["let", "x", "foo", "1", "\n", "bar"]);
    }

    #[test]
    fn word_fragments_mark_changed_words_only() {
        let blocks = compare_and_split("let a = foo(1);", "let a = bar(1);", 1, 1);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].lines, range(0, 1, 0, 1));
        assert_eq!(blocks[0].fragments, vec![range(8, 11, 8, 11)]);
    }

    #[test]
    fn lines_pair_with_their_match_not_by_position() {
        // one old line, three new lines: the old line matches the *third* new line
        let blocks = compare_and_split("    return value + 1", "    // comment\n    log(value)\n    return value + 2", 1, 3);
        let lines: Vec<_> = blocks.iter().map(|b| b.lines).collect();
        assert_eq!(lines.last().unwrap().s2, 2, "{:?}", lines);
        assert_eq!(lines.last().unwrap(), &range(0, 1, 2, 3));
    }

    /// Cross-check against diffbandit's Lua: `XCHECK_CASES=cases.txt cargo test xcheck -- --ignored`
    /// (records separated by 0x1E, fields text1 0x1F text2 0x1F count1 0x1F count2).
    #[test]
    #[ignore]
    fn xcheck_against_lua() {
        let path = std::env::var("XCHECK_CASES").unwrap();
        let data = std::fs::read_to_string(&path).unwrap();
        let mut out = String::new();
        for rec in data.split('\x1e') {
            let f: Vec<&str> = rec.split('\x1f').collect();
            let res = compare_and_split(f[0], f[1], f[2].parse().unwrap(), f[3].parse().unwrap());
            let parts: Vec<String> = res
                .iter()
                .map(|b| {
                    let fr: Vec<String> = b.fragments.iter().map(|x| format!("{}-{}/{}-{}", x.s1, x.e1, x.s2, x.e2)).collect();
                    format!("L{},{},{},{}@{},{}[{}]", b.lines.s1, b.lines.e1, b.lines.s2, b.lines.e2, b.start1, b.start2, fr.join(" "))
                })
                .collect();
            out.push_str(&parts.join(";"));
            out.push('\n');
        }
        std::fs::write(format!("{}.rust", path), out).unwrap();
    }
}
