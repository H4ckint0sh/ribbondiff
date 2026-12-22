pub mod diff;
pub mod merge;
pub mod render;
pub mod theme;
pub mod git;

pub use diff::{diff_blocks, Block, ChangeKind, Line};
