//! Three-way merge view: local, result and remote side by side, with ribbons from the result
//! to each side. Changes that do not conflict are in the result from the start.
use crate::config::Config;
use crate::merge::{pieces, push_conflict, push_lines, Change, Merged, Piece};
use crate::render::hunk::{Cell, Hunk};
use crate::render::ribbon::Ribbon;
use crate::render::row::{fit, Painter, Style};
use crate::theme::{Highlighter, Kind, Span};
use crate::tui::{Screen, JUMP_CONTEXT};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use crossterm::terminal;
use std::ops::Range;

const LOCAL: usize = 0;
const RESULT: usize = 1;
const REMOTE: usize = 2;

#[derive(Clone, PartialEq, Debug)]
enum Choice {
    /// The automatic merge, or for a conflict nothing yet.
    Start,
    /// Sides in the order they were taken: 0 = local, 1 = remote.
    Sides(Vec<usize>),
    Base,
}

struct View<'a> {
    name: String,
    cfg: &'a Config,
    hl: &'a Highlighter,
    pieces: Vec<Piece>,
    /// One per change.
    choices: Vec<Choice>,
    selected: usize,
    /// Local to result, and result to remote.
    pairs: [Hunk; 2],
    /// The result's lines, coloured from both pairs.
    result: Vec<Cell>,
    spans: [Vec<Vec<Span>>; 3],
    /// Lines of each change in each pane.
    rows: Vec<[Range<usize>; 3]>,
    top: [usize; 3],
    focus: usize,
    skip: usize,
}

fn open(c: &Change, choice: &Choice) -> bool {
    c.auto.is_none() && *choice == Choice::Start
}

/// The result's text for a change; an open conflict shows the base.
fn chosen(c: &Change, choice: &Choice) -> String {
    match choice {
        Choice::Start => c.auto.clone().unwrap_or_else(|| c.base.clone()),
        Choice::Base => c.base.clone(),
        Choice::Sides(s) => {
            let mut out = String::new();
            s.iter().for_each(|s| push_lines(&mut out, &c.sides[*s]));
            out
        }
    }
}

