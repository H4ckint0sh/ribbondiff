//! Intraline word emphasis for changed lines.

use super::myers::{myers, Op};

#[derive(Debug, Clone, Copy)]
pub struct WordSpan { pub start: usize, pub end: usize }

fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut kind: Option<u8> = None;
    for c in s.chars() {
        let k = if c.is_whitespace() { 0 }
                else if c.is_alphanumeric() || c == '_' { 1 }
                else { 2 };
        if Some(k) != kind && !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
        cur.push(c);
        kind = Some(k);
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

fn spans_from(tokens: &[String], indices: &[usize]) -> Vec<WordSpan> {
    let mut spans = Vec::new();
    let mut offset = 0usize;
    let mut i = 0usize;
    for (ti, tok) in tokens.iter().enumerate() {
        let len = tok.len();
        if i < indices.len() && indices[i] == ti {
            spans.push(WordSpan { start: offset, end: offset + len });
            i += 1;
        }
        offset += len;
    }
    spans
}

pub fn emphasis(left: &str, right: &str) -> (Vec<WordSpan>, Vec<WordSpan>) {
    let lt = tokenize(left);
    let rt = tokenize(right);
    if lt.is_empty() && rt.is_empty() { return (vec![], vec![]); }
    let ops = myers(&lt, &rt);
    let mut l_idx = Vec::new();
    let mut r_idx = Vec::new();
    let (mut li, mut ri) = (0usize, 0usize);
    for op in ops {
        match op {
            Op::Equal(n) => { li += n; ri += n; }
            Op::Delete(n) => { for _ in 0..n { l_idx.push(li); li += 1; } }
            Op::Insert(n) => { for _ in 0..n { r_idx.push(ri); ri += 1; } }
        }
    }
    (spans_from(&lt, &l_idx), spans_from(&rt, &r_idx))
}
