use std::cmp::Ordering;

use crate::model::Session;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Attention,
    Name,
    Age,
    Context,
    Tokens,
    Cost,
}

impl SortColumn {
    pub const ALL: [SortColumn; 6] = [
        SortColumn::Attention,
        SortColumn::Name,
        SortColumn::Age,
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
            SortColumn::Age => SortColumn::Context,
            SortColumn::Context => SortColumn::Tokens,
            SortColumn::Tokens => SortColumn::Cost,
            SortColumn::Cost => SortColumn::Attention,
        }
    }

    fn default_direction(self) -> SortDirection {
        match self {
            SortColumn::Attention | SortColumn::Name => SortDirection::Ascending,
            SortColumn::Age | SortColumn::Context | SortColumn::Tokens | SortColumn::Cost => {
                SortDirection::Descending
            }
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
            SortColumn::Attention => {
                self.directed(left.attention.sort_rank().cmp(&right.attention.sort_rank()))
            }
            SortColumn::Name => self.directed(name_key(left).cmp(&name_key(right))),
            SortColumn::Age => {
                self.compare_known(right.status_updated_at, left.status_updated_at, Ord::cmp)
            }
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
    session.title.as_deref().unwrap_or(&session.name)
}

/// A session that has not recorded any tokens yet has no usage to show, rather than zero.
pub fn known_total_tokens(session: &Session) -> Option<u64> {
    Some(session.tokens.total()).filter(|&total| total > 0)
}

fn context_percent(session: &Session) -> Option<f64> {
    session.context.map(|context| context.percent())
}

fn name_key(session: &Session) -> String {
    display_name(session).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ContextUsage, EpochMillis, TokenUsage};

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

    #[test]
    fn context_sorts_fullest_first() {
        let fuller = Session {
            context: Some(ContextUsage {
                used_tokens: 180,
                window_tokens: 200,
            }),
            ..Session::default()
        };
        let emptier = Session {
            context: Some(ContextUsage {
                used_tokens: 20,
                window_tokens: 200,
            }),
            ..Session::default()
        };

        let ordering = order_by(SortColumn::Context).compare(&fuller, &emptier);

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

        for _ in 0..6 {
            order = order.with_next_column();
            visited.push((order.column, order.direction));
        }

        assert_eq!(
            visited,
            [
                (SortColumn::Name, SortDirection::Ascending),
                (SortColumn::Age, SortDirection::Descending),
                (SortColumn::Context, SortDirection::Descending),
                (SortColumn::Tokens, SortDirection::Descending),
                (SortColumn::Cost, SortDirection::Descending),
                (SortColumn::Attention, SortDirection::Ascending),
            ]
        );
    }
}
