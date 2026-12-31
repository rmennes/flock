use super::super::format;
use super::super::theme::COLUMN_SPACING;
use crate::app::{Column, EnabledColumns, SortColumn};

/// As the table narrows, columns drop from the end of this list first.
const COLUMNS_BY_PRIORITY: [Column; 15] = [
    Column::State,
    Column::Name,
    Column::Agent,
    Column::Task,
    Column::Compaction,
    Column::Cost,
    Column::Repository,
    Column::CacheHit,
    Column::Directory,
    Column::Age,
    Column::Model,
    Column::Tokens,
    Column::Context,
    Column::Branch,
    Column::Host,
];

impl Column {
    pub(super) fn title(self) -> &'static str {
        match self {
            Column::State => "STATE",
            Column::Name => "NAME",
            Column::Agent => "AG",
            Column::Repository => "REPO",
            Column::Directory => "DIR",
            Column::Branch => "BRANCH",
            Column::Host => "HOST",
            Column::Model => "MODEL",
            Column::Compaction => "CMP%",
            Column::Context => "CTX%",
            Column::Tokens => "TOKENS",
            Column::CacheHit => "CACHE%",
            Column::Cost => format::COST_PREFIX,
            Column::Age => "AGE",
            Column::Task => "TASK",
        }
    }

    /// Fixed columns fit their widest value and the header with its sort arrow.
    pub(super) fn min_width(self) -> u16 {
        match self {
            Column::State => 11,
            Column::Name => 14,
            Column::Agent => 2,
            Column::Repository => 10,
            Column::Directory => 10,
            Column::Branch => 10,
            Column::Host => 8,
            Column::Model => 13,
            Column::Compaction => 5,
            Column::Context => 5,
            Column::Tokens => 7,
            Column::CacheHit => 6,
            Column::Cost => 5,
            Column::Age => 4,
            Column::Task => 16,
        }
    }

    /// Share of the width left over once every column has its minimum.
    pub(super) fn fill_weight(self) -> u16 {
        match self {
            Column::Name => 4,
            Column::Task => 3,
            Column::Repository | Column::Directory | Column::Branch => 2,
            _ => 0,
        }
    }

    pub(super) fn sort_column(self) -> Option<SortColumn> {
        match self {
            Column::State => Some(SortColumn::Attention),
            Column::Name => Some(SortColumn::Name),
            Column::Compaction => Some(SortColumn::Compaction),
            Column::Context => Some(SortColumn::Context),
            Column::Tokens => Some(SortColumn::Tokens),
            Column::Cost => Some(SortColumn::Cost),
            Column::Age => Some(SortColumn::Age),
            Column::Agent
            | Column::Repository
            | Column::Directory
            | Column::Branch
            | Column::Host
            | Column::Model
            | Column::CacheHit
            | Column::Task => None,
        }
    }

    pub(super) fn is_numeric(self) -> bool {
        matches!(
            self,
            Column::Compaction
                | Column::Context
                | Column::Tokens
                | Column::CacheHit
                | Column::Cost
                | Column::Age
        )
    }

    /// Group, subagent and `+N earlier` rows draw their one line over these columns.
    pub(super) fn is_under_spanning_text(self) -> bool {
        matches!(
            self,
            Column::State
                | Column::Name
                | Column::Agent
                | Column::Repository
                | Column::Directory
                | Column::Branch
                | Column::Host
        )
    }
}

/// The most important enabled columns whose minimum widths fit, in display order. State and
/// name stay even when they do not fit.
pub(super) fn visible_columns(enabled: &EnabledColumns, table_width: u16) -> Vec<Column> {
    let mut columns = Vec::new();
    let mut used_width = 0;
    let enabled_by_priority = COLUMNS_BY_PRIORITY
        .into_iter()
        .filter(|&column| enabled.contains(column));
    for column in enabled_by_priority {
        let spacing = if columns.is_empty() {
            0
        } else {
            COLUMN_SPACING
        };
        let needed_width = spacing + column.min_width();
        if used_width + needed_width > table_width && !column.is_always_shown() {
            break;
        }
        columns.push(column);
        used_width += needed_width;
    }
    columns.sort();
    columns
}

