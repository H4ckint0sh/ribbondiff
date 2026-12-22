use crossterm::style::{Color, Stylize};

#[derive(Clone)]
pub struct Theme {
    pub plain: Color,
    pub add: Color,
    pub delete: Color,
    pub change: Color,
    pub connector: Color,
    pub linenum: Color,
    pub header: Color,
    pub staged: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            plain: Color::Reset,
            add: Color::Green,
            delete: Color::Red,
            change: Color::Yellow,
            connector: Color::DarkGrey,
            linenum: Color::DarkGrey,
            header: Color::Cyan,
            staged: Color::Magenta,
        }
    }
}

pub fn paint(s: &str, c: Color) -> String {
    format!("{}", s.with(c))
}
