use std::cmp::Ordering;

use crate::model::{Attention, Session};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Attention,
    Name,
    Age,
    Compaction,
    Context,
    Tokens,
    Cost,
}

impl SortColumn {
    pub const ALL: [SortColumn; 7] = [
        SortColumn::Attention,
        SortColumn::Name,
        SortColumn::Age,
        SortColumn::Compaction,
        SortColumn::Context,
        SortColumn::Tokens,
        SortColumn::Cost,
    ];

    /// The name used in the header and the config file.
    pub fn name(self) -> &'static str {
        match self {
            SortColumn::Attention => "attention",
            SortColumn::Name => "name",
            SortColumn::Age => "age",
            SortColumn::Compaction => "compaction",
            SortColumn::Context => "context",
            SortColumn::Tokens => "tokens",
            SortColumn::Cost => "cost",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|column| column.name() == name)
    }

    fn next(self) -> Self {
        match self {
            SortColumn::Attention => SortColumn::Name,
            SortColumn::Name => SortColumn::Age,
            SortColumn::Age => SortColumn::Compaction,
            SortColumn::Compaction => SortColumn::Context,
            SortColumn::Context => SortColumn::Tokens,
            SortColumn::Tokens => SortColumn::Cost,
            SortColumn::Cost => SortColumn::Attention,
        }
    }

    fn default_direction(self) -> SortDirection {
        match self {
            SortColumn::Attention | SortColumn::Name => SortDirection::Ascending,
            SortColumn::Age
            | SortColumn::Compaction
            | SortColumn::Context
            | SortColumn::Tokens
            | SortColumn::Cost => SortDirection::Descending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortOrder {
    pub column: SortColumn,
    pub direction: SortDirection,
}

impl Default for SortOrder {
    fn default() -> Self {
        Self::by(SortColumn::Attention)
    }
}

impl SortOrder {
    /// Sorts by `column` in its natural direction.
    pub fn by(column: SortColumn) -> Self {
        Self {
            column,
            direction: column.default_direction(),
        }
    }

    pub fn with_next_column(self) -> Self {
        Self::by(self.column.next())
    }

    pub fn reversed(self) -> Self {
        let direction = match self.direction {
            SortDirection::Ascending => SortDirection::Descending,
            SortDirection::Descending => SortDirection::Ascending,
        };
        Self { direction, ..self }
    }

    /// Sessions without a value for the column sort last in either direction.
    pub fn compare(self, left: &Session, right: &Session) -> Ordering {
        match self.column {
            SortColumn::Attention => self
                .directed(left.attention.sort_rank().cmp(&right.attention.sort_rank()))
                .then_with(|| self.compare_within_attention(left, right)),
            SortColumn::Name => self.directed(name_key(left).cmp(&name_key(right))),
            SortColumn::Age => self.compare_known(
                left.status_updated_at,
                right.status_updated_at,
                |left, right| right.cmp(left),
            ),
            SortColumn::Compaction => self.compare_known(
                auto_compact_percent(left),
                auto_compact_percent(right),
                f64::total_cmp,
            ),
            SortColumn::Context => self.compare_known(
                context_percent(left),
                context_percent(right),
                f64::total_cmp,
            ),
            SortColumn::Tokens => self.compare_known(
                known_total_tokens(left),
                known_total_tokens(right),
                Ord::cmp,
            ),
            SortColumn::Cost => self.compare_known(
                left.estimated_cost_usd,
                right.estimated_cost_usd,
                f64::total_cmp,
            ),
        }
    }

    /// Waiting sessions are served first come, first served; every other state shows its
    /// latest change first, so a session that just finished tops the idle sessions. Among
    /// unread sessions, those that end in a question come before the rest.
    fn compare_within_attention(self, left: &Session, right: &Session) -> Ordering {
        if left.attention.is_inbox() {
            return self.compare_known(left.status_updated_at, right.status_updated_at, Ord::cmp);
        }
        self.compare_questions_first(left, right).then_with(|| {
            self.compare_known(
                left.status_updated_at,
                right.status_updated_at,
                |left, right| right.cmp(left),
            )
        })
    }

    fn compare_questions_first(self, left: &Session, right: &Session) -> Ordering {
        if left.attention != Attention::Unread {
            return Ordering::Equal;
        }
        self.directed(right.ends_with_question().cmp(&left.ends_with_question()))
    }

    fn directed(self, ascending: Ordering) -> Ordering {
        match self.direction {
            SortDirection::Ascending => ascending,
            SortDirection::Descending => ascending.reverse(),
        }
    }

    fn compare_known<T>(
        self,
        left: Option<T>,
        right: Option<T>,
        compare_values: impl Fn(&T, &T) -> Ordering,
    ) -> Ordering {
        match (left, right) {
            (Some(left), Some(right)) => self.directed(compare_values(&left, &right)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    }
}

pub fn display_name(session: &Session) -> &str {
    session
        .nickname
        .as_deref()
        .or(session.title.as_deref())
        .unwrap_or(&session.name)
}

/// A session that has not recorded any tokens yet has no usage to show, rather than zero.
pub fn known_total_tokens(session: &Session) -> Option<u64> {
    Some(session.tokens.total()).filter(|&total| total > 0)
}

fn context_percent(session: &Session) -> Option<f64> {
    session.context.map(|context| context.percent())
}

fn auto_compact_percent(session: &Session) -> Option<f64> {
    session
        .context
        .map(|context| context.auto_compact_percent())
}

fn name_key(session: &Session) -> String {
    display_name(session).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Attention, AutoCompactWindow, AutoCompactWindowSource, ContextUsage, EpochMillis,
        TokenUsage,
    };

    fn costing(cost: Option<f64>) -> Session {
        Session {
            estimated_cost_usd: cost,
            ..Session::default()
        }
    }

    fn sorted_costs(order: SortOrder, costs: &[Option<f64>]) -> Vec<Option<f64>> {
        let mut sessions: Vec<Session> = costs.iter().copied().map(costing).collect();
        sessions.sort_by(|left, right| order.compare(left, right));
        sessions
            .iter()
            .map(|session| session.estimated_cost_usd)
            .collect()
    }

    fn order_by(column: SortColumn) -> SortOrder {
        SortOrder::by(column)
    }

    #[test]
    fn cost_sorts_most_expensive_first_with_unknown_cost_last() {
        let sorted = sorted_costs(order_by(SortColumn::Cost), &[None, Some(1.0), Some(9.0)]);

        assert_eq!(sorted, [Some(9.0), Some(1.0), None]);
    }

    #[test]
    fn reversed_cost_still_puts_unknown_cost_last() {
        let sorted = sorted_costs(
            order_by(SortColumn::Cost).reversed(),
            &[None, Some(9.0), Some(1.0)],
        );

        assert_eq!(sorted, [Some(1.0), Some(9.0), None]);
    }

    #[test]
    fn sessions_without_tokens_sort_last() {
        let with_tokens = Session {
            tokens: TokenUsage {
                input: 5,
                ..TokenUsage::default()
            },
            ..Session::default()
        };

        let ordering = order_by(SortColumn::Tokens)
            .reversed()
            .compare(&Session::default(), &with_tokens);

        assert_eq!(ordering, Ordering::Greater);
    }

    fn using_context(used_tokens: u64, window_tokens: u64, compact_tokens: u64) -> Session {
        Session {
            context: Some(ContextUsage {
                used_tokens,
                window_tokens,
                auto_compact_window: AutoCompactWindow {
                    tokens: compact_tokens,
                    source: AutoCompactWindowSource::Configured,
                },
            }),
            ..Session::default()
        }
    }

    #[test]
    fn context_sorts_fullest_first() {
        let fuller = using_context(180, 200, 200);
        let emptier = using_context(20, 200, 200);

        let ordering = order_by(SortColumn::Context).compare(&fuller, &emptier);

        assert_eq!(ordering, Ordering::Less);
    }

    #[test]
    fn compaction_sorts_closest_to_compacting_first() {
        let near_compaction = using_context(300, 1_000, 400);
        let fuller_window = using_context(500, 1_000, 1_000);

        let ordering = order_by(SortColumn::Compaction).compare(&near_compaction, &fuller_window);

        assert_eq!(ordering, Ordering::Less);
    }

    #[test]
    fn age_sorts_the_longest_unchanged_session_first() {
        let long_unchanged = Session {
            status_updated_at: Some(EpochMillis(1_000)),
            ..Session::default()
        };
        let just_changed = Session {
            status_updated_at: Some(EpochMillis(9_000)),
            ..Session::default()
        };

        let ordering = order_by(SortColumn::Age).compare(&long_unchanged, &just_changed);

        assert_eq!(ordering, Ordering::Less);
    }

    #[test]
    fn age_puts_sessions_without_a_status_time_last() {
        let unknown_age = Session::default();
        let known_age = Session {
            status_updated_at: Some(EpochMillis(1_000)),
            ..Session::default()
        };

        let ordering = order_by(SortColumn::Age).compare(&unknown_age, &known_age);

        assert_eq!(ordering, Ordering::Greater);
    }

    fn changed_state_at(attention: Attention, millis: Option<u64>) -> Session {
        Session {
            attention,
            status_updated_at: millis.map(EpochMillis),
            ..Session::default()
        }
    }

    fn sorted_change_times(order: SortOrder, sessions: Vec<Session>) -> Vec<Option<u64>> {
        let mut sessions = sessions;
        sessions.sort_by(|left, right| order.compare(left, right));
        sessions
            .iter()
            .map(|session| session.status_updated_at.map(|EpochMillis(millis)| millis))
            .collect()
    }

    #[test]
    fn attention_puts_the_most_recently_idle_session_first_among_idle_ones() {
        let sessions = [None, Some(1_000), Some(9_000), Some(5_000)]
            .into_iter()
            .map(|millis| changed_state_at(Attention::Idle, millis))
            .collect();

        let sorted = sorted_change_times(order_by(SortColumn::Attention), sessions);

        assert_eq!(sorted, [Some(9_000), Some(5_000), Some(1_000), None]);
    }

    #[test]
    fn attention_serves_the_longest_waiting_session_first() {
        let sessions = [Some(9_000), None, Some(1_000)]
            .into_iter()
            .map(|millis| changed_state_at(Attention::NeedsPermission, millis))
            .collect();

        let sorted = sorted_change_times(order_by(SortColumn::Attention), sessions);

        assert_eq!(sorted, [Some(1_000), Some(9_000), None]);
    }

    fn unread(session_id: &str, millis: u64, last_answer: &str) -> Session {
        Session {
            session_id: session_id.into(),
            last_answer: Some(last_answer.into()),
            ..changed_state_at(Attention::Unread, Some(millis))
        }
    }

    fn sorted_session_ids(sessions: &mut [Session]) -> Vec<&str> {
        sessions.sort_by(|left, right| order_by(SortColumn::Attention).compare(left, right));
        sessions
            .iter()
            .map(|session| session.session_id.as_str())
            .collect()
    }

    #[test]
    fn attention_puts_unread_questions_before_other_unread_sessions() {
        let mut sessions = [
            unread("newest-statement", 9_000, "Done."),
            unread("old-question", 1_000, "Proceed?"),
            unread("newer-question", 5_000, "Proceed?"),
            unread("older-statement", 2_000, "Done."),
        ];

        let ids = sorted_session_ids(&mut sessions);

        assert_eq!(
            ids,
            [
                "newer-question",
                "old-question",
                "newest-statement",
                "older-statement"
            ]
        );
    }

    #[test]
    fn a_question_does_not_reorder_idle_sessions() {
        let mut sessions = [
            Session {
                session_id: "statement".into(),
                last_answer: Some("Done.".into()),
                ..changed_state_at(Attention::Idle, Some(9_000))
            },
            Session {
                session_id: "question".into(),
                last_answer: Some("Proceed?".into()),
                ..changed_state_at(Attention::Idle, Some(1_000))
            },
        ];

        let ids = sorted_session_ids(&mut sessions);

        assert_eq!(ids, ["statement", "question"]);
    }

    #[test]
    fn attention_ranks_unread_below_errored_and_above_working() {
        let mut sessions = [
            Session {
                session_id: "working".into(),
                ..changed_state_at(Attention::Working, Some(9_000))
            },
            unread("unread", 1_000, "Done."),
            Session {
                session_id: "errored".into(),
                ..changed_state_at(Attention::Errored, Some(1_000))
            },
        ];

        let ids = sorted_session_ids(&mut sessions);

        assert_eq!(ids, ["errored", "unread", "working"]);
    }

    #[test]
    fn attention_ranks_state_before_change_time() {
        let recently_idle = changed_state_at(Attention::Idle, Some(9_000));
        let long_waiting = changed_state_at(Attention::NeedsAnswer, Some(1_000));

        let ordering = order_by(SortColumn::Attention).compare(&recently_idle, &long_waiting);

        assert_eq!(ordering, Ordering::Greater);
    }

    #[test]
    fn name_sort_uses_the_title_and_ignores_case() {
        let titled = Session {
            name: "zeta".into(),
            title: Some("alpha work".into()),
            ..Session::default()
        };
        let untitled = Session {
            name: "Beta".into(),
            ..Session::default()
        };

        let ordering = order_by(SortColumn::Name).compare(&titled, &untitled);

        assert_eq!(ordering, Ordering::Less);
    }

    #[test]
    fn cycling_visits_every_column_and_resets_the_direction() {
        let mut order = SortOrder::default().reversed();
        let mut visited = Vec::new();

        for _ in 0..7 {
            order = order.with_next_column();
            visited.push((order.column, order.direction));
        }

        assert_eq!(
            visited,
            [
                (SortColumn::Name, SortDirection::Ascending),
                (SortColumn::Age, SortDirection::Descending),
                (SortColumn::Compaction, SortDirection::Descending),
                (SortColumn::Context, SortDirection::Descending),
                (SortColumn::Tokens, SortDirection::Descending),
                (SortColumn::Cost, SortDirection::Descending),
                (SortColumn::Attention, SortDirection::Ascending),
            ]
        );
    }
}
