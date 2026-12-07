//! Incremental fuzzy search over live sessions: the search bar's input state and the matcher.

mod input;
mod matching;

pub use input::QueryInput;
pub use matching::{
    Field, FieldMatch, HighlightSpan, Searcher, SessionMatch, SubagentMatch, display_cwd,
    highlight_spans,
};
