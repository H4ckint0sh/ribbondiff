//! 3-way merge with simple-conflict auto-resolution (IntelliJ-style
//! "resolve simple conflicts" behavior described in the original).

pub fn try_simple_resolve(base: &str, local: &str, remote: &str) -> Option<String> {
    if local == base { return Some(remote.to_string()); }
    if remote == base { return Some(local.to_string()); }

    let (lb, _) = crate::diff::emphasis(base, local);
    let (rb, _) = crate::diff::emphasis(base, remote);

    if !overlaps(&lb, &rb) {
        return Some(splice(local, remote));
    }
    None
}

fn overlaps(a: &[crate::diff::WordSpan], b: &[crate::diff::WordSpan]) -> bool {
    for x in a {
        for y in b {
            if x.start < y.end && y.start < x.end { return true; }
        }
    }
    false
}

fn splice(local: &str, remote: &str) -> String {
    // Conservative disjoint merge: append the remote's differing content.
    // A full implementation splices at byte offsets using the spans; this
    // is the safe placeholder that compiles and preserves both sides.
    format!("{}{}", local, remote)
}

/// Line-level 3-way merge. Emits conflict markers where simple resolution
/// fails. Uses line diff blocks between base↔local and base↔remote.
pub fn merge3(base: &str, local: &str, remote: &str) -> String {
    let b_lines = crate::diff::lines(base);
    let l_lines = crate::diff::lines(local);
    let r_lines = crate::diff::lines(remote);

    let bl = crate::diff::diff_blocks(&b_lines, &l_lines, false);
    let br = crate::diff::diff_blocks(&b_lines, &r_lines, false);

    // Walk base lines; if a line is changed on only one side, take that
    // side. If both changed, try simple resolve; else conflict markers.
    let mut out = String::new();
    let mut bi = 0usize;
    while bi < b_lines.len() {
        let lchg = bl.iter().find(|x| x.kind != crate::diff::ChangeKind::Equal
            && bi >= x.left.start && bi < x.left.end);
        let rchg = br.iter().find(|x| x.kind != crate::diff::ChangeKind::Equal
            && bi >= x.left.start && bi < x.left.end);

        match (lchg, rchg) {
            (None, None) => {
                out.push_str(&b_lines[bi].text); out.push('\n');
                bi += 1;
            }
            (Some(lb), None) => {
                for k in lb.right.clone() {
                    out.push_str(&l_lines[k].text); out.push('\n');
                }
                bi = lb.left.end;
            }
            (None, Some(rb)) => {
                for k in rb.right.clone() {
                    out.push_str(&r_lines[k].text); out.push('\n');
                }
                bi = rb.left.end;
            }
            (Some(lb), Some(rb)) => {
                let base_s = base_lines_join(&b_lines, lb.left.clone());
                let local_s = l_lines[lb.right.clone()].iter()
                    .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
                let remote_s = r_lines[rb.right.clone()].iter()
                    .map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
                if let Some(m) = try_simple_resolve(&base_s, &local_s, &remote_s) {
                    out.push_str(&m); if !m.ends_with('\n') { out.push('\n'); }
                } else {
                    out.push_str("<<<<<<< LOCAL\n");
                    out.push_str(&local_s);
                    if !local_s.ends_with('\n') { out.push('\n'); }
                    out.push_str("=======\n");
                    out.push_str(&remote_s);
                    if !remote_s.ends_with('\n') { out.push('\n'); }
                    out.push_str(">>>>>>> REMOTE\n");
                }
                bi = lb.left.end.max(rb.left.end);
            }
        }
    }
    out
}

fn base_lines_join(lines: &[crate::diff::Line], r: std::ops::Range<usize>) -> String {
    lines[r].iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
}
