use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

mod config;
mod diff;
mod git;
mod merge;
mod merge_tui;
mod nord;
mod patch;
mod render;
mod theme;
mod tui;

use config::{ColorMode, Config, Connector, DiffMode};
use render::{kitty, row::Painter};
use theme::Highlighter;

/// Diff viewer that joins both sides with ribbons, after diffbandit.nvim.
///
/// Without a command it reads a diff on stdin: `git diff | ribbondiff`.
#[derive(Parser)]
#[command(name = "ribbondiff", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
    #[command(flatten)]
    opts: Opts,
    /// Read the diff from a file instead of stdin
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Show the config file's path and contents
    #[arg(long)]
    config: bool,
    /// Write a config file with the default settings
    #[arg(long)]
    generate_config: bool,
    /// List the available themes
    #[arg(long)]
    list_themes: bool,
}

/// Each flag overrides the config file.
#[derive(Args)]
struct Opts {
    /// Syntax theme
    #[arg(long, global = true)]
    theme: Option<String>,
    #[arg(long, global = true, value_enum)]
    mode: Option<DiffMode>,
    /// Print directly instead of through less
    #[arg(long, global = true)]
    no_pager: bool,
    #[arg(long, global = true, value_name = "BOOL", num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    line_numbers: Option<bool>,
    /// Highlight changed words
    #[arg(long, global = true, value_name = "BOOL", num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    word_diff: Option<bool>,
    /// Title bar with file name and line counts
    #[arg(long, global = true, value_name = "BOOL", num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    file_header: Option<bool>,
    /// Show lines that differ only in whitespace as unchanged
    #[arg(long, global = true, alias = "ignore-ws")]
    ignore_whitespace: bool,
    /// Unchanged lines around changes when comparing files
    #[arg(long, global = true)]
    context: Option<usize>,
    /// Total width in columns, 0 = the terminal's
    #[arg(long, global = true, alias = "width")]
    max_width: Option<usize>,
    #[arg(long, global = true, value_enum)]
    color: Option<ColorMode>,
    /// How to draw ribbons
    #[arg(long, global = true, value_enum)]
    renderer: Option<Connector>,
    /// Same as --renderer=cells
    #[arg(long, global = true)]
    no_images: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Compare two files interactively
    Diff { left: PathBuf, right: PathBuf },
    /// Print the comparison of two files
    Pager { left: PathBuf, right: PathBuf },
    /// Browse the changed files of the current repository
    Git {
        /// Show what is staged instead of all changes
        #[arg(long)]
        staged: bool,
    },
    /// Three-way merge into OUTPUT, in three panes; exits with 1 when conflicts remain
    Merge {
        base: PathBuf,
        left: PathBuf,
        right: PathBuf,
        output: PathBuf,
        /// Merge without the view, leaving conflict markers
        #[arg(long)]
        auto: bool,
    },
}

impl Opts {
    fn apply(self, c: &mut Config) {
        fn set<T>(to: &mut T, from: Option<T>) {
            if let Some(v) = from {
                *to = v;
            }
        }
        set(&mut c.theme, self.theme);
        set(&mut c.mode, self.mode);
        set(&mut c.line_numbers, self.line_numbers);
        set(&mut c.word_diff, self.word_diff);
        set(&mut c.file_header, self.file_header);
        set(&mut c.context, self.context);
        set(&mut c.max_width, self.max_width);
        set(&mut c.color, self.color);
        set(&mut c.ribbon.renderer, self.renderer);
        c.no_pager |= self.no_pager;
        c.ignore_whitespace |= self.ignore_whitespace;
        if self.no_images {
            c.ribbon.renderer = Connector::Cells;
        }
    }
}

fn read(p: &PathBuf) -> Result<Vec<u8>> {
    std::fs::read(p).with_context(|| format!("reading {}", p.display()))
}

fn read_text(p: &PathBuf) -> Result<String> {
    String::from_utf8(read(p)?).with_context(|| format!("{} is not UTF-8 text", p.display()))
}

/// Total width: max_width, then $COLUMNS, then the terminal, else 160.
fn width(cfg: &Config) -> usize {
    if cfg.max_width > 0 {
        return cfg.max_width;
    }
    let columns = std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).filter(|c| *c > 0);
    columns.or_else(|| crossterm::terminal::size().ok().map(|s| s.0 as usize).filter(|w| *w > 0)).unwrap_or(160)
}

fn painter(cfg: &Config, hl: &Highlighter) -> Painter {
    let tty = std::io::stdout().is_terminal();
    let color = cfg.color == ColorMode::Always || (cfg.color == ColorMode::Auto && tty);
    let lazygit = if color { kitty::lazygit_tty() } else { None };
    // images only help where the text ends up on the screen, or when asked for
    let images = color && (tty || cfg.ribbon.renderer == Connector::Kitty) && cfg.mode == DiffMode::SideBySide;
    Painter {
        palette: hl.palette.clone(),
        color,
        lazygit: lazygit.is_some() || std::env::var_os("LG_CONFIG_FILE").is_some(),
        line_images: Vec::new(),
        kitty: if images { kitty::Kitty::detect(cfg, lazygit.as_deref()) } else { None },
        digits: [0; 2],
        width: width(cfg),
    }
}

