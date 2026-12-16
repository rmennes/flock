use super::theme::TABLE_HEADER_ROWS;
use crate::app::{Panel, PanelVisibility};

const BORDER_ROWS: u16 = 2;
/// Room for the column header and six sessions.
const TABLE_MIN_HEIGHT: u16 = 9;
const DETAIL_MIN_HEIGHT: u16 = 6;
const DETAIL_IDEAL_HEIGHT: u16 = 10;
const DETAIL_MAX_HEIGHT: u16 = 14;
/// Room for the usage graph and the context bars to breathe.
const OVERVIEW_MIN_CONTENT_ROWS: u16 = 6;
const OVERVIEW_MIN_HEIGHT: u16 = OVERVIEW_MIN_CONTENT_ROWS + BORDER_ROWS;
const OVERVIEW_MAX_HEIGHT: u16 = 12;
/// Below this width the context panel leaves the overview band to the usage panel.
const CONTEXT_PANEL_MIN_WIDTH: u16 = 60;

/// Heights of the dashboard's stacked panels; zero leaves a panel out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DashboardHeights {
    pub overview: u16,
    pub table: u16,
    pub detail: u16,
}

/// The panels that will actually be drawn: the user's choice, minus the context panel when
/// `width` leaves it no room.
pub(super) fn drawn_panels(panels: PanelVisibility, width: u16) -> PanelVisibility {
    let mut drawn = panels;
    if width < CONTEXT_PANEL_MIN_WIDTH {
        drawn.hide(Panel::Context);
    }
    drawn
}

/// Splits `available` rows the way abtop does: the session table gets its rows first, then
/// the detail pane its minimum, and the overview band appears only when both the table and
/// the detail pane already have their ideal height. The detail pane grows up to its
/// maximum; any rows beyond that go to the table. Hidden panels get no rows.
pub(super) fn dashboard_heights(
    available: u16,
    session_rows: u16,
    panels: PanelVisibility,
) -> DashboardHeights {
    let table_ideal = session_rows.max(1) + BORDER_ROWS + TABLE_HEADER_ROWS;
    let table_min = table_ideal.min(TABLE_MIN_HEIGHT).min(available);
    let has_detail = panels.is_visible(Panel::Detail)
        && session_rows > 0
        && available.saturating_sub(table_min) >= DETAIL_MIN_HEIGHT;
    let detail_ideal = if has_detail { DETAIL_IDEAL_HEIGHT } else { 0 };
    let surplus = available.saturating_sub(table_ideal + detail_ideal);
    let has_overview = panels.is_visible(Panel::Usage) || panels.is_visible(Panel::Context);
    let overview = if has_overview && surplus >= OVERVIEW_MIN_HEIGHT {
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
    use crate::named_choice::NamedChoice;

    #[test]
    fn a_few_sessions_in_26_rows_get_every_panel() {
        let heights = dashboard_heights(24, 3, PanelVisibility::default());

        assert_eq!(
            heights,
            DashboardHeights {
                overview: 8,
                table: 6,
                detail: 10,
            }
        );
    }

    #[test]
    fn the_overview_band_needs_six_content_rows_or_it_is_dropped() {
        let one_row_short = dashboard_heights(23, 3, PanelVisibility::default());
        let just_enough = dashboard_heights(24, 3, PanelVisibility::default());

        assert_eq!(one_row_short.overview, 0);
        assert_eq!(
            just_enough.overview,
            OVERVIEW_MIN_CONTENT_ROWS + BORDER_ROWS
        );
    }

    #[test]
    fn the_overview_band_is_dropped_before_the_table_shrinks() {
        let heights = dashboard_heights(22, 6, PanelVisibility::default());

        assert_eq!(heights.overview, 0);
        assert_eq!(heights.table, 9);
        assert_eq!(heights.detail, 13);
    }

    #[test]
    fn many_sessions_keep_the_detail_pane_at_its_minimum() {
        let heights = dashboard_heights(22, 40, PanelVisibility::default());

        assert_eq!(heights.overview, 0);
        assert_eq!(heights.detail, DETAIL_MIN_HEIGHT);
        assert_eq!(heights.table, 16);
    }

    #[test]
    fn a_tall_terminal_caps_the_detail_pane_and_gives_the_rest_to_the_table() {
        let heights = dashboard_heights(48, 6, PanelVisibility::default());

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
        let heights = dashboard_heights(8, 6, PanelVisibility::default());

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
        let heights = dashboard_heights(38, 0, PanelVisibility::default());

        assert_eq!(heights.detail, 0);
        assert_eq!(heights.overview + heights.table, 38);
        assert!(heights.overview >= OVERVIEW_MIN_HEIGHT);
    }

    #[test]
    fn hiding_the_detail_panel_gives_its_rows_to_the_table() {
        let panels = PanelVisibility::with_hidden(&[Panel::Detail]);

        let heights = dashboard_heights(22, 6, panels);

        assert_eq!(heights.detail, 0);
        assert_eq!(heights.overview + heights.table, 22);
        assert!(heights.table > 9);
    }

    #[test]
    fn hiding_the_detail_panel_makes_room_for_the_overview_band() {
        let panels = PanelVisibility::with_hidden(&[Panel::Detail]);

        let heights = dashboard_heights(22, 3, panels);

        assert_eq!(heights.detail, 0);
        assert_eq!(heights.overview, 8);
        assert_eq!(heights.table, 14);
    }

    #[test]
    fn hiding_both_overview_panels_removes_the_band() {
        let panels = PanelVisibility::with_hidden(&[Panel::Usage, Panel::Context]);

        let heights = dashboard_heights(48, 3, panels);

        assert_eq!(heights.overview, 0);
        assert_eq!(heights.detail, DETAIL_MAX_HEIGHT);
        assert_eq!(heights.table, 34);
    }

    #[test]
    fn hiding_one_overview_panel_keeps_the_band() {
        let panels = PanelVisibility::with_hidden(&[Panel::Usage]);

        assert_eq!(
            dashboard_heights(22, 3, panels),
            dashboard_heights(22, 3, PanelVisibility::default())
        );
    }

    #[test]
    fn hiding_every_panel_leaves_the_whole_body_to_the_table() {
        let panels = PanelVisibility::with_hidden(Panel::ALL);

        let heights = dashboard_heights(40, 3, panels);

        assert_eq!(
            heights,
            DashboardHeights {
                overview: 0,
                table: 40,
                detail: 0,
            }
        );
    }

    #[test]
    fn a_narrow_terminal_draws_no_context_panel_even_when_it_is_shown() {
        let panels = PanelVisibility::default();

        assert!(!drawn_panels(panels, CONTEXT_PANEL_MIN_WIDTH - 1).is_visible(Panel::Context));
        assert!(drawn_panels(panels, CONTEXT_PANEL_MIN_WIDTH).is_visible(Panel::Context));
    }
}
