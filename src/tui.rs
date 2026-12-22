//! Interactive views: a side-by-side diff of whole files, and the changed files of a
//! repository. Each side scrolls through its own document and the ribbons follow.
use crate::config::Config;
use crate::git::{ChangedFile, Repo};
use crate::render::hunk::{printable, Hunk};
use crate::render::ribbon::Ribbon;
use crate::render::row::{fit, Painter, Style};
use crate::theme::{Highlighter, Span};
use anyhow::Result;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use crossterm::{cursor, execute, terminal};
use std::io::{stdout, Write};

/// Lines of context kept above a change that is jumped to.
pub const JUMP_CONTEXT: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Left,
    Right,
}

struct View {
    names: (String, String),
    hunk: Hunk,
    left: Vec<Vec<Span>>,
    right: Vec<Vec<Span>>,
    /// First visible line of the left and right side.
    top: (usize, usize),
    skip: usize,
    focus: Side,
    lock: bool,
}

/// Why a diff was closed.
enum Exit {
    Close,
    Quit,
    File(isize),
}

impl View {
    fn new(names: (&str, &str), old: &[u8], new: &[u8], cfg: &Config, hl: &Highlighter) -> View {
        let text = |b: &[u8]| {
            if b.contains(&0) { format!("binary file, {} bytes\n", b.len()) } else { String::from_utf8_lossy(b).into_owned() }
        };
        let hunk = Hunk::from_files(&text(old), &text(new), cfg.ignore_whitespace, cfg.word_diff);
        let mut v = View {
            names: (names.0.into(), names.1.into()),
            left: hl.lines(names.0, hunk.left.iter().map(|c| c.text.as_str())),
            right: hl.lines(names.1, hunk.right.iter().map(|c| c.text.as_str())),
            hunk,
            top: (0, 0),
            skip: 0,
            focus: Side::Right,
            lock: cfg.scroll_lock,
        };
        v.jump(true, true);
        v
    }

    fn scroll(&mut self, side: Side, by: isize) {
        let last = (self.hunk.left.len().max(1) - 1, self.hunk.right.len().max(1) - 1);
        let (lead, follow, max, follow_max) = match side {
            Side::Left => (self.top.0, self.top.1, last.0, last.1),
            Side::Right => (self.top.1, self.top.0, last.1, last.0),
        };
        let to = lead.saturating_add_signed(by).min(max);
        // keep the offset between the sides, as a jump or an unlocked scroll left it
        let facing = if side == Side::Left { &self.hunk.facing.0 } else { &self.hunk.facing.1 };
        let at = |row: usize| facing.get(row).map_or(0, |r| *r as isize);
        let moved = at(to) - at(lead);
        let follow = if self.lock { follow.saturating_add_signed(moved).min(follow_max) } else { follow };
        self.top = if side == Side::Left { (to, follow) } else { (follow, to) };
    }

    /// Put the next or previous change at the same height on both sides.
    fn jump(&mut self, forward: bool, first: bool) -> bool {
        let place = |(l, r): (usize, usize)| {
            let up = JUMP_CONTEXT.min(l).min(r);
            (l - up, r - up)
        };
        let mut all = self.hunk.changes.iter().copied().map(place);
        let now = self.top.0 + self.top.1;
        let found = if first {
            all.next()
        } else if forward {
            all.find(|t| t.0 + t.1 > now)
        } else {
            all.rev().find(|t| t.0 + t.1 < now)
        };
        self.top = found.unwrap_or(self.top);
        found.is_some()
    }
}

/// The terminal in full-screen mode; restored when dropped, also on errors and panics.
pub struct Screen {
    images: Vec<u32>,
}

impl Screen {
    pub fn enter() -> Result<Screen> {
        terminal::enable_raw_mode()?;
        let screen = Screen { images: Vec::new() };
        execute!(stdout(), terminal::EnterAlternateScreen, EnableMouseCapture, cursor::Hide)?;
        Ok(screen)
    }

    /// Show `lines`, then drop the images only the previous frame used.
    pub fn draw(&mut self, lines: &[String], images: Vec<u32>, p: &mut Painter) -> Result<()> {
        // synchronized update: the terminal shows the frame at once
        let mut out = String::from("\x1b[?2026h\x1b[H");
        out.push_str(&lines.join("\x1b[K\r\n"));
        out.push_str("\x1b[K\x1b[J\x1b[?2026l");
        stdout().write_all(out.as_bytes())?;
        stdout().flush()?;
        self.forget(&images, p)?;
        self.images = images;
        Ok(())
    }

