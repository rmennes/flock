use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The editable text of the search bar, with a cursor that always sits on a char boundary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryInput {
    text: String,
    cursor_byte: usize,
}

impl QueryInput {
    /// An input holding `text` with the cursor after it.
    pub fn with_text(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            cursor_byte: text.len(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Number of chars before the cursor, for placing the terminal cursor after the prompt.
    pub fn cursor(&self) -> usize {
        self.text[..self.cursor_byte].chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Applies an editing key. Keys that are not editing keys, such as Esc, Enter and the
    /// arrows Up and Down, are left for the caller to route before calling this.
    pub fn handle_key(&mut self, key: KeyEvent) {
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL);
        let is_chord = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('w') if is_control => self.delete_word(),
            KeyCode::Char('u') if is_control => self.clear(),
            KeyCode::Char('a') if is_control => self.move_to_start(),
            KeyCode::Char('e') if is_control => self.move_to_end(),
            KeyCode::Char(typed) if !is_chord => self.insert(typed),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete_forward(),
            KeyCode::Home => self.move_to_start(),
            KeyCode::End => self.move_to_end(),
            KeyCode::Left => self.move_left(),
            KeyCode::Right => self.move_right(),
            _ => {}
        }
    }

    pub fn insert(&mut self, typed: char) {
        self.text.insert(self.cursor_byte, typed);
        self.cursor_byte += typed.len_utf8();
    }

    pub fn backspace(&mut self) {
        let Some(previous) = self.previous_char_start() else {
            return;
        };
        self.text.replace_range(previous..self.cursor_byte, "");
        self.cursor_byte = previous;
    }

    pub fn delete_forward(&mut self) {
        let Some(next) = self.text[self.cursor_byte..].chars().next() else {
            return;
        };
        let char_end = self.cursor_byte + next.len_utf8();
        self.text.replace_range(self.cursor_byte..char_end, "");
    }

    /// Deletes the word before the cursor, like Ctrl-W in a shell.
    pub fn delete_word(&mut self) {
        let word_start = self.text[..self.cursor_byte]
            .trim_end()
            .char_indices()
            .rev()
            .find(|(_, candidate)| candidate.is_whitespace())
            .map_or(0, |(start, space)| start + space.len_utf8());
        self.text.replace_range(word_start..self.cursor_byte, "");
        self.cursor_byte = word_start;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor_byte = 0;
    }

    pub fn move_left(&mut self) {
        if let Some(previous) = self.previous_char_start() {
            self.cursor_byte = previous;
        }
    }

    pub fn move_right(&mut self) {
        if let Some(next) = self.text[self.cursor_byte..].chars().next() {
            self.cursor_byte += next.len_utf8();
        }
    }

    pub fn move_to_start(&mut self) {
        self.cursor_byte = 0;
    }

    pub fn move_to_end(&mut self) {
        self.cursor_byte = self.text.len();
    }

    fn previous_char_start(&self) -> Option<usize> {
        self.text[..self.cursor_byte]
            .char_indices()
            .next_back()
            .map(|(start, _)| start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_with(text: &str) -> QueryInput {
        QueryInput::with_text(text)
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(letter: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL)
    }

    #[test]
    fn typing_appends_and_moves_cursor_to_end() {
        let mut input = QueryInput::default();

        input.handle_key(press(KeyCode::Char('f')));
        input.handle_key(KeyEvent::new(KeyCode::Char('L'), KeyModifiers::SHIFT));

        assert_eq!(input.text(), "fL");
        assert_eq!(input.cursor(), 2);
    }

    #[test]
    fn typing_inserts_at_cursor() {
        let mut input = input_with("flck");
        input.handle_key(press(KeyCode::Left));
        input.handle_key(press(KeyCode::Left));

        input.handle_key(press(KeyCode::Char('o')));

        assert_eq!(input.text(), "flock");
        assert_eq!(input.cursor(), 3);
    }

    #[test]
    fn backspace_removes_char_before_cursor() {
        let mut input = input_with("café");

        input.handle_key(press(KeyCode::Backspace));

        assert_eq!(input.text(), "caf");
        assert_eq!(input.cursor(), 3);
    }

    #[test]
    fn backspace_at_start_does_nothing() {
        let mut input = input_with("ab");
        input.handle_key(press(KeyCode::Left));
        input.handle_key(press(KeyCode::Left));

        input.handle_key(press(KeyCode::Backspace));

        assert_eq!(input.text(), "ab");
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn ctrl_w_deletes_previous_word_and_trailing_space() {
        let mut input = input_with("flock main  ");

        input.handle_key(ctrl('w'));

        assert_eq!(input.text(), "flock ");
        assert_eq!(input.cursor(), 6);
    }

    #[test]
    fn ctrl_w_keeps_text_after_cursor() {
        let mut input = input_with("flock main");
        (0..4).for_each(|_| input.handle_key(press(KeyCode::Left)));

        input.handle_key(ctrl('w'));

        assert_eq!(input.text(), "main");
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn ctrl_u_clears_the_query() {
        let mut input = input_with("flock main");

        input.handle_key(ctrl('u'));

        assert!(input.is_empty());
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn cursor_stops_at_both_ends() {
        let mut input = input_with("añ");

        input.handle_key(press(KeyCode::Right));
        assert_eq!(input.cursor(), 2);

        (0..3).for_each(|_| input.handle_key(press(KeyCode::Left)));
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn delete_removes_the_char_under_the_cursor() {
        let mut input = input_with("café");
        input.handle_key(press(KeyCode::Left));
        input.handle_key(press(KeyCode::Left));

        input.handle_key(press(KeyCode::Delete));

        assert_eq!(input.text(), "caé");
        assert_eq!(input.cursor(), 2);
    }

    #[test]
    fn delete_at_the_end_does_nothing() {
        let mut input = input_with("ab");

        input.handle_key(press(KeyCode::Delete));

        assert_eq!(input.text(), "ab");
        assert_eq!(input.cursor(), 2);
    }

    #[test]
    fn home_and_ctrl_a_move_to_the_start() {
        for key in [press(KeyCode::Home), ctrl('a')] {
            let mut input = input_with("flock");

            input.handle_key(key);

            assert_eq!(input.text(), "flock");
            assert_eq!(input.cursor(), 0);
        }
    }

    #[test]
    fn end_and_ctrl_e_move_to_the_end() {
        for key in [press(KeyCode::End), ctrl('e')] {
            let mut input = input_with("añb");
            (0..2).for_each(|_| input.handle_key(press(KeyCode::Left)));

            input.handle_key(key);

            assert_eq!(input.cursor(), 3);
        }
    }

    #[test]
    fn other_control_chords_are_not_typed() {
        let mut input = QueryInput::default();

        input.handle_key(ctrl('x'));

        assert!(input.is_empty());
    }
}