/// Every column gets its minimum; the rest is shared by fill weight, with the rounding
/// remainder going to the last fill column. Name absorbs any shortfall.
pub(super) fn column_widths(columns: &[Column], table_width: u16) -> Vec<u16> {
    let spacing = COLUMN_SPACING * (columns.len() as u16).saturating_sub(1);
    let minimum_total: u16 = columns.iter().map(|column| column.min_width()).sum();
    let mut widths: Vec<u16> = columns.iter().map(|column| column.min_width()).collect();
    if minimum_total + spacing > table_width {
        let overflow = minimum_total + spacing - table_width;
        if let Some(name_position) = columns.iter().position(|&column| column == Column::Name) {
            widths[name_position] = widths[name_position].saturating_sub(overflow);
        }
        return widths;
    }
    let surplus = table_width - minimum_total - spacing;
    let total_weight: u16 = columns.iter().map(|column| column.fill_weight()).sum();
    if total_weight == 0 {
        return widths;
    }
    let mut handed_out = 0;
    for (width, column) in widths.iter_mut().zip(columns) {
        let share = surplus * column.fill_weight() / total_weight;
        *width += share;
        handed_out += share;
    }
    if let Some(last_fill) = columns.iter().rposition(|column| column.fill_weight() > 0) {
        widths[last_fill] += surplus - handed_out;
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_agent_columns() -> EnabledColumns {
        EnabledColumns::default().without(Column::Agent)
    }

    fn visible_default_columns(table_width: u16) -> Vec<Column> {
        visible_columns(&single_agent_columns(), table_width)
    }

    #[test]
    fn every_default_column_fits_a_wide_table() {
        let enabled = EnabledColumns::default();

        let columns = visible_columns(&enabled, 160);

        assert_eq!(columns.len(), enabled.count());
    }

    #[test]
    fn a_shown_repository_column_sits_right_after_the_name() {
        let enabled =
            EnabledColumns::with_changes(&[Column::Repository], &[]).without(Column::Agent);

        let columns = visible_columns(&enabled, 160);

        assert_eq!(
            columns[..3],
            [Column::State, Column::Name, Column::Repository]
        );
    }

    #[test]
    fn a_hidden_column_leaves_its_width_to_the_next_most_important_one() {
        let enabled =
            EnabledColumns::with_changes(&[], &[Column::Directory]).without(Column::Agent);

        let columns = visible_columns(&enabled, 78);

        assert_eq!(
            columns,
            [
                Column::State,
                Column::Name,
                Column::Model,
                Column::Compaction,
                Column::Cost,
                Column::Age,
                Column::Task,
            ]
        );
    }

    #[test]
    fn an_80_column_terminal_keeps_compaction_but_drops_context_tokens_branch_and_host() {
        let columns = visible_default_columns(78);

        assert_eq!(
            columns,
            [
                Column::State,
                Column::Name,
                Column::Directory,
                Column::Compaction,
                Column::Cost,
                Column::Age,
                Column::Task,
            ]
        );
    }

    #[test]
    fn the_agent_marker_costs_an_80_column_terminal_no_other_column() {
        let columns = visible_columns(&EnabledColumns::default(), 78);

        assert_eq!(columns.len(), visible_default_columns(78).len() + 1);
        assert_eq!(columns[..3], [Column::State, Column::Name, Column::Agent]);
    }

    #[test]
    fn a_40_column_terminal_keeps_only_state_and_name() {
        let columns = visible_default_columns(38);

        assert_eq!(columns, [Column::State, Column::Name]);
    }

    #[test]
    fn state_and_name_stay_on_the_narrowest_table() {
        let columns = visible_default_columns(12);

        assert_eq!(columns, [Column::State, Column::Name]);
    }

    #[test]
    fn column_widths_fill_the_table_exactly() {
        for table_width in [40, 78, 118, 198] {
            let columns = visible_default_columns(table_width);

            let widths = column_widths(&columns, table_width);

            let spacing = COLUMN_SPACING * (widths.len() as u16 - 1);
            assert_eq!(
                widths.iter().sum::<u16>() + spacing,
                table_width,
                "{columns:?}"
            );
        }
    }

    #[test]
    fn columns_never_shrink_below_their_minimum_when_they_fit() {
        let columns = visible_default_columns(78);

        let widths = column_widths(&columns, 78);

        for (column, width) in columns.iter().zip(widths) {
            assert!(width >= column.min_width(), "{column:?} is {width}");
        }
    }
}
