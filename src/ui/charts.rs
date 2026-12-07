use ratatui::style::{Color, Style};
use ratatui::text::Span;

const BRAILLE_BLANK: u32 = 0x2800;
const DOTS_PER_CELL_ROW: usize = 4;
/// Braille dot bits of one cell column, from the bottom dot up.
const LEFT_COLUMN_DOTS: [u32; DOTS_PER_CELL_ROW] = [0x40, 0x04, 0x02, 0x01];
const RIGHT_COLUMN_DOTS: [u32; DOTS_PER_CELL_ROW] = [0x80, 0x20, 0x10, 0x08];
const METER_CELL: &str = "■";
const WARNING_PERCENT: f64 = 80.0;
const CRITICAL_PERCENT: f64 = 90.0;

/// A btop-style area graph of the latest `width * 2` values, two values per braille cell,
/// scaled to the largest. Rows are returned top first; older values are padded with zero so
/// the graph grows in from the right.
pub fn braille_graph(values: &[u64], width: usize, height: usize) -> Vec<String> {
    let sample_count = width * 2;
    let latest = &values[values.len().saturating_sub(sample_count)..];
    let padded: Vec<u64> = std::iter::repeat_n(0, sample_count - latest.len())
        .chain(latest.iter().copied())
        .collect();
    let largest = padded.iter().copied().max().unwrap_or(0).max(1);
    let dot_rows = height * DOTS_PER_CELL_ROW;
    let dot_heights: Vec<usize> = padded
        .iter()
        .map(|&value| dot_height(value, largest, dot_rows))
        .collect();
    (0..height)
        .rev()
        .map(|cell_row| {
            dot_heights
                .chunks(2)
                .map(|pair| braille_cell(pair[0], pair[1], cell_row * DOTS_PER_CELL_ROW))
                .collect()
        })
        .collect()
}

/// Any non-zero value lights at least one dot, so a trickle of activity stays visible.
fn dot_height(value: u64, largest: u64, dot_rows: usize) -> usize {
    if value == 0 {
        return 0;
    }
    let scaled = (value as f64 / largest as f64 * dot_rows as f64).round() as usize;
    scaled.clamp(1, dot_rows)
}

fn braille_cell(left_height: usize, right_height: usize, lowest_dot: usize) -> char {
    let mut pattern = BRAILLE_BLANK;
    for (dot, (left_bit, right_bit)) in LEFT_COLUMN_DOTS.iter().zip(RIGHT_COLUMN_DOTS).enumerate() {
        if left_height > lowest_dot + dot {
            pattern |= left_bit;
        }
        if right_height > lowest_dot + dot {
            pattern |= right_bit;
        }
    }
    char::from_u32(pattern).expect("braille patterns are valid chars")
}

pub fn meter(percent: f64, width: usize, colour: Color) -> Vec<Span<'static>> {
    let filled = ((percent.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    vec![
        Span::styled(METER_CELL.repeat(filled), Style::new().fg(colour)),
        Span::styled(
            METER_CELL.repeat(width - filled),
            Style::new().fg(Color::DarkGray),
        ),
    ]
}

pub fn context_colour(percent: f64) -> Color {
    if percent >= CRITICAL_PERCENT {
        return Color::Red;
    }
    if percent >= WARNING_PERCENT {
        return Color::Yellow;
    }
    Color::Green
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_of_rising_values_fills_from_the_bottom() {
        let rows = braille_graph(&[1, 2, 3, 4], 2, 1);

        assert_eq!(rows, ["⣠⣾"]);
    }

    #[test]
    fn graph_spans_several_rows_for_tall_values() {
        let rows = braille_graph(&[0, 8], 1, 2);

        assert_eq!(rows, ["⢸", "⢸"]);
    }

    #[test]
    fn graph_pads_short_history_on_the_left() {
        let rows = braille_graph(&[4, 4], 3, 1);

        assert_eq!(rows, ["\u{2800}\u{2800}⣿"]);
    }

    #[test]
    fn graph_keeps_only_the_latest_values() {
        let rows = braille_graph(&[100, 100, 0, 4], 1, 1);

        assert_eq!(rows, ["⢸"]);
    }

    #[test]
    fn small_non_zero_values_light_one_dot() {
        let rows = braille_graph(&[1, 1_000], 1, 1);

        assert_eq!(rows, ["⣸"]);
    }

    #[test]
    fn meter_fills_its_share_of_cells() {
        let spans = meter(50.0, 4, Color::Green);

        assert_eq!(spans[0].content, "■■");
        assert_eq!(spans[1].content, "■■");
    }

    #[test]
    fn context_colour_warns_at_80_and_alerts_at_90_percent() {
        assert_eq!(context_colour(79.9), Color::Green);
        assert_eq!(context_colour(80.0), Color::Yellow);
        assert_eq!(context_colour(90.0), Color::Red);
    }
}