    pub fn forget(&mut self, keep: &[u32], p: &mut Painter) -> Result<()> {
        for id in self.images.drain(..).filter(|id| !keep.contains(id)) {
            if let Some(k) = &mut p.kitty {
                k.delete(id)?;
            }
        }
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(stdout(), cursor::Show, DisableMouseCapture, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

fn frame(v: &View, p: &mut Painter, rows: usize, message: &str) -> (Vec<String>, Vec<u32>) {
    let (added, removed) = v.hunk.stats();
    let mut lines = vec![p.title(&v.names.0, &v.names.1, (added, removed))];
    let visible: Vec<Ribbon> = v.hunk.ribbons.iter().map(|r| r.shifted(v.top.0 as f64, v.top.1 as f64)).filter(|r| r.visible(rows)).collect();
    let (conn, ids) = p.connectors(&visible, rows);
    for (y, conn) in conn.iter().enumerate() {
        let (l, r) = (v.top.0 + y, v.top.1 + y);
        let l = v.hunk.left.get(l).map(|c| (c, v.left[l].as_slice()));
        let r = v.hunk.right.get(r).map(|c| (c, v.right[r].as_slice()));
        lines.push(p.side_by_side(l, r, conn, v.skip));
    }
    let help = " ]c [c change   ]f [f file   j k scroll   h l sideways   tab side   s lock   q close";
    let state = format!("{}{}  {}:{} ", if v.lock { "locked  " } else { "" }, if v.focus == Side::Left { "left" } else { "right" }, v.top.0 + 1, v.top.1 + 1);
    let text = if message.is_empty() { help } else { message };
    let room = p.width.saturating_sub(state.len());
    let style = Style { fg: Some(p.palette.line_number), bg: Some(p.palette.header_bg), ..Style::default() };
    lines.push(p.fitted(&(fit(text, room) + &state), p.width, style));
    (lines, ids)
}

fn show(v: &mut View, cfg: &Config, p: &mut Painter, screen: &mut Screen) -> Result<Exit> {
    p.digits = [0; 2];
    if cfg.line_numbers {
        p.fit_numbers(std::iter::once(&v.hunk));
    }
    let mut pending = None;
    let mut message = "";
    loop {
        let (w, h) = terminal::size()?;
        p.width = w as usize;
        // scrolling keeps the sides level, so a ribbon climbs only by its own change in height
        p.fit_ribbons(v.hunk.ribbons.iter().map(|r| ((r.lb - r.lt) - (r.rb - r.rt)).abs()));
        let rows = (h as usize).saturating_sub(2);
        let (lines, ids) = frame(v, p, rows, message);
        screen.draw(&lines, ids, p)?;
        message = "";
        // take everything that is waiting before drawing again, so fast scrolling keeps up
        loop {
            let page = rows.saturating_sub(2).max(1) as isize;
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                    match (pending.take(), k.code) {
                        (_, KeyCode::Char('c')) if ctrl => return Ok(Exit::Quit),
                        (Some(b), KeyCode::Char('c')) => {
                            if !v.jump(b == ']', false) {
                                message = if b == ']' { " no more changes below" } else { " no more changes above" };
                            }
                        }
                        (Some(b), KeyCode::Char('f')) => return Ok(Exit::File(if b == ']' { 1 } else { -1 })),
                        (_, KeyCode::Char(b @ (']' | '['))) => pending = Some(b),
                        (_, KeyCode::Char('d')) if ctrl => v.scroll(v.focus, page / 2),
                        (_, KeyCode::Char('u')) if ctrl => v.scroll(v.focus, -page / 2),
                        (_, KeyCode::Char('q') | KeyCode::Esc) => return Ok(Exit::Close),
                        (_, KeyCode::Char('j') | KeyCode::Down) => v.scroll(v.focus, 1),
                        (_, KeyCode::Char('k') | KeyCode::Up) => v.scroll(v.focus, -1),
                        (_, KeyCode::Char(' ') | KeyCode::PageDown) => v.scroll(v.focus, page),
                        (_, KeyCode::PageUp) => v.scroll(v.focus, -page),
                        (_, KeyCode::Char('g') | KeyCode::Home) => v.top = (0, 0),
                        (_, KeyCode::Char('G') | KeyCode::End) => {
                            v.top = (v.hunk.left.len().saturating_sub(rows), v.hunk.right.len().saturating_sub(rows));
                        }
                        (_, KeyCode::Char('l') | KeyCode::Right) => v.skip += 4,
                        (_, KeyCode::Char('h') | KeyCode::Left) => v.skip = v.skip.saturating_sub(4),
                        (_, KeyCode::Tab) => v.focus = if v.focus == Side::Left { Side::Right } else { Side::Left },
                        (_, KeyCode::Char('s')) => v.lock = !v.lock,
                        _ => {}
                    }
                }
                Event::Mouse(m) => {
                    let side = if (m.column as usize) < p.width / 2 { Side::Left } else { Side::Right };
                    match m.kind {
                        MouseEventKind::ScrollDown => v.scroll(side, 3),
                        MouseEventKind::ScrollUp => v.scroll(side, -3),
                        _ => {}
                    }
                }
                _ => {}
            }
            if !event::poll(std::time::Duration::ZERO)? {
                break;
            }
        }
    }
}

/// Compare two files.
pub fn diff(names: (&str, &str), old: &[u8], new: &[u8], cfg: &Config, hl: &Highlighter, p: &mut Painter) -> Result<()> {
    let mut screen = Screen::enter()?;
    let mut view = View::new(names, old, new, cfg, hl);
    while let Exit::File(_) = show(&mut view, cfg, p, &mut screen)? {}
    screen.forget(&[], p)
}

/// List the changed files and open their diffs.
pub fn browse(repo: &Repo, files: &[ChangedFile], cfg: &Config, hl: &Highlighter, p: &mut Painter) -> Result<()> {
    let mut screen = Screen::enter()?;
    let mut sel = 0usize;
    loop {
        let (w, h) = terminal::size()?;
        p.width = w as usize;
        let rows = (h as usize).saturating_sub(2).max(1);
        let pal = p.palette.clone();
        let bar = Style { fg: Some(pal.header), bg: Some(pal.header_bg), bold: true, ..Style::default() };
        let mut lines = vec![p.fitted(&format!(" {} changed files", files.len()), p.width, bar)];
        let first = (sel + 1).saturating_sub(rows);
        for (i, f) in files.iter().enumerate().skip(first).take(rows) {
            let name = if f.old_path == f.path { f.path.clone() } else { format!("{} → {}", f.old_path, f.path) };
            let style = Style { fg: Some(pal.fg), bg: (i == sel).then_some(pal.change), ..Style::default() };
            lines.push(p.fitted(&format!(" {} {}", f.status, printable(&name)), p.width, style));
        }
        lines.resize(rows + 1, String::new());
        let style = Style { fg: Some(pal.line_number), bg: Some(pal.header_bg), ..Style::default() };
        lines.push(p.fitted(" enter open   j k move   q quit", p.width, style));
        screen.draw(&lines, Vec::new(), p)?;
        let Event::Key(k) = event::read()? else { continue };
        match k.code {
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => return Ok(()),
            KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
            KeyCode::Char('j') | KeyCode::Down => sel = (sel + 1).min(files.len() - 1),
            KeyCode::Char('k') | KeyCode::Up => sel = sel.saturating_sub(1),
            KeyCode::Enter => loop {
                let f = &files[sel];
                let (old, new) = repo.versions(f);
                let mut view = View::new((&f.old_path, &f.path), &old, &new, cfg, hl);
                match show(&mut view, cfg, p, &mut screen)? {
                    Exit::File(by) => sel = sel.saturating_add_signed(by).min(files.len() - 1),
                    Exit::Close => break,
                    Exit::Quit => return screen.forget(&[], p),
                }
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(old: &str, new: &str) -> View {
        let cfg = Config::default();
        View::new(("a", "a"), old.as_bytes(), new.as_bytes(), &cfg, &Highlighter::new(&cfg).unwrap())
    }

    /// Lines 1-40, with 5 new lines after line 10 on the right.
    fn inserted() -> View {
        let old: String = (1..=40).map(|i| format!("line {i}\n")).collect();
        let new = old.replace("line 10\n", "line 10\nnew a\nnew b\nnew c\nnew d\nnew e\n");
        view(&old, &new)
    }

    #[test]
    fn opens_at_the_first_change_with_both_sides_level() {
        assert_eq!(inserted().top, (7, 7));
    }

    #[test]
    fn locked_scroll_holds_the_other_side_through_an_insertion() {
        let mut v = inserted();
        v.top = (0, 0);
        v.scroll(Side::Right, 10);
        assert_eq!(v.top, (9, 10));
        v.scroll(Side::Right, 4);
        assert_eq!(v.top, (9, 14));
        v.scroll(Side::Right, 3);
        assert_eq!(v.top, (12, 17));
        v.scroll(Side::Right, -17);
        assert_eq!(v.top, (0, 0));
        v.lock = false;
        v.scroll(Side::Left, 5);
        assert_eq!(v.top, (5, 0));
    }

    #[test]
    fn jumps_stop_at_the_last_change() {
        let old: String = (1..=60).map(|i| format!("line {i}\n")).collect();
        let mut v = view(&old, &old.replace("line 20\n", "").replace("line 50\n", "fifty\n"));
        assert_eq!(v.top, (16, 16));
        assert!(v.jump(true, false));
        assert_eq!(v.top, (46, 45));
        assert!(!v.jump(true, false));
        assert!(v.jump(false, false));
        assert_eq!(v.top, (16, 16));
    }
}
