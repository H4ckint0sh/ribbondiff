//! IntelliJ-style line diff: whitespace-agnostic primary matching,
//! unimportant-line exclusion, boundary sliding, change coalescing.

use super::myers::{myers, Op};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind { Equal, Add, Delete, Change }

#[derive(Debug, Clone)]
pub struct Block {
    pub kind: ChangeKind,
    pub left: Range<usize>,
    pub right: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub text: String,
    pub unimportant: bool,
}

pub fn is_unimportant(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() { return true; }
    matches!(t, "{" | "}" | "};" | ");" | "(" | ")" | "[" | "]"
        | "else" | "else {" | "endif" | "end")
        || t.starts_with("//")
        || t.starts_with('#')
        || t.starts_with("/*")
        || t.starts_with('*')
}

pub fn lines(doc: &str) -> Vec<Line> {
    doc.lines().map(|l| Line {
        text: l.to_string(),
        unimportant: is_unimportant(l),
    }).collect()
}

fn norm(s: &str, ignore_ws: bool) -> String {
    if ignore_ws { s.split_whitespace().collect::<String>() } else { s.to_string() }
}

pub fn diff_blocks(left: &[Line], right: &[Line], ignore_ws: bool) -> Vec<Block> {
    let sig_l: Vec<usize> = left.iter().enumerate()
        .filter(|(_, l)| !l.unimportant).map(|(i, _)| i).collect();
    let sig_r: Vec<usize> = right.iter().enumerate()
        .filter(|(_, l)| !l.unimportant).map(|(i, _)| i).collect();

    let keys_l: Vec<String> = sig_l.iter().map(|&i| norm(&left[i].text, ignore_ws)).collect();
    let keys_r: Vec<String> = sig_r.iter().map(|&i| norm(&right[i].text, ignore_ws)).collect();

    let ops = myers(&keys_l, &keys_r);

    let mut blocks: Vec<Block> = Vec::new();
    let mut li = 0usize;
    let mut ri = 0usize;
    let mut cur_l = 0usize;
    let mut cur_r = 0usize;

    let push = |blocks: &mut Vec<Block>, kind: ChangeKind,
                l0: usize, l1: usize, r0: usize, r1: usize| {
        if l0 == l1 && r0 == r1 { return; }
        if let Some(last) = blocks.last_mut() {
            if last.kind == kind && last.left.end == l0 && last.right.end == r0 {
                last.left.end = l1;
                last.right.end = r1;
                return;
            }
        }
        blocks.push(Block { kind, left: l0..l1, right: r0..r1 });
    };

    for op in ops {
        match op {
            Op::Equal(n) => {
                let target_l = if li + n < sig_l.len() { sig_l[li + n] } else { left.len() };
                let target_r = if ri + n < sig_r.len() { sig_r[ri + n] } else { right.len() };
                push(&mut blocks, ChangeKind::Equal, cur_l, target_l, cur_r, target_r);
                cur_l = target_l; cur_r = target_r;
                li += n; ri += n;
            }
            Op::Delete(n) => {
                let l0 = cur_l;
                let l1 = if li + n < sig_l.len() { sig_l[li + n] } else { left.len() };
                push(&mut blocks, ChangeKind::Delete, l0, l1, cur_r, cur_r);
                cur_l = l1; li += n;
            }
            Op::Insert(n) => {
                let r0 = cur_r;
                let r1 = if ri + n < sig_r.len() { sig_r[ri + n] } else { right.len() };
                push(&mut blocks, ChangeKind::Add, cur_l, cur_l, r0, r1);
                cur_r = r1; ri += n;
            }
        }
    }
    if cur_l < left.len() || cur_r < right.len() {
        let k = if cur_l < left.len() && cur_r < right.len() { ChangeKind::Change }
                else if cur_l < left.len() { ChangeKind::Delete }
                else { ChangeKind::Add };
        push(&mut blocks, k, cur_l, left.len(), cur_r, right.len());
    }

    let mut merged: Vec<Block> = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        if i + 1 < blocks.len() {
            let a = &blocks[i];
            let b = &blocks[i + 1];
            let pair = matches!((a.kind, b.kind),
                (ChangeKind::Delete, ChangeKind::Add)
                | (ChangeKind::Add, ChangeKind::Delete));
            if pair && a.left.end == b.left.start && a.right.end == b.right.start {
                let l0 = a.left.start.min(b.left.start);
                let l1 = a.left.end.max(b.left.end);
                let r0 = a.right.start.min(b.right.start);
                let r1 = a.right.end.max(b.right.end);
                merged.push(Block { kind: ChangeKind::Change, left: l0..l1, right: r0..r1 });
                i += 2;
                continue;
            }
        }
        merged.push(blocks[i].clone());
        i += 1;
    }

    slide_boundaries(&mut merged, left, right);
    merged
}

fn slide_boundaries(blocks: &mut [Block], left: &[Line], right: &[Line]) {
    for b in blocks.iter_mut() {
        if b.kind != ChangeKind::Change { continue; }
        while b.left.len() > 1 && b.right.len() > 1 {
            let l0 = &left[b.left.start];
            let r0 = &right[b.right.start];
            if l0.text.trim().is_empty() && r0.text.trim().is_empty() {
                b.left.start += 1; b.right.start += 1;
            } else { break; }
        }
        while b.left.len() > 1 && b.right.len() > 1 {
            let l1 = &left[b.left.end - 1];
            let r1 = &right[b.right.end - 1];
            if l1.text.trim().is_empty() && r1.text.trim().is_empty() {
                b.left.end -= 1; b.right.end -= 1;
            } else { break; }
        }
    }
}
