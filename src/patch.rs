//! Reads `git diff` output (also `git show` and `git log -p`) and prints it with ribbons.
use crate::config::{Config, DiffMode, Rgb};
use crate::render::hunk::{printable, Cell, Hunk};
use crate::render::row::{Painter, Style};
use crate::theme::{Highlighter, Kind};

#[derive(Debug, PartialEq)]
enum Item {
    /// A line that is not part of a patch: commit headers, messages, combined diffs.
    Text(String),
    File(FilePatch),
}

#[derive(Debug, Default, PartialEq)]
pub struct FilePatch {
    pub old: String,
    pub new: String,
    /// Header lines worth showing: renames, modes, binary files.
    pub notes: Vec<String>,
    hunks: Vec<PatchHunk>,
}

#[derive(Debug, Default, PartialEq)]
struct PatchHunk {
    old_start: usize,
    new_start: usize,
    /// What git found the hunk to be in, usually a function.
    section: String,
    lines: Vec<(char, String)>,
}

/// `@@ -1,3 +1,4 @@ section` -> hunk, old line count, new line count
fn hunk_header(line: &str) -> Option<(PatchHunk, usize, usize)> {
    let (ranges, section) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |s: &str| match s.split_once(',') {
        Some((a, n)) => Some((a.parse().ok()?, n.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    };
    let ((old_start, m), (new_start, n)) = (range(old)?, range(new)?);
    Some((PatchHunk { old_start, new_start, section: section.trim().to_string(), lines: Vec::new() }, m, n))
}

fn path(s: &str) -> String {
    let s = s.split('\t').next().unwrap_or(s).trim_matches('"');
    s.strip_prefix("a/").or_else(|| s.strip_prefix("b/")).unwrap_or(s).to_string()
}

fn parse(input: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut lines = input.lines().map(|raw| (strip_ansi(raw, false), raw)).peekable();
    let mut in_header = false;
    while let Some((line, raw)) = lines.next() {
        let line = line.as_str();
        if let Some(names) = line.strip_prefix("diff --git ") {
            // both names are the same unless the file was renamed, which has its own lines
            let name = names.split_once(" b/").or_else(|| names.split_once(" \"b/")).map_or(names, |(_, b)| b);
            let name = path(name);
            items.push(Item::File(FilePatch { old: name.clone(), new: name, ..FilePatch::default() }));
            in_header = true;
            continue;
        }
        // plain `diff -u` output has no "diff --git" line
        if !in_header && line.starts_with("--- ") && lines.peek().is_some_and(|(l, _)| l.starts_with("+++ ")) {
            items.push(Item::File(FilePatch::default()));
            in_header = true;
        }
        if let (Some(Item::File(f)), Some((mut h, mut m, mut n))) = (items.last_mut(), hunk_header(line)) {
            in_header = false;
            // the counts say where the hunk ends, whatever its lines look like
            while m > 0 || n > 0 || lines.peek().is_some_and(|(l, _)| l.starts_with('\\')) {
                let Some((l, _)) = lines.next() else { break };
                let mark = l.chars().next().unwrap_or(' ');
                match mark {
                    '-' => m = m.saturating_sub(1),
                    '+' => n = n.saturating_sub(1),
                    '\\' => continue,
                    _ => (m, n) = (m.saturating_sub(1), n.saturating_sub(1)),
                }
                h.lines.push((mark, printable(l.get(1..).unwrap_or(""))));
            }
            f.hunks.push(h);
            continue;
        }
        match items.last_mut() {
            Some(Item::File(f)) if in_header => {
                if let Some(p) = line.strip_prefix("--- ") {
                    f.old = path(p);
                } else if let Some(p) = line.strip_prefix("+++ ") {
                    f.new = path(p);
                } else if let Some(p) = line.strip_prefix("rename from ").or_else(|| line.strip_prefix("copy from ")) {
                    f.old = path(p);
                } else if let Some(p) = line.strip_prefix("rename to ").or_else(|| line.strip_prefix("copy to ")) {
                    f.new = path(p);
                } else if line.is_empty() {
                    in_header = false;
                    items.push(Item::Text(String::new()));
                } else if !line.starts_with("index ") && !line.starts_with("similarity ") {
                    if line.starts_with("new file") {
                        f.old = "/dev/null".into();
                    } else if line.starts_with("deleted file") {
                        f.new = "/dev/null".into();
                    } else {
                        f.notes.push(line.to_string());
                    }
                }
            }
            _ => items.push(Item::Text(raw.to_string())),
        }
    }
    items
}

impl PatchHunk {
    /// Compare the hunk's old and new text again, which pairs lines better than git does.
    fn lay_out(&self, cfg: &Config) -> Hunk {
        let side = |skip: char| -> Vec<String> { self.lines.iter().filter(|l| l.0 != skip).map(|l| l.1.clone()).collect() };
        Hunk::from_lines((&side('+'), self.old_start), (&side('-'), self.new_start), cfg.ignore_whitespace, cfg.word_diff)
    }
}

/// Remove escape sequences: git colours its output for pagers and lazygit. With
/// `keep_colors`, colours stay and the rest of the line is made printable.
fn strip_ansi(s: &str, keep_colors: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('\x1b') {
        out.push_str(&if keep_colors { printable(&rest[..at]) } else { rest[..at].to_string() });
        rest = &rest[at + 1..];
        let Some(body) = rest.strip_prefix('[') else { continue };
        // parameters and intermediates up to the final byte
        let end = body.find(|c| ('@'..='~').contains(&c)).map_or(body.len(), |e| e + 1);
        if keep_colors && body[..end].ends_with('m') {
            out.push_str("\x1b[");
            out.push_str(&body[..end]);
        }
        rest = &body[end..];
    }
    out + &if keep_colors { printable(rest) } else { rest.to_string() }
}

/// Print the patches in `input`.
pub fn render(input: &str, cfg: &Config, hl: &Highlighter, p: &mut Painter) -> String {
    let mut out = String::new();
    for (i, item) in parse(input).into_iter().enumerate() {
        match item {
            Item::Text(t) => {
                out.push_str(&if p.color { strip_ansi(&t, true) } else { printable(&strip_ansi(&t, false)) });
                out.push('\n');
            }
            Item::File(f) => {
                let hunks: Vec<(String, Hunk)> = f.hunks.iter().map(|h| (h.section.clone(), h.lay_out(cfg))).collect();
                if i > 0 {
                    out.push('\n');
                }
                render_file(&f, &hunks, cfg, hl, p, &mut out);
            }
        }
    }
    out
}

/// Print one file: title, notes, then each hunk with what it is in.
pub fn render_file(f: &FilePatch, hunks: &[(String, Hunk)], cfg: &Config, hl: &Highlighter, p: &mut Painter, out: &mut String) {
    let pal = p.palette.clone();
    let dim = |c: Rgb| Style { fg: Some(c), ..Style::default() };
    if cfg.file_header {
        let stats = hunks.iter().map(|h| h.1.stats()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        out.push_str(&(p.title(&f.old, &f.new, stats) + "\n"));
    }
    for n in &f.notes {
        out.push_str(&(p.fitted(&printable(n), p.width, dim(pal.line_number)) + "\n"));
    }
    p.fit_ribbons(hunks.iter().flat_map(|h| &h.1.ribbons).map(|r| (r.lt - r.rt).abs().max((r.lb - r.rb).abs())));
    p.digits = [0; 2];
    if cfg.line_numbers {
        p.fit_numbers(hunks.iter().map(|h| &h.1));
    }
    // one column of a new or deleted file needs only one line number
    let one_side = f.old == "/dev/null" || f.new == "/dev/null";
    for (i, (section, h)) in hunks.iter().enumerate() {
        if i > 0 || !section.is_empty() {
            let label = if section.is_empty() { String::new() } else { format!("{} ", printable(section)) };
            let used: usize = 4 + unicode_width::UnicodeWidthStr::width(label.as_str());
            let line = format!("┈┈┈ {label}{}", "┈".repeat(p.width.saturating_sub(used)));
            out.push_str(&(p.fitted(&line, p.width, dim(pal.line_number)) + "\n"));
        }
        let (old, new) = if f.new == "/dev/null" { (&f.old, &f.old) } else if f.old == "/dev/null" { (&f.new, &f.new) } else { (&f.old, &f.new) };
        let spans = |path: &str, v: &[Cell]| hl.lines(path, v.iter().map(|c| c.text.as_str()));
        let (left, right) = (spans(old, &h.left), spans(new, &h.right));
        if cfg.mode == DiffMode::SideBySide {
            out.push_str(&p.hunk(h, &left, &right));
            continue;
        }
        // how far the old line numbers are ahead of the new ones, for context lines
        let mut old_num = h.left.iter().filter(|c| c.kind == Kind::Context).map(|c| c.num);
        for &(is_left, i) in &h.order {
            let (c, s) = if is_left { (&h.left[i], &left[i]) } else { (&h.right[i], &right[i]) };
            let nums = match (c.kind, is_left) {
                (Kind::Context, _) => [old_num.next(), Some(c.num)],
                (_, true) => [Some(c.num), None],
                (_, false) => [None, Some(c.num)],
            };
            let one = [Some(c.num)];
            // in one column a changed line reads as removed or added
            let kind = if c.kind == Kind::Change { if is_left { Kind::Delete } else { Kind::Add } } else { c.kind };
            let c = Cell { kind, fill: kind, band: kind, ..c.clone() };
            let mark = match kind {
                Kind::Delete => "-",
                Kind::Add => "+",
                _ => " ",
            };
            if !p.color {
                out.push_str(mark);
            }
            out.push_str(&(p.single(&c, s, if one_side { &one } else { &nums }) + "\n"));
        }
    }
}

/// Print two whole files compared.
pub fn render_pair(names: (&str, &str), old: &str, new: &str, cfg: &Config, hl: &Highlighter, p: &mut Painter) -> String {
    let hunks = Hunk::split_files(old, new, cfg.context, cfg.ignore_whitespace, cfg.word_diff);
    let hunks: Vec<(String, Hunk)> = hunks.into_iter().map(|h| (String::new(), h)).collect();
    let mut out = String::new();
    if !hunks.is_empty() {
        let f = FilePatch { old: names.0.into(), new: names.1.into(), ..FilePatch::default() };
        render_file(&f, &hunks, cfg, hl, p, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "commit abc\n\n    message\n\ndiff --git a/q.sql b/q.sql\nindex 1..2 100644\n--- a/q.sql\n+++ b/q.sql\n@@ -1,3 +1,2 @@ part\n one\n--- old comment\n-+++ x\n+two\n\\ No newline at end of file\ndiff --git a/o.txt b/n.txt\nsimilarity index 100%\nrename from o.txt\nrename to n.txt\ndiff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n";

    #[test]
    fn parses_by_line_counts_not_by_looks() {
        let items = parse(DIFF);
        assert_eq!(items[..4], ["commit abc", "", "    message", ""].map(|s| Item::Text(s.into())));
        let files: Vec<&FilePatch> = items.iter().filter_map(|i| if let Item::File(f) = i { Some(f) } else { None }).collect();
        assert_eq!(files.len(), 3);
        let lines: Vec<(char, &str)> = files[0].hunks[0].lines.iter().map(|(c, s)| (*c, s.as_str())).collect();
        assert_eq!(lines, [(' ', "one"), ('-', "-- old comment"), ('-', "+++ x"), ('+', "two")]);
        assert_eq!((files[1].old.as_str(), files[1].new.as_str()), ("o.txt", "n.txt"));
        assert_eq!(files[2].notes, ["Binary files a/i.png and b/i.png differ"]);
    }

    #[test]
    fn strips_colour_codes() {
        assert_eq!(strip_ansi("\x1b[1mdiff --git\x1b[m", false), "diff --git");
        assert_eq!(strip_ansi("\x1b[33mcommit\x1b[m \x1b[2J\x1b]0;x\x07", true), "\x1b[33mcommit\x1b[m ]0;x\u{2407}");
    }

    #[test]
    fn plain_output_shows_both_sides() {
        let cfg = Config { file_header: false, ..Config::default() };
        let hl = Highlighter::new(&cfg).unwrap();
        let mut p = Painter { palette: hl.palette.clone(), color: false, lazygit: false, line_images: Vec::new(), kitty: None, digits: [0; 2], width: 50 };
        let d = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n a\n-b c\n+b d\n";
        let out = render(d, &cfg, &hl, &mut p);
        let rows: Vec<&str> = out.lines().collect();
        assert_eq!(rows[0].split_whitespace().collect::<Vec<_>>(), ["a", "│", "1", "1", "│a"]);
        assert_eq!(rows[1].split_whitespace().collect::<Vec<_>>(), ["b", "c", "2~", "~2", "b", "d"]);
        let new = render("--- /dev/null\n+++ b/x\n@@ -0,0 +1,2 @@\n+a\n+b\n", &cfg, &hl, &mut p);
        assert!(new.lines().all(|l| l.chars().position(|c| c == 'a' || c == 'b') > Some(25)), "{new}");
        let unified = render(d, &Config { mode: DiffMode::Unified, ..cfg }, &hl, &mut p);
        assert_eq!(unified.lines().map(|l| l.chars().next().unwrap()).collect::<String>(), " -+");
    }
}