impl<'a> View<'a> {
    fn new(name: &str, [base, local, remote]: [&str; 3], cfg: &'a Config, hl: &'a Highlighter) -> View<'a> {
        let pieces = pieces(base, local, remote);
        let choices = vec![Choice::Start; pieces.iter().filter(|p| matches!(p, Piece::Change(_))).count()];
        let mut v = View {
            name: name.into(),
            cfg,
            hl,
            pieces,
            choices,
            selected: 0,
            pairs: Default::default(),
            result: Vec::new(),
            spans: Default::default(),
            rows: Vec::new(),
            top: [0; 3],
            focus: RESULT,
            skip: 0,
        };
        let first = v.changes().position(|(c, ch)| open(c, ch));
        v.selected = first.unwrap_or(0);
        v.build();
        v.show_selected();
        v
    }

    fn changes(&self) -> impl DoubleEndedIterator<Item = (&Change, &Choice)> + ExactSizeIterator {
        let all: Vec<&Change> = self.pieces.iter().filter_map(|p| if let Piece::Change(c) = p { Some(c) } else { None }).collect();
        all.into_iter().zip(&self.choices)
    }

    fn conflicts(&self) -> usize {
        self.changes().filter(|(c, ch)| open(c, ch)).count()
    }

    /// Lay out the panes for the current choices.
    fn build(&mut self) {
        let mut pairs: [Hunk; 2] = Default::default();
        let mut rows = Vec::new();
        for p in &self.pieces {
            let at = [pairs[0].left.len(), pairs[0].right.len(), pairs[1].right.len()];
            let (sides, text, conflict, selected) = match p {
                Piece::Same(t) => ([t, t], t.clone(), false, false),
                Piece::Change(c) => {
                    let choice = &self.choices[rows.len()];
                    ([&c.sides[0], &c.sides[1]], chosen(c, choice), open(c, choice), rows.len() == self.selected)
                }
            };
            let result: Vec<String> = text.lines().map(crate::render::hunk::printable).collect();
            for (i, pair) in pairs.iter_mut().enumerate() {
                let side: Vec<String> = sides[i].lines().map(crate::render::hunk::printable).collect();
                let (s, r) = ((&side[..], at[2 * i] + 1), (&result[..], at[RESULT] + 1));
                // green: in the result but not on this side; red: on this side but not in the result
                let mut h = Hunk::from_lines(s, r, self.cfg.ignore_whitespace, self.cfg.word_diff);
                if i == 1 {
                    h = h.mirrored();
                }
                for c in h.left.iter_mut().chain(&mut h.right) {
                    c.selected = selected;
                    if conflict && c.kind != Kind::Context {
                        (c.kind, c.fill, c.band, c.tail) = (Kind::Delete, Kind::Delete, Kind::Delete, None);
                        c.emph.clear();
                    }
                    c.under = c.under.map(|k| if conflict { Kind::Delete } else { k });
                }
                h.ribbons.iter_mut().filter(|_| conflict).for_each(|r| r.kind = Kind::Delete);
                pair.append(h);
            }
            if let Piece::Change(_) = p {
                rows.push([at[0]..pairs[0].left.len(), at[1]..pairs[0].right.len(), at[2]..pairs[1].right.len()]);
            }
        }
        self.result = pairs[0]
            .right
            .iter()
            .zip(&pairs[1].left)
            .map(|(a, b)| Cell { under: a.under.or(b.under), ..if a.kind == Kind::Context { b } else { a }.clone() })
            .collect();
        let lines = |v: &[Cell]| self.hl.lines(&self.name, v.iter().map(|c| c.text.as_str()));
        self.spans = [lines(&pairs[0].left), lines(&self.result), lines(&pairs[1].right)];
        (self.pairs, self.rows) = (pairs, rows);
        self.top = [0, 1, 2].map(|i| self.top[i].min(self.spans[i].len().saturating_sub(1)));
    }

    /// Put the selected change at the same height in all panes.
    fn show_selected(&mut self) {
        let Some(r) = self.rows.get(self.selected) else { return };
        let up = r.iter().map(|r| r.start).min().unwrap_or(0).min(JUMP_CONTEXT);
        self.top = [0, 1, 2].map(|i| r[i].start - up);
    }

    /// Select the next or previous change, or only among open conflicts.
    fn select(&mut self, forward: bool, conflicts: bool) -> bool {
        let fits: Vec<usize> = self.changes().enumerate().filter(|(_, (c, ch))| !conflicts || open(c, ch)).map(|(i, _)| i).collect();
        let to = if forward { fits.iter().find(|i| **i > self.selected) } else { fits.iter().rev().find(|i| **i < self.selected) };
        let Some(&to) = to else { return false };
        self.selected = to;
        self.build();
        self.show_selected();
        true
    }

    fn choose(&mut self, choice: Choice) {
        if let Some(c) = self.choices.get_mut(self.selected) {
            *c = choice;
            self.build();
        }
    }

    /// Take a side of the selected change after what was taken before, or put it back.
    fn take(&mut self, side: usize) {
        let mut sides = match self.choices.get(self.selected) {
            Some(Choice::Sides(s)) => s.clone(),
            _ => Vec::new(),
        };
        match sides.iter().position(|s| *s == side) {
            Some(i) => _ = sides.remove(i),
            None => sides.push(side),
        }
        self.choose(if sides.is_empty() { Choice::Start } else { Choice::Sides(sides) });
    }

    /// Scroll a pane; the others follow through the lines that face each other.
    fn scroll(&mut self, pane: usize, by: isize) {
        let last = [0, 1, 2].map(|i| self.spans[i].len().saturating_sub(1));
        let step = |facing: &[usize], from: usize, to: usize| {
            let at = |row: usize| facing.get(row).map_or(0, |r| *r as isize);
            at(to) - at(from)
        };
        let to = self.top[pane].saturating_add_signed(by).min(last[pane]);
        let was = self.top[RESULT];
        if pane != RESULT {
            let facing = if pane == LOCAL { &self.pairs[0].facing.0 } else { &self.pairs[1].facing.1 };
            self.top[RESULT] = was.saturating_add_signed(step(facing, self.top[pane], to)).min(last[RESULT]);
        }
        self.top[pane] = to;
        for (other, facing) in [(LOCAL, &self.pairs[0].facing.1), (REMOTE, &self.pairs[1].facing.0)] {
            if other != pane {
                self.top[other] = self.top[other].saturating_add_signed(step(facing, was, self.top[RESULT])).min(last[other]);
            }
        }
    }

    /// The change whose arrow stands in line `row` of the local (0) or remote (1) pane.
    fn arrow(&self, side: usize, row: usize) -> Option<usize> {
        self.changes().zip(&self.rows).position(|((c, choice), r)| {
            r[2 * side].start == row && !r[2 * side].is_empty() && c.sides[side] != c.base && chosen(c, choice) != c.sides[side] && !matches!(choice, Choice::Sides(s) if s.contains(&side))
        })
    }

    fn merged(&self) -> Merged {
        let mut out = Merged { text: String::new(), conflicts: self.conflicts() };
        let mut changes = self.changes();
        for p in &self.pieces {
            match p {
                Piece::Same(t) => push_lines(&mut out.text, t),
                Piece::Change(_) => {
                    let (c, choice) = changes.next().expect("one choice per change");
                    if open(c, choice) { push_conflict(&mut out.text, &c.sides) } else { push_lines(&mut out.text, &chosen(c, choice)) }
                }
            }
        }
        out
    }

    fn frame(&self, p: &mut Painter, rows: usize, message: &str) -> (Vec<String>, Vec<u32>) {
        let (conn, digits) = (p.conn_cols(), p.digits);
        let nums = digits.map(|d| if d == 0 { 0 } else { d + 1 });
        let [lw, mw, _] = p.merge_cols();
        let left = lw + nums[0] + 2 + conn;
        let middle = nums[1] + mw + 2 + conn;
        let open = self.conflicts();
        let state = format!("  {}/{} changes, {open} conflict{} ", (self.selected + 1).min(self.rows.len()), self.rows.len(), if open == 1 { "" } else { "s" });
        let bar = fit(" Local", left) + &fit(&format!("Result  {}", self.name), middle.saturating_sub(2)) + "  Remote";
        let bar = fit(&bar, p.width.saturating_sub(state.len())) + &state;
        let head = Style { fg: Some(p.palette.header), bg: Some(p.palette.header_bg), bold: true, ..Style::default() };
        let mut lines = vec![p.fitted(&bar, p.width, head)];

        let mut ids = Vec::new();
        let mut columns = Vec::new();
        for (i, pair) in self.pairs.iter().enumerate() {
            let (l, r) = (self.top[i] as f64, self.top[i + 1] as f64);
            let visible: Vec<Ribbon> = pair.ribbons.iter().map(|x| x.shifted(l, r)).filter(|x| x.visible(rows)).collect();
            let (column, used) = p.connectors(&visible, rows);
            columns.push(column);
            ids.extend(used);
        }
        let panes: [&[Cell]; 3] = [&self.pairs[0].left, &self.result, &self.pairs[1].right];
        for y in 0..rows {
            let cell = |i: usize| panes[i].get(self.top[i] + y).map(|c| (c, self.spans[i][self.top[i] + y].as_slice()));
            let arrows = [0, 1].map(|s| self.arrow(s, self.top[2 * s] + y).is_some());
            lines.push(p.merge_row([cell(0), cell(1), cell(2)], [&columns[0][y], &columns[1][y]], arrows, self.skip));
        }
        let help = " > < take local/remote   b both   x neither   u undo   n N conflict   ]c [c change   w save   q quit";
        let text = if message.is_empty() { help } else { message };
        let style = Style { fg: Some(p.palette.header), bg: Some(p.palette.header_bg), ..Style::default() };
        lines.push(p.fitted(text, p.width, style));
        (lines, ids)
    }

    /// A click on an arrow takes that side; elsewhere it selects the change under it.
    fn click(&mut self, p: &Painter, x: usize, y: usize) {
        let nums = p.digits.map(|d| if d == 0 { 0 } else { d + 1 });
        let [lw, mw, _] = p.merge_cols();
        let local_arrow = lw + 1 + nums[0];
        let result = local_arrow + 1 + p.conn_cols();
        let remote_arrow = result + nums[1] + 1 + mw + 1 + p.conn_cols();
        for (side, at) in [(0, local_arrow), (1, remote_arrow)] {
            if let Some(i) = self.arrow(side, self.top[2 * side] + y).filter(|_| x == at) {
                self.selected = i;
                return self.take(side);
            }
        }
        let pane = if x < result { LOCAL } else if x < remote_arrow { RESULT } else { REMOTE };
        if let Some(i) = self.rows.iter().position(|r| r[pane].contains(&(self.top[pane] + y))) {
            self.selected = i;
            self.build();
        }
    }
}

