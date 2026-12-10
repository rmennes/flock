pub(crate) const TRUNCATION_MARKER: char = '…';

/// Display text that stops growing at a byte limit and then ends in [`TRUNCATION_MARKER`].
/// Control characters are dropped, except newlines; a tab becomes a space.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CappedText {
    text: String,
    max_bytes: usize,
    is_truncated: bool,
}

impl CappedText {
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            text: String::new(),
            max_bytes,
            is_truncated: false,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) fn is_truncated(&self) -> bool {
        self.is_truncated
    }

    pub(crate) fn push_str(&mut self, addition: &str) {
        if self.is_truncated {
            return;
        }
        let budget = self.max_bytes.saturating_sub(TRUNCATION_MARKER.len_utf8());
        for character in addition.chars().filter_map(displayable) {
            if self.text.len() + character.len_utf8() > budget {
                if self.max_bytes >= TRUNCATION_MARKER.len_utf8() {
                    self.text.push(TRUNCATION_MARKER);
                }
                self.is_truncated = true;
                return;
            }
            self.text.push(character);
        }
    }
}

fn displayable(character: char) -> Option<char> {
    match character {
        '\n' => Some('\n'),
        '\t' => Some(' '),
        _ if character.is_control() => None,
        _ => Some(character),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_newlines_and_drops_other_control_characters() {
        let mut text = CappedText::new(100);

        text.push_str("red\x1b[31m\tline\r\nnext\x07");

        assert_eq!(text.as_str(), "red[31m line\nnext");
    }

    #[test]
    fn a_limit_smaller_than_the_marker_yields_empty_truncated_text() {
        let mut text = CappedText::new(2);

        text.push_str("abc");

        assert_eq!(text.as_str(), "");
        assert!(text.is_truncated());
    }

    #[test]
    fn stops_at_the_byte_limit_with_a_marker_and_ignores_later_text() {
        let mut text = CappedText::new(10);

        text.push_str("ééééééé");
        text.push_str("more");

        assert_eq!(text.as_str(), "ééé…");
        assert!(text.as_str().len() <= 10);
    }
}
