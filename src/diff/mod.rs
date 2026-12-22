mod engine;
mod myers;
mod word;

pub use engine::{diff_blocks, Block, ChangeKind, Line, is_unimportant};
pub use word::{emphasis, WordSpan};
