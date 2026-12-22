//! Syntax highlighting and the diff colours derived from the same theme, following
//! diffbandit.nvim's `highlights.lua`.
use crate::config::{Config, Rgb};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::Path;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color, FontStyle, Highlighter as Styler, Theme, ThemeSet};
use syntect::parsing::{Scope, SyntaxReference, SyntaxSet};

/// What happened to a line, or what a ribbon joins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Context,
    Add,
    Delete,
    Change,
    /// The merge conflict to solve now.
    Conflict,
}

#[derive(Debug, Clone)]
pub struct Palette {
    pub fg: Rgb,
    pub line_number: Rgb,
    pub separator: Rgb,
    pub header: Rgb,
    pub header_bg: Rgb,
    /// Behind the conflict to solve now.
    selection: Rgb,
    pub add: Rgb,
    pub delete: Rgb,
    pub change: Rgb,
    pub change_emphasis: Rgb,
}

impl Palette {
    /// Band colour of a changed line or ribbon; None = the terminal's own background.
    pub fn band(&self, kind: Kind) -> Option<Rgb> {
        match kind {
            Kind::Context => None,
            Kind::Add => Some(self.add),
            Kind::Delete => Some(self.delete),
            Kind::Change => Some(self.change),
            Kind::Conflict => Some(self.selection),
        }
    }

    /// Behind the words of `kind` that differ.
    pub fn emphasis(&self, kind: Kind) -> Rgb {
        match kind {
            Kind::Conflict => self.conflict(0.6),
            Kind::Delete => self.conflict(0.35),
            _ => self.change_emphasis,
        }
    }

    /// A syntax colour made readable on a strong background.
    pub fn on_strong(&self, c: Rgb) -> Rgb {
        blend(c, self.fg, 0.6)
    }

    /// The red of deleted lines, made stronger by `t`.
    fn conflict(&self, t: f64) -> Rgb {
        let strong = if luminance(self.delete) < 0.5 { Rgb(0xb8, 0x3a, 0x4a) } else { Rgb(0xff, 0x80, 0x88) };
        blend(self.delete, strong, t)
    }

    fn new(theme: &Theme, cfg: &Config) -> Palette {
        let rgb = |c: Color| Rgb(c.r, c.g, c.b);
        let o = &cfg.colors;
        let s = &theme.settings;
        let bg = o.background.or(s.background.map(rgb)).unwrap_or(Rgb(0x1e, 0x1e, 0x1e));
        let dark = luminance(bg) < 0.5;
        let fg = o.foreground.or(s.foreground.map(rgb)).unwrap_or(if dark { Rgb(255, 255, 255) } else { Rgb(0, 0, 0) });
        let nord = theme.name.as_deref() == Some("Nord");
        let styler = Styler::new(theme);
        let scope = |name: &str| {
            let c = rgb(styler.style_for_stack(&[Scope::new(name).expect("valid scope")]).foreground);
            (s.foreground.map(rgb) != Some(c)).then_some(c)
        };
        let distinct = scope("markup.inserted") != scope("markup.deleted");
        // diffbandit: the theme's diff colour blended into the background, unless that is
        // too close to the background to see; then a fixed colour.
        let band = |name: &str, fallback: Rgb| {
            scope(name).filter(|_| distinct).map(|c| blend(bg, c, 0.3)).filter(|c| delta(*c, bg) >= 0.08).unwrap_or(fallback)
        };
        let pick = |on_nord: Rgb, name: &str, on_dark: Rgb, on_light: Rgb| {
            if nord { on_nord } else { band(name, if dark { on_dark } else { on_light }) }
        };
        let add = o.add.unwrap_or_else(|| pick(Rgb(0x3b, 0x54, 0x40), "markup.inserted", Rgb(0x12, 0x3d, 0x2b), Rgb(0xdd, 0xf4, 0xe6)));
        let delete = o.delete.unwrap_or_else(|| pick(Rgb(0x5a, 0x3a, 0x42), "markup.deleted", Rgb(0x4a, 0x24, 0x26), Rgb(0xf8, 0xd7, 0xda)));
        // Themes colour "changed" yellow or orange; IntelliJ and diffbandit show it blue.
        let blue = if nord {
            Rgb(0x34, 0x46, 0x5e)
        } else if dark {
            Rgb(0x25, 0x33, 0x44)
        } else {
            Rgb(0xdd, 0xeb, 0xff)
        };
        let change = o.change.unwrap_or(blue);
        let line_number = o
            .line_number
            .or(nord.then_some(Rgb(0x4c, 0x56, 0x6a)))
            // some themes give numbers the text colour, which is too loud next to the code
            .or(s.gutter_foreground.map(rgb).filter(|c| *c != fg && delta(*c, bg) >= 0.08))
            .unwrap_or(blend(bg, fg, 0.35));
        Palette {
            fg,
            line_number,
            separator: o.separator.unwrap_or(blend(bg, line_number, 0.3)),
            header: o.header.or(scope("entity.name.function")).unwrap_or(fg),
            header_bg: blend(bg, fg, 0.08),
            selection: if nord { Rgb(0x43, 0x4c, 0x5e) } else { blend(bg, fg, 0.2) },
            add,
            delete,
            change,
            change_emphasis: o.change_emphasis.unwrap_or(if nord && o.change.is_none() {
                Rgb(0x4a, 0x65, 0x88)
            } else {
                blend(change, if dark { fg } else { Rgb(0, 0, 0) }, 0.16)
            }),
        }
    }
}