/// Print `text`, through less when it goes to a terminal. A reader that stops early is fine.
fn print(text: &str, no_pager: bool) -> Result<()> {
    let ignore_closed = |r: std::io::Result<()>| match r {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        r => r,
    };
    if no_pager || !std::io::stdout().is_terminal() {
        return Ok(ignore_closed(std::io::stdout().write_all(text.as_bytes()))?);
    }
    let mut less = Command::new("less")
        .args(["-R", "-F", "-X", "-S"])
        // print the image placeholders instead of <U+10EEEE>
        .env("LESSUTFCHARDEF", "10EEEE:p")
        .stdin(Stdio::piped())
        .spawn()
        .context("running less (use --no-pager to do without)")?;
    let written = less.stdin.take().expect("piped").write_all(text.as_bytes());
    less.wait()?;
    Ok(ignore_closed(written)?)
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    if cli.generate_config {
        println!("wrote {}", Config::generate()?.display());
        return Ok(ExitCode::SUCCESS);
    }
    if cli.config {
        let path = Config::path();
        println!("{}", path.display());
        match std::fs::read_to_string(&path) {
            Ok(s) => print!("{s}"),
            Err(_) => println!("(no config file; `ribbondiff --generate-config` writes one)"),
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut cfg = Config::load()?;
    cli.opts.apply(&mut cfg);
    if cli.list_themes {
        for name in theme::themes(cfg.themes_dir.as_deref())?.keys() {
            println!("{name}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    let hl = Highlighter::new(&cfg)?;
    match cli.cmd {
        Some(Cmd::Diff { left, right }) => {
            // only side by side has two documents to scroll
            cfg.mode = DiffMode::SideBySide;
            let (a, b) = (read(&left)?, read(&right)?);
            tui::diff((&left.to_string_lossy(), &right.to_string_lossy()), &a, &b, &cfg, &hl, &mut painter(&cfg, &hl))?;
        }
        Some(Cmd::Git { staged }) => {
            cfg.mode = DiffMode::SideBySide;
            let repo = git::Repo::open(staged)?;
            let files = repo.changed_files()?;
            if files.is_empty() {
                println!("no changes");
            } else {
                tui::browse(&repo, &files, &cfg, &hl, &mut painter(&cfg, &hl))?;
            }
        }
        Some(Cmd::Pager { left, right }) => {
            let names = (left.to_string_lossy(), right.to_string_lossy());
            let (a, b) = (read_text(&left)?, read_text(&right)?);
            print(&patch::render_pair((&names.0, &names.1), &a, &b, &cfg, &hl, &mut painter(&cfg, &hl)), cfg.no_pager)?;
        }
        Some(Cmd::Merge { base, left, right, output, auto }) => {
            let (b, l, r) = (read_text(&base)?, read_text(&left)?, read_text(&right)?);
            let merged = if auto || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
                merge::merge3(&b, &l, &r)
            } else {
                let name = output.to_string_lossy();
                // git has left its conflict markers in the output, with the names of both sides
                let current = std::fs::read(&output).unwrap_or_default();
                let current = String::from_utf8_lossy(&current);
                let [local, remote] = merge::marker_labels(&current).map(|l| l.unwrap_or_default().to_string());
                let local = if local == "HEAD" { git::branch().unwrap_or(local) } else { local };
                match merge_tui::run(&name, [local, remote], [&b, &l, &r], &cfg, &hl, &mut painter(&cfg, &hl))? {
                    Some(m) => m,
                    None => {
                        eprintln!("merge not saved; {name} is unchanged");
                        return Ok(ExitCode::from(1));
                    }
                }
            };
            std::fs::write(&output, merged.text).with_context(|| format!("writing {}", output.display()))?;
            if merged.conflicts > 0 {
                eprintln!("{} conflicts left in {}", merged.conflicts, output.display());
                return Ok(ExitCode::from(1));
            }
        }
        None => {
            let mut input = Vec::new();
            match &cli.input {
                Some(p) => input = read(p)?,
                None if std::io::stdin().is_terminal() => {
                    anyhow::bail!("nothing on stdin: use `git diff | ribbondiff`, `ribbondiff git` or `ribbondiff --help`")
                }
                None => {
                    std::io::stdin().read_to_end(&mut input)?;
                }
            }
            let input = String::from_utf8_lossy(&input);
            if !input.trim().is_empty() {
                print(&patch::render(&input, &cfg, &hl, &mut painter(&cfg, &hl)), cfg.no_pager)?;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    run().unwrap_or_else(|e| {
        eprintln!("ribbondiff: {e:#}");
        ExitCode::from(2)
    })
}
