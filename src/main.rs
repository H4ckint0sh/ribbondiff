use clap::{Parser, Subcommand};
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute, terminal, cursor,
};
use std::io::{self, Write};
use ribbon::render::View;

#[derive(Parser)]
#[command(name = "ribbon")]
#[command(about = "Side-by-side terminal diff viewer with a connector gutter")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Open a side-by-side TUI diff of two files
    Diff {
        left: String,
        right: String,
        #[arg(long)] ignore_ws: bool,
    },
    /// Print a side-by-side diff to stdout (pager mode, no TUI)
    Pager {
        left: String,
        right: String,
        #[arg(long)] width: Option<usize>,
        #[arg(long)] height: Option<usize>,
        #[arg(long)] ignore_ws: bool,
    },
    /// 3-way merge; writes output file, exits non-zero if unresolved
    Merge {
        base: String,
        left: String,
        right: String,
        output: String,
    },
    /// Browse changed files in the current git repo (lazygit-style panel)
    Git {
        #[arg(long)] staged: bool,
    },
}

fn read_file(p: &str) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(p)?)
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Diff { left, right, ignore_ws } => run_tui(&left, &right, ignore_ws),
        Cmd::Pager { left, right, width, height, ignore_ws } => {
            let l = read_file(&left)?;
            let r = read_file(&right)?;
            let v = View::load(&l, &r, ignore_ws, &left, &right);
            let w = width.unwrap_or(120);
            let h = height.unwrap_or(40);
            for row in v.render_rows(w, h) { println!("{}", row); }
            Ok(())
        }
        Cmd::Merge { base, left, right, output } => {
            let b = read_file(&base)?;
            let l = read_file(&left)?;
            let r = read_file(&right)?;
            let merged = ribbon::merge::merge3(&b, &l, &r);
            if merged.contains("<<<<<<< LOCAL") {
                std::fs::write(&output, &merged)?;
                eprintln!("conflicts remain; wrote {}", output);
                std::process::exit(1);
            }
            std::fs::write(&output, &merged)?;
            Ok(())
        }
        Cmd::Git { staged } => run_git_panel(staged),
    }
}

fn run_tui(left_path: &str, right_path: &str, ignore_ws: bool) -> anyhow::Result<()> {
    let l = read_file(left_path)?;
    let r = read_file(right_path)?;
    let mut view = View::load(&l, &r, ignore_ws, left_path, right_path);

    terminal::enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, terminal::EnterAlternateScreen, cursor::Hide)?;
    let res = tui_loop(&mut stdout, &mut view, || Ok(()));
    execute!(stdout, terminal::LeaveAlternateScreen, cursor::Show)?;
    terminal::disable_raw_mode()?;
    res
}

fn tui_loop(
    stdout: &mut io::Stdout,
    view: &mut View,
    mut on_quit: impl FnMut() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    loop {
        let (w, h) = terminal::size()?;
        let w = w as usize;
        let h = h as usize;
        let body_h = h.saturating_sub(2);
        let rows = view.render_rows(w, body_h);

        execute!(stdout, cursor::MoveTo(0, 0))?;
        // header
        write!(stdout, "{}\r\n", view.header(w))?;
        for row in &rows {
            write!(stdout, "{}\r\n", row)?;
        }
        let status = format!(
            " q quit  ]c next  [c prev  j/k scroll  g/G top/bot  | line {}/{} ",
            view.scroll + 1,
            view.left.len().max(view.right.len())
        );
        execute!(stdout, terminal::Clear(terminal::ClearType::CurrentLine))?;
        write!(stdout, "{}", status)?;
        stdout.flush()?;

        match event::read()? {
            Event::Key(k) => {
                if k.modifiers.contains(KeyModifiers::CONTROL)
                    && k.code == KeyCode::Char('c') { break; }
                match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => { on_quit()?; break; }
                    KeyCode::Char(']') => view.next_hunk(),
                    KeyCode::Char('[') => view.prev_hunk(),
                    KeyCode::Char('j') | KeyCode::Down => view.scroll_down(1),
                    KeyCode::Char('k') | KeyCode::Up => view.scroll_up(1),
                    KeyCode::PageDown | KeyCode::Char(' ') => view.scroll_down(body_h),
                    KeyCode::PageUp => view.scroll_up(body_h),
                    KeyCode::Char('g') | KeyCode::Home => view.goto_top(),
                    KeyCode::Char('G') | KeyCode::End => view.goto_bottom(),
                    _ => {}
                }
            }
            Event::Resize(_, _) => {}
            _ => {}
        }
    }
    Ok(())
}

fn run_git_panel(staged: bool) -> anyhow::Result<()> {
    let files = ribbon::git::changed_files(staged)?;
    if files.is_empty() {
        println!("no changes");
        return Ok(());
    }

    terminal::enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, terminal::EnterAlternateScreen, cursor::Hide)?;

    let mut sel = 0usize;
    let res: anyhow::Result<Option<usize>> = (|| {
        loop {
            let (_, h) = terminal::size()?;
            let visible = (h as usize).saturating_sub(2);
            execute!(stdout, cursor::MoveTo(0, 0))?;
            write!(stdout, " {} changed file(s) — Enter open, q quit\r\n",
                   files.len())?;
            for (i, f) in files.iter().enumerate().take(visible) {
                let marker = if i == sel { "> " } else { "  " };
                execute!(stdout, terminal::Clear(terminal::ClearType::CurrentLine))?;
                write!(stdout, "{}{} {}\r\n", marker, f.status, f.path)?;
            }
            stdout.flush()?;

            match event::read()? {
                Event::Key(k) => match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(None),
                    KeyCode::Char('j') | KeyCode::Down => {
                        if sel + 1 < files.len() { sel += 1; }
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        if sel > 0 { sel -= 1; }
                    }
                    KeyCode::Enter => return Ok(Some(sel)),
                    _ => {}
                },
                _ => {}
            }
        }
    })();

    execute!(stdout, terminal::LeaveAlternateScreen, cursor::Show)?;
    terminal::disable_raw_mode()?;

    if let Some(idx) = res? {
        let f = &files[idx];
        let (old, new) = if staged {
            ribbon::git::staged_diff_pair(&f.path)?
        } else {
            ribbon::git::file_diff_pair(&f.path)?
        };
        let tmp_old = format!("/tmp/ribbon_old_{}", std::process::id());
        let tmp_new = format!("/tmp/ribbon_new_{}", std::process::id());
        std::fs::write(&tmp_old, &old)?;
        std::fs::write(&tmp_new, &new)?;
        run_tui(&tmp_old, &tmp_new, false)?;
        let _ = std::fs::remove_file(&tmp_old);
        let _ = std::fs::remove_file(&tmp_new);
    }
    Ok(())
}
