const BORDER_ROWS: u16 = 2;
const TABLE_HEADER_ROWS: u16 = 1;
/// Room for the column header and six sessions.
const TABLE_MIN_HEIGHT: u16 = 9;
const DETAIL_MIN_HEIGHT: u16 = 6;
const DETAIL_IDEAL_HEIGHT: u16 = 10;
const DETAIL_MAX_HEIGHT: u16 = 14;
const OVERVIEW_MIN_HEIGHT: u16 = 6;
const OVERVIEW_MAX_HEIGHT: u16 = 10;

/// Heights of the dashboard's stacked panels; zero leaves a panel out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DashboardHeights {
    pub overview: u16,
    pub table: u16,
    pub detail: u16,
}

/// Splits `available` rows the way abtop does: the session table gets its rows first, then
/// the detail pane its minimum, and the overview band appears only when both the table and
/// the detail pane already have their ideal height. The detail pane grows up to its
/// maximum; any rows beyond that go to the table.
pub fn dashboard_heights(available: u16, session_rows: u16) -> DashboardHeights {
    let table_ideal = session_rows.max(1) + BORDER_ROWS + TABLE_HEADER_ROWS;
    let table_min = table_ideal.min(TABLE_MIN_HEIGHT).min(available);
    let has_detail = session_rows > 0 && available.saturating_sub(table_min) >= DETAIL_MIN_HEIGHT;
    let detail_ideal = if has_detail { DETAIL_IDEAL_HEIGHT } else { 0 };
    let surplus = available.saturating_sub(table_ideal + detail_ideal);
    let overview = if surplus >= OVERVIEW_MIN_HEIGHT {
        (session_rows + BORDER_ROWS)
            .clamp(OVERVIEW_MIN_HEIGHT, OVERVIEW_MAX_HEIGHT)
            .min(surplus)
    } else {
        0
    };
    if !has_detail {
        return DashboardHeights {
            overview,
            table: available - overview,
            detail: 0,
        };
    }
    let detail = available
        .saturating_sub(overview + table_ideal)
        .clamp(DETAIL_MIN_HEIGHT, DETAIL_MAX_HEIGHT)
        .min(available - overview - table_min);
    DashboardHeights {
        overview,
        table: available - overview - detail,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_sessions_in_24_rows_get_every_panel() {
        let heights = dashboard_heights(22, 3);

        assert_eq!(
            heights,
            DashboardHeights {
                overview: 6,
                table: 6,
                detail: 10,
            }
        );
    }

    #[test]
    fn the_overview_band_is_dropped_before_the_table_shrinks() {
        let heights = dashboard_heights(22, 6);

        assert_eq!(heights.overview, 0);
        assert_eq!(heights.table, 9);
        assert_eq!(heights.detail, 13);
    }

    #[test]
    fn many_sessions_keep_the_detail_pane_at_its_minimum() {
        let heights = dashboard_heights(22, 40);

        assert_eq!(heights.overview, 0);
        assert_eq!(heights.detail, DETAIL_MIN_HEIGHT);
        assert_eq!(heights.table, 16);
    }

    #[test]
    fn a_tall_terminal_caps_the_detail_pane_and_gives_the_rest_to_the_table() {
        let heights = dashboard_heights(48, 6);

        assert_eq!(
            heights,
            DashboardHeights {
                overview: 8,
                table: 26,
                detail: DETAIL_MAX_HEIGHT,
            }
        );
    }

    #[test]
    fn a_tiny_terminal_shows_only_the_table() {
        let heights = dashboard_heights(8, 6);

        assert_eq!(
            heights,
            DashboardHeights {
                overview: 0,
                table: 8,
                detail: 0,
            }
        );
    }

    #[test]
    fn without_sessions_the_table_takes_the_rows_the_overview_leaves() {
        let heights = dashboard_heights(38, 0);

        assert_eq!(heights.detail, 0);
        assert_eq!(heights.overview + heights.table, 38);
        assert!(heights.overview >= OVERVIEW_MIN_HEIGHT);
    }
}
