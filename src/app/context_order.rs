use std::cmp::Ordering;

use super::App;
use crate::model::Session;

impl App {
    /// The visible sessions closest to compacting first; sessions with no known context come
    /// last, and equal percentages keep the table's order.
    pub fn sessions_by_compaction(&self) -> Vec<&Session> {
        let mut sessions: Vec<&Session> = self
            .visible_sessions()
            .map(|(session, _)| session)
            .collect();
        sessions.sort_by(|left, right| {
            match (compaction_percent(left), compaction_percent(right)) {
                (Some(left_percent), Some(right_percent)) => right_percent.total_cmp(&left_percent),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        });
        sessions
    }
}

fn compaction_percent(session: &Session) -> Option<f64> {
    session
        .context
        .map(|context| context.auto_compact_percent())
}

#[cfg(test)]
mod tests {
    use crate::app::tests::{app_with, session};
    use crate::model::{AutoCompactWindow, AutoCompactWindowSource, ContextUsage, Session};

    fn named_with_compaction(name: &str, used_tokens: u64) -> Session {
        Session {
            context: Some(ContextUsage {
                used_tokens,
                window_tokens: 100,
                auto_compact_window: AutoCompactWindow {
                    tokens: 100,
                    source: AutoCompactWindowSource::Configured,
                },
            }),
            ..session(name)
        }
    }

    fn names(app: &crate::app::App) -> Vec<&str> {
        app.sessions_by_compaction()
            .into_iter()
            .map(|session| session.name.as_str())
            .collect()
    }

    #[test]
    fn sessions_by_compaction_lists_the_closest_to_compacting_first() {
        let app = app_with(vec![
            named_with_compaction("low", 10),
            named_with_compaction("high", 90),
            named_with_compaction("middle", 50),
        ]);

        assert_eq!(names(&app), ["high", "middle", "low"]);
    }

    #[test]
    fn sessions_by_compaction_lists_unknown_context_last() {
        let app = app_with(vec![session("unknown"), named_with_compaction("known", 0)]);

        assert_eq!(names(&app), ["known", "unknown"]);
    }

    #[test]
    fn sessions_by_compaction_keeps_table_order_for_equal_percentages() {
        let app = app_with(vec![
            named_with_compaction("first", 40),
            named_with_compaction("second", 40),
            named_with_compaction("third", 40),
        ]);

        let table_order: Vec<&str> = app
            .visible_sessions()
            .map(|(session, _)| session.name.as_str())
            .collect();
        assert_eq!(names(&app), table_order);
    }
}
