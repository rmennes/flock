//! Incremental fuzzy search over live sessions: the search bar's input state and the matcher.

mod haystack;
mod input;
mod matching;

pub(crate) use haystack::display_cwd;
pub(crate) use input::QueryInput;
pub(crate) use matching::{Field, Searcher, SessionMatch, SubagentMatch, highlight_spans};
