use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

const BRAILLE_BLANK: u32 = 0x2800;
const DOTS_PER_CELL_ROW: usize = 4;
/// Braille dot bits of one cell column, from the bottom dot up.
const LEFT_COLUMN_DOTS: [u32; DOTS_PER_CELL_ROW] = [0x40, 0x04, 0x02, 0x01];
const RIGHT_COLUMN_DOTS: [u32; DOTS_PER_CELL_ROW] = [0x80, 0x20, 0x10, 0x08];
const METER_CELL: &str = "■";
const WARNING_PERCENT: f64 = 70.0;
const CRITICAL_PERCENT: f64 = 85.0;

pub(super) struct GraphLayer<'a> {
    pub values: &'a [u64],
    pub colour: Color,
}

/// A btop-style stacked area graph of the latest `width * 2` samples, two per braille cell,
/// scaled to the largest stack. Layers stack bottom to top in the order given; a cell takes
/// the colour of the layer holding its highest dot. Rows are returned top first, and older
/// samples are padded with zero so the graph grows in from the right.
pub(super) fn stacked_braille_graph(
    layers: &[GraphLayer],
    width: usize,
    height: usize,
) -> Vec<Line<'static>> {
    let sample_count = width * 2;
    let padded_layers: Vec<Vec<u64>> = layers
        .iter()
        .map(|layer| latest_padded(layer.values, sample_count))
        .collect();
    let stack_totals: Vec<u64> = (0..sample_count)
        .map(|sample| padded_layers.iter().map(|values| values[sample]).sum())
        .collect();
    let largest = stack_totals.iter().copied().max().unwrap_or(0).max(1);
    let dot_rows = height * DOTS_PER_CELL_ROW;
    let columns: Vec<StackedColumn> = (0..sample_count)
        .map(|sample| {
            let layer_values: Vec<u64> =
                padded_layers.iter().map(|values| values[sample]).collect();
            StackedColumn::new(&layer_values, largest, dot_rows)
        })
        .collect();
    (0..height)
        .rev()
        .map(|cell_row| {
            columns
                .chunks(2)
                .map(|pair| graph_cell(&pair[0], &pair[1], layers, cell_row * DOTS_PER_CELL_ROW))
                .collect::<Vec<Span<'static>>>()
                .into()
        })
        .collect()
}

fn latest_padded(values: &[u64], sample_count: usize) -> Vec<u64> {
    let latest = &values[values.len().saturating_sub(sample_count)..];
    std::iter::repeat_n(0, sample_count - latest.len())
        .chain(latest.iter().copied())
        .collect()
}

/// One sample's stack, as the dot height where each layer ends.
struct StackedColumn {
    layer_tops: Vec<usize>,
}

impl StackedColumn {
    /// Any non-zero layer lights at least one dot, so a trickle of activity stays visible.
    fn new(layer_values: &[u64], largest: u64, dot_rows: usize) -> Self {
        let mut stacked_value = 0;
        let layer_tops = layer_values
            .iter()
            .map(|&value| {
                stacked_value += value;
                if stacked_value == 0 {
                    return 0;
                }
                let scaled = (stacked_value as f64 / largest as f64 * dot_rows as f64).round();
                (scaled as usize).clamp(1, dot_rows)
            })
            .collect();
        Self { layer_tops }
    }

    fn height(&self) -> usize {
        self.layer_tops.last().copied().unwrap_or(0)
    }

    fn layer_at(&self, dot: usize) -> Option<usize> {
        self.layer_tops.iter().position(|&top| top > dot)
    }
}

fn graph_cell(
    left: &StackedColumn,
    right: &StackedColumn,
    layers: &[GraphLayer],
    lowest_dot: usize,
) -> Span<'static> {
    let taller = if right.height() > left.height() {
        right
    } else {
        left
    };
    let glyph = braille_cell(left.height(), right.height(), lowest_dot).to_string();
    if taller.height() <= lowest_dot {
        return Span::raw(glyph);
    }
    let highest_dot = taller.height().min(lowest_dot + DOTS_PER_CELL_ROW) - 1;
    let Some(layer_index) = taller.layer_at(highest_dot) else {
        return Span::raw(glyph);
    };
    Span::styled(glyph, Style::new().fg(layers[layer_index].colour))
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
    char::from_u32(pattern).unwrap_or(char::REPLACEMENT_CHARACTER)
}

pub(super) fn meter(percent: f64, width: usize, colour: Color) -> Vec<Span<'static>> {
    let filled = ((percent.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    vec![
        Span::styled(METER_CELL.repeat(filled), Style::new().fg(colour)),
        Span::styled(
            METER_CELL.repeat(width - filled),
            Style::new().fg(Color::DarkGray),
        ),
    ]
}

pub(super) fn context_colour(percent: f64) -> Color {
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

    fn single_layer_rows(values: &[u64], width: usize, height: usize) -> Vec<String> {
        let layer = GraphLayer {
            values,
            colour: Color::Cyan,
        };
        stacked_braille_graph(&[layer], width, height)
            .iter()
            .map(|row| row.to_string())
            .collect()
    }

    #[test]
    fn graph_of_rising_values_fills_from_the_bottom() {
        let rows = single_layer_rows(&[1, 2, 3, 4], 2, 1);

        assert_eq!(rows, ["⣠⣾"]);
    }

    #[test]
    fn graph_spans_several_rows_for_tall_values() {
        let rows = single_layer_rows(&[0, 8], 1, 2);

        assert_eq!(rows, ["⢸", "⢸"]);
    }

    #[test]
    fn graph_pads_short_history_on_the_left() {
        let rows = single_layer_rows(&[4, 4], 3, 1);

        assert_eq!(rows, ["\u{2800}\u{2800}⣿"]);
    }

    #[test]
    fn graph_keeps_only_the_latest_values() {
        let rows = single_layer_rows(&[100, 100, 0, 4], 1, 1);

        assert_eq!(rows, ["⢸"]);
    }

    #[test]
    fn small_non_zero_values_light_one_dot() {
        let rows = single_layer_rows(&[1, 1_000], 1, 1);

        assert_eq!(rows, ["⣸"]);
    }

    #[test]
    fn layers_stack_and_each_cell_takes_the_colour_of_its_highest_layer() {
        let bottom = GraphLayer {
            values: &[4, 4],
            colour: Color::Blue,
        };
        let top = GraphLayer {
            values: &[4, 4],
            colour: Color::Green,
        };

        let rows = stacked_braille_graph(&[bottom, top], 1, 2);

        assert_eq!(rows[0].spans[0].style.fg, Some(Color::Green));
        assert_eq!(rows[1].spans[0].style.fg, Some(Color::Blue));
    }

    #[test]
    fn empty_cells_carry_no_colour() {
        let layer = GraphLayer {
            values: &[0, 0],
            colour: Color::Cyan,
        };

        let rows = stacked_braille_graph(&[layer], 1, 1);

        assert_eq!(rows[0].spans[0].style.fg, None);
    }

    #[test]
    fn meter_fills_its_share_of_cells() {
        let spans = meter(50.0, 4, Color::Green);

        assert_eq!(spans[0].content, "■■");
        assert_eq!(spans[1].content, "■■");
    }

    #[test]
    fn context_colour_warns_at_70_and_alerts_at_85_percent() {
        assert_eq!(context_colour(69.9), Color::Green);
        assert_eq!(context_colour(70.0), Color::Yellow);
        assert_eq!(context_colour(84.9), Color::Yellow);
        assert_eq!(context_colour(85.0), Color::Red);
    }
}
