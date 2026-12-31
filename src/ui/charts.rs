use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

use crate::terminal_palette::{Rgb, TerminalPalette};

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

/// A bar whose cells are coloured by where they sit, so a fuller bar reaches further into red.
/// The colours blend when the terminal's palette is known and step otherwise.
pub(super) fn meter(
    percent: f64,
    width: usize,
    palette: Option<TerminalPalette>,
) -> Vec<Span<'static>> {
    let filled = ((percent.clamp(0.0, 100.0) / 100.0) * width as f64).round() as usize;
    let mut spans: Vec<Span<'static>> = (0..filled)
        .map(|cell| {
            let cell_middle_percent = (cell as f64 + 0.5) / width as f64 * 100.0;
            let colour = match palette {
                Some(palette) => blended_colour(cell_middle_percent, palette),
                None => context_colour(cell_middle_percent),
            };
            Span::styled(METER_CELL, Style::new().fg(colour))
        })
        .collect();
    spans.push(Span::styled(
        METER_CELL.repeat(width - filled),
        Style::new().fg(Color::DarkGray),
    ));
    spans
}

/// Green at empty, yellow where the warning starts and red from where it turns critical.
fn blended_colour(percent: f64, palette: TerminalPalette) -> Color {
    if percent < WARNING_PERCENT {
        return mix(palette.green, palette.yellow, percent / WARNING_PERCENT);
    }
    let share_of_red = (percent - WARNING_PERCENT) / (CRITICAL_PERCENT - WARNING_PERCENT);
    mix(palette.yellow, palette.red, share_of_red.min(1.0))
}

fn mix(from: Rgb, to: Rgb, share: f64) -> Color {
    let channel = |from: u8, to: u8| {
        (f64::from(from) + (f64::from(to) - f64::from(from)) * share).round() as u8
    };
    Color::Rgb(
        channel(from.red, to.red),
        channel(from.green, to.green),
        channel(from.blue, to.blue),
    )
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

    fn colours_of(spans: &[Span]) -> Vec<Option<Color>> {
        spans.iter().map(|span| span.style.fg).collect()
    }

    #[test]
    fn meter_fills_its_share_of_cells() {
        let spans = meter(50.0, 4, None);

        let empty_cells = spans.last().map(|span| span.content.as_ref());
        assert_eq!(Line::from(spans.clone()).to_string(), "■■■■");
        assert_eq!(empty_cells, Some("■■"));
    }

    #[test]
    fn a_full_meter_turns_yellow_at_70_and_red_at_85_percent_of_its_length() {
        let colours = colours_of(&meter(100.0, 20, None));

        assert_eq!(colours[..14], [Some(Color::Green); 14]);
        assert_eq!(colours[14..17], [Some(Color::Yellow); 3]);
        assert_eq!(colours[17..20], [Some(Color::Red); 3]);
    }

    #[test]
    fn a_meter_cell_keeps_its_colour_however_full_the_bar_is() {
        let partly_filled = colours_of(&meter(80.0, 10, None));
        let full = colours_of(&meter(100.0, 10, None));

        assert_eq!(partly_filled[..8], full[..8]);
    }

    #[test]
    fn a_meter_with_a_palette_blends_from_green_over_yellow_to_red() {
        let palette = TerminalPalette {
            green: Rgb {
                red: 0,
                green: 200,
                blue: 0,
            },
            yellow: Rgb {
                red: 200,
                green: 200,
                blue: 0,
            },
            red: Rgb {
                red: 200,
                green: 0,
                blue: 0,
            },
        };

        let colours = colours_of(&meter(100.0, 100, Some(palette)));

        assert_eq!(colours[0], Some(Color::Rgb(1, 200, 0)));
        assert_eq!(colours[34], Some(Color::Rgb(99, 200, 0)));
        assert_eq!(colours[77], Some(Color::Rgb(200, 100, 0)));
        assert_eq!(colours[99], Some(Color::Rgb(200, 0, 0)));
    }

    #[test]
    fn context_colour_warns_at_70_and_alerts_at_85_percent() {
        assert_eq!(context_colour(69.9), Color::Green);
        assert_eq!(context_colour(70.0), Color::Yellow);
        assert_eq!(context_colour(84.9), Color::Yellow);
        assert_eq!(context_colour(85.0), Color::Red);
    }
}
