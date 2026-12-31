use super::App;
use crate::named_choice::NamedChoice;

/// A session table column, declared in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Column {
    State,
    Name,
    Agent,
    Repository,
    Directory,
    Branch,
    Host,
    Model,
    Compaction,
    Context,
    Tokens,
    CacheHit,
    Cost,
    Age,
    Task,
}

impl NamedChoice for Column {
    const ALL: &'static [Self] = &[
        Column::State,
        Column::Name,
        Column::Agent,
        Column::Repository,
        Column::Directory,
        Column::Branch,
        Column::Host,
        Column::Model,
        Column::Compaction,
        Column::Context,
        Column::Tokens,
        Column::CacheHit,
        Column::Cost,
        Column::Age,
        Column::Task,
    ];

    /// The name used in the config file.
    fn name(self) -> &'static str {
        match self {
            Column::State => "state",
            Column::Name => "name",
            Column::Agent => "agent",
            Column::Repository => "repo",
            Column::Directory => "dir",
            Column::Branch => "branch",
            Column::Host => "host",
            Column::Model => "model",
            Column::Compaction => "cmp",
            Column::Context => "ctx",
            Column::Tokens => "tokens",
            Column::CacheHit => "cache",
            Column::Cost => "cost",
            Column::Age => "age",
            Column::Task => "task",
        }
    }
}

impl Column {
    /// A row without its state and name would not say what it is.
    pub fn is_always_shown(self) -> bool {
        matches!(self, Column::State | Column::Name)
    }

    fn is_shown_by_default(self) -> bool {
        !matches!(self, Column::Repository | Column::CacheHit)
    }
}

/// The columns the table may show, before narrow terminals drop the least important ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledColumns(Vec<Column>);

impl Default for EnabledColumns {
    fn default() -> Self {
        Self::with_changes(&[], &[])
    }
}

impl EnabledColumns {
    pub fn with_changes(shown: &[Column], hidden: &[Column]) -> Self {
        let enabled = Column::ALL
            .iter()
            .copied()
            .filter(|column| column.is_shown_by_default() || shown.contains(column))
            .filter(|column| column.is_always_shown() || !hidden.contains(column))
            .collect();
        Self(enabled)
    }

    pub fn contains(&self, column: Column) -> bool {
        self.0.contains(&column)
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }

    pub fn without(mut self, column: Column) -> Self {
        self.0.retain(|&candidate| candidate != column);
        self
    }

    /// Flips `column`, except the ones that are always shown.
    pub fn toggle(&mut self, column: Column) {
        if column.is_always_shown() {
            return;
        }
        self.0 = Column::ALL
            .iter()
            .copied()
            .filter(|&candidate| self.contains(candidate) != (candidate == column))
            .collect();
    }
}

impl App {
    /// The enabled columns that say something about this list: the agent marker only tells
    /// rows apart once two agents are in it.
    pub(crate) fn table_columns(&self) -> EnabledColumns {
        let mut agents = self.sessions().iter().map(|session| session.agent);
        let first_agent = agents.next();
        let has_several_agents = agents.any(|agent| Some(agent) != first_agent);
        let enabled = self.enabled_columns().clone();
        if has_several_agents {
            enabled
        } else {
            enabled.without(Column::Agent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_column_is_found_by_its_name() {
        for &column in Column::ALL {
            assert_eq!(Column::from_name(column.name()), Some(column));
        }
    }

    #[test]
    fn the_repository_and_cache_columns_are_opt_in() {
        let enabled = EnabledColumns::default();

        assert!(!enabled.contains(Column::Repository));
        assert!(!enabled.contains(Column::CacheHit));
        assert_eq!(enabled.count(), Column::ALL.len() - 2);
    }

    #[test]
    fn a_shown_column_is_enabled() {
        let enabled = EnabledColumns::with_changes(&[Column::Repository], &[]);

        assert!(enabled.contains(Column::Repository));
    }

    #[test]
    fn hidden_columns_are_not_enabled() {
        let enabled = EnabledColumns::with_changes(&[], &[Column::Directory, Column::Host]);

        assert!(!enabled.contains(Column::Directory));
        assert!(!enabled.contains(Column::Host));
        assert_eq!(enabled.count(), Column::ALL.len() - 4);
    }

    #[test]
    fn state_and_name_cannot_be_hidden() {
        let enabled = EnabledColumns::with_changes(&[], &[Column::State, Column::Name]);

        assert!(enabled.contains(Column::State));
        assert!(enabled.contains(Column::Name));
    }
}