/// Merge `texts` (base, local, remote) by hand; None when the user quits without saving.
pub fn run(name: &str, texts: [&str; 3], cfg: &Config, hl: &Highlighter, p: &mut Painter) -> Result<Option<Merged>> {
    let mut v = View::new(name, texts, cfg, hl);
    let mut screen = Screen::enter()?;
    let (mut pending, mut message, mut quitting) = (None, "", false);
    let saved = loop {
        let (w, h) = terminal::size()?;
        p.width = w as usize;
        p.digits = if cfg.line_numbers { [v.spans.iter().map(Vec::len).max().unwrap_or(1).max(1).to_string().len(); 2] } else { [0; 2] };
        let rows = (h as usize).saturating_sub(2);
        let (lines, ids) = v.frame(p, rows, message);
        screen.draw(&lines, ids, p)?;
        let page = rows.saturating_sub(2).max(1) as isize;
        match event::read()? {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                message = "";
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                let sure = std::mem::take(&mut quitting);
                match (pending.take(), k.code) {
                    (_, KeyCode::Char('c')) if ctrl => break false,
                    (_, KeyCode::Char('d')) if ctrl => v.scroll(v.focus, page / 2),
                    (_, KeyCode::Char('u')) if ctrl => v.scroll(v.focus, -page / 2),
                    (Some(b), KeyCode::Char('c')) => {
                        if !v.select(b == ']', false) {
                            message = " no more changes";
                        }
                    }
                    (_, KeyCode::Char(b @ (']' | '['))) => pending = Some(b),
                    (_, KeyCode::Char(c @ ('n' | 'N'))) => {
                        if !v.select(c == 'n', true) {
                            message = " no more conflicts this way";
                        }
                    }
                    (_, KeyCode::Char('>')) => v.take(0),
                    (_, KeyCode::Char('<')) => v.take(1),
                    (_, KeyCode::Char('b')) => v.choose(Choice::Sides(vec![0, 1])),
                    (_, KeyCode::Char('x')) => v.choose(Choice::Base),
                    (_, KeyCode::Char('u')) => v.choose(Choice::Start),
                    (_, KeyCode::Char('w')) => break true,
                    (_, KeyCode::Char('q') | KeyCode::Esc) => {
                        if sure || v.choices.iter().all(|c| *c == Choice::Start) {
                            break false;
                        }
                        quitting = true;
                        message = " not saved: w saves, q again quits without saving";
                    }
                    (_, KeyCode::Char('j') | KeyCode::Down) => v.scroll(v.focus, 1),
                    (_, KeyCode::Char('k') | KeyCode::Up) => v.scroll(v.focus, -1),
                    (_, KeyCode::Char(' ') | KeyCode::PageDown) => v.scroll(v.focus, page),
                    (_, KeyCode::PageUp) => v.scroll(v.focus, -page),
                    (_, KeyCode::Char('g') | KeyCode::Home) => v.top = [0; 3],
                    (_, KeyCode::Char('G') | KeyCode::End) => v.top = [0, 1, 2].map(|i| v.spans[i].len().saturating_sub(rows)),
                    (_, KeyCode::Char('l') | KeyCode::Right) => v.skip += 4,
                    (_, KeyCode::Char('h') | KeyCode::Left) => v.skip = v.skip.saturating_sub(4),
                    (_, KeyCode::Tab) => v.focus = (v.focus + 1) % 3,
                    _ => {}
                }
            }
            Event::Mouse(m) => {
                let pane = (3 * m.column as usize / p.width.max(1)).min(2);
                match m.kind {
                    MouseEventKind::ScrollDown => v.scroll(pane, 3),
                    MouseEventKind::ScrollUp => v.scroll(pane, -3),
                    MouseEventKind::Down(MouseButton::Left) if (1..=rows).contains(&(m.row as usize)) => v.click(p, m.column as usize, m.row as usize - 1),
                    _ => {}
                }
            }
            _ => {}
        }
    };
    screen.forget(&[], p)?;
    Ok(saved.then(|| v.merged()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "a\nb\nc\nd\ne\nf\ng\n";

    fn with<T>(local: &str, remote: &str, f: impl FnOnce(&mut View) -> T) -> T {
        let cfg = Config::default();
        let hl = Highlighter::new(&cfg).unwrap();
        f(&mut View::new("x.txt", [BASE, local, remote], &cfg, &hl))
    }

    /// Local adds a line after a; both change d.
    const LOCAL_TEXT: &str = "a\nnew\nb\nc\nD1\ne\nf\ng\n";
    const REMOTE_TEXT: &str = "a\nb\nc\nD2\ne\nf\ng\n";

    #[test]
    fn starts_at_the_conflict_with_the_rest_merged() {
        with(LOCAL_TEXT, REMOTE_TEXT, |v| {
            assert_eq!((v.selected, v.conflicts(), v.rows.len()), (1, 1, 2));
            assert_eq!(v.result.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "new", "b", "c", "d", "e", "f", "g"]);
            // taken from local: new against remote, no ribbon to local; the conflict is red
            assert_eq!((v.result[1].kind, v.result[4].kind), (Kind::Add, Kind::Delete));
            assert_eq!(v.pairs[0].ribbons.iter().map(|r| r.kind).collect::<Vec<_>>(), [Kind::Delete]);
            assert_eq!(v.pairs[1].ribbons.iter().map(|r| r.kind).collect::<Vec<_>>(), [Kind::Add, Kind::Delete]);
            assert_eq!(v.merged().text, crate::merge::merge3(BASE, LOCAL_TEXT, REMOTE_TEXT).text);
        });
    }

    #[test]
    fn sides_are_taken_in_order_and_put_back() {
        with(LOCAL_TEXT, REMOTE_TEXT, |v| {
            let result = |v: &View| (v.merged().text.replace("a\nnew\nb\nc\n", "").replace("e\nf\ng\n", ""), v.conflicts());
            v.take(1);
            assert_eq!(result(v), ("D2\n".into(), 0));
            v.take(0);
            assert_eq!(result(v), ("D2\nD1\n".into(), 0));
            v.take(1);
            assert_eq!(result(v), ("D1\n".into(), 0));
            v.take(0);
            assert_eq!(v.conflicts(), 1);
            v.choose(Choice::Base);
            assert_eq!(result(v), ("d\n".into(), 0));
        });
    }

    #[test]
    fn arrows_stand_where_a_side_can_still_be_taken() {
        with(LOCAL_TEXT, REMOTE_TEXT, |v| {
            assert_eq!((v.arrow(0, 4), v.arrow(1, 3), v.arrow(0, 1)), (Some(1), Some(1), None));
            v.take(0);
            assert_eq!((v.arrow(0, 4), v.arrow(1, 3)), (None, Some(1)));
        });
    }

    #[test]
    fn taking_both_is_green_and_leaves_no_arrows() {
        with(LOCAL_TEXT, REMOTE_TEXT, |v| {
            v.choose(Choice::Sides(vec![0, 1]));
            assert!(v.result.iter().all(|c| c.kind != Kind::Delete));
            assert_eq!((v.arrow(0, 4), v.arrow(1, 3)), (None, None));
        });
    }

    #[test]
    fn panes_scroll_together() {
        with(LOCAL_TEXT, REMOTE_TEXT, |v| {
            v.top = [0; 3];
            v.scroll(REMOTE, 4);
            assert_eq!(v.top, [5, 5, 4]);
            v.scroll(RESULT, -5);
            assert_eq!(v.top, [0, 0, 0]);
        });
    }

    #[test]
    fn missing_final_newlines_do_not_join_lines() {
        with("a\nb\nc\nd\ne\nf\nL", "a\nb\nc\nd\ne\nf\nR", |v| {
            v.choose(Choice::Sides(vec![0, 1]));
            assert!(v.merged().text.ends_with("f\nL\nR"));
        });
    }
}
