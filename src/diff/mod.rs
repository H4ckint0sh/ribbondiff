mod lines;
mod words;

pub use lines::compare_lines;
pub use words::{compare_and_split, diff, Range, SubBlock};