fn blend(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round() as u8;
    Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

fn luminance(c: Rgb) -> f64 {
    (0.2126 * c.0 as f64 + 0.7152 * c.1 as f64 + 0.0722 * c.2 as f64) / 255.0
}

fn delta(a: Rgb, b: Rgb) -> f64 {
    let sq = |a: u8, b: u8| ((a as f64 - b as f64) / 255.0).powi(2);
    ((sq(a.0, b.0) + sq(a.1, b.1) + sq(a.2, b.2)) / 3.0).sqrt()
}

/// A run of characters in one colour and font style.
#[derive(Clone, Debug)]
pub struct Span {
    pub fg: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub text: String,
}

pub struct Highlighter {
    syntaxes: SyntaxSet,
    theme: Theme,
    /// extension -> language name, from `[languages]`
    extensions: BTreeMap<String, String>,
    pub palette: Palette,
}

/// Lines longer than this are shown without syntax colours (minified files).
const MAX_HIGHLIGHT: usize = 5000;

impl Highlighter {
    pub fn new(cfg: &Config) -> Result<Highlighter> {
        let mut themes = themes(cfg.themes_dir.as_deref())?;
        let key = themes.keys().find(|k| k.eq_ignore_ascii_case(&cfg.theme)).cloned();
        let Some(key) = key else {
            bail!("unknown theme {:?}; `ribbondiff --list-themes` shows the available ones", cfg.theme)
        };
        let mut theme = themes.remove(&key).expect("key comes from the map");
        theme.name = Some(key);
        let extensions = cfg.languages.iter().flat_map(|(l, v)| v.extensions.iter().map(|e| (e.clone(), l.clone()))).collect();
        Ok(Highlighter { syntaxes: two_face::syntax::extra_newlines(), palette: Palette::new(&theme, cfg), theme, extensions })
    }

    fn syntax(&self, path: &str) -> &SyntaxReference {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ext = name.rsplit('.').next().unwrap_or(name);
        self.extensions
            .get(ext)
            .and_then(|l| self.syntaxes.find_syntax_by_token(l))
            .or_else(|| self.syntaxes.find_syntax_by_extension(name))
            .or_else(|| self.syntaxes.find_syntax_by_extension(ext))
            .unwrap_or_else(|| self.syntaxes.find_syntax_plain_text())
    }

    /// Highlight consecutive lines of one file, so multi-line strings and comments carry over.
    pub fn lines<'a>(&self, path: &str, lines: impl Iterator<Item = &'a str>) -> Vec<Vec<Span>> {
        let mut h = HighlightLines::new(self.syntax(path), &self.theme);
        lines
            .map(|line| {
                let plain = || vec![Span { fg: self.palette.fg, bold: false, italic: false, text: line.to_string() }];
                if line.len() > MAX_HIGHLIGHT {
                    return plain();
                }
                let nl = format!("{line}\n");
                let Ok(spans) = h.highlight_line(&nl, &self.syntaxes) else { return plain() };
                let span = |(st, t): (syntect::highlighting::Style, &str)| Span {
                    fg: Rgb(st.foreground.r, st.foreground.g, st.foreground.b),
                    bold: st.font_style.contains(FontStyle::BOLD),
                    italic: st.font_style.contains(FontStyle::ITALIC),
                    text: t.trim_end_matches('\n').to_string(),
                };
                spans.into_iter().map(span).collect()
            })
            .collect()
    }
}

/// bat's themes plus the .tmTheme files in `dir`, by name.
pub fn themes(dir: Option<&Path>) -> Result<BTreeMap<String, Theme>> {
    let mut all = ThemeSet::from(two_face::theme::extra());
    // These two mean "use the terminal's 16 colours", which needs an encoding we do not draw.
    for ansi in ["ansi", "base16", "base16-256"] {
        all.themes.remove(ansi);
    }
    all.themes.insert("Nord".into(), crate::nord::theme());
    if let Some(dir) = dir {
        all.add_from_folder(dir).with_context(|| format!("loading themes from {}", dir.display()))?;
    }
    Ok(all.themes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_gives_visible_distinct_bands() {
        for name in themes(None).unwrap().into_keys() {
            let p = Highlighter::new(&Config { theme: name.clone(), ..Config::default() }).unwrap().palette;
            assert!(delta(p.add, p.delete) > 0.03 && delta(p.add, p.change) > 0.03, "{name}: {p:?}");
            assert!(delta(p.change, p.change_emphasis) > 0.03, "{name}: {p:?}");
            assert!(delta(p.selection, p.delete) > 0.03 && delta(p.selection, p.emphasis(Kind::Conflict)) > 0.03, "{name}: {p:?}");
        }
    }

    #[test]
    fn multi_line_comments_keep_their_colour() {
        let h = Highlighter::new(&Config::default()).unwrap();
        let l = h.lines("a.ts", ["/* one", "let two", "*/ let x"].into_iter());
        assert_eq!(l[0][0].fg, l[1][0].fg);
        assert_ne!(l[2].last().unwrap().fg, l[1][0].fg);
    }
}
