//! UTF-8 safe multiline text buffer for the interactive editor.

use unicode_width::UnicodeWidthStr;

/// Multiline editable text buffer with a character-indexed cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBuffer {
    lines: Vec<String>,
    row: usize,
    col: usize,
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::from_text("")
    }
}

impl TextBuffer {
    /// Creates a buffer initialized with `text`, placing the cursor at the end.
    pub fn from_text(text: &str) -> Self {
        let lines: Vec<String> = if text.is_empty() {
            vec![String::new()]
        } else {
            text.split('\n')
                .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
                .collect()
        };
        let row = lines.len().saturating_sub(1);
        let col = lines[row].chars().count();
        Self { lines, row, col }
    }

    /// Returns all lines in the buffer.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Returns the current cursor row (0-indexed).
    pub fn row(&self) -> usize {
        self.row
    }

    /// Returns the current cursor column in Unicode scalar values (0-indexed).
    pub fn col(&self) -> usize {
        self.col
    }

    /// Joins all lines with `\n`.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// Returns the slice of the current line strictly before the cursor.
    pub fn line_before_cursor(&self) -> &str {
        let line = &self.lines[self.row];
        let byte_idx = char_to_byte_idx(line, self.col);
        &line[..byte_idx]
    }

    /// Returns the display column width of the text before the cursor on the current line.
    pub fn cursor_display_col(&self) -> usize {
        UnicodeWidthStr::width(self.line_before_cursor())
    }

    /// Inserts a single character at the cursor and advances the cursor.
    pub fn insert_char(&mut self, ch: char) {
        let line = &mut self.lines[self.row];
        let byte_idx = char_to_byte_idx(line, self.col);
        line.insert(byte_idx, ch);
        self.col += 1;
    }

    /// Inserts an arbitrary string (which may contain newlines) at the cursor.
    pub fn insert_str(&mut self, s: &str) {
        for ch in s.chars() {
            if ch == '\n' {
                self.insert_newline();
            } else if ch != '\r' {
                self.insert_char(ch);
            }
        }
    }

    /// Splits the current line at the cursor and moves to the start of the new line.
    pub fn insert_newline(&mut self) {
        let line = &mut self.lines[self.row];
        let byte_idx = char_to_byte_idx(line, self.col);
        let tail = line.split_off(byte_idx);
        self.row += 1;
        self.col = 0;
        self.lines.insert(self.row, tail);
    }

    /// Deletes the character before the cursor, or joins with the previous line at column 0.
    pub fn backspace(&mut self) {
        if self.col > 0 {
            let line = &mut self.lines[self.row];
            let end = char_to_byte_idx(line, self.col);
            let start = char_to_byte_idx(line, self.col - 1);
            line.replace_range(start..end, "");
            self.col -= 1;
        } else if self.row > 0 {
            let current = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.lines[self.row].chars().count();
            self.lines[self.row].push_str(&current);
        }
    }

    /// Deletes the character under the cursor, or joins with the next line at end of line.
    pub fn delete(&mut self) {
        let line_len = self.lines[self.row].chars().count();
        if self.col < line_len {
            let line = &mut self.lines[self.row];
            let start = char_to_byte_idx(line, self.col);
            let end = char_to_byte_idx(line, self.col + 1);
            line.replace_range(start..end, "");
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    /// Deletes the word immediately preceding the cursor on the current line.
    pub fn delete_word_backward(&mut self) {
        if self.col == 0 {
            self.backspace();
            return;
        }
        let line = &mut self.lines[self.row];
        let chars: Vec<char> = line.chars().collect();
        let mut new_col = self.col;
        while new_col > 0 && chars[new_col - 1].is_whitespace() {
            new_col -= 1;
        }
        while new_col > 0 && !chars[new_col - 1].is_whitespace() {
            new_col -= 1;
        }
        let start = char_to_byte_idx(line, new_col);
        let end = char_to_byte_idx(line, self.col);
        line.replace_range(start..end, "");
        self.col = new_col;
    }

    /// Deletes from the cursor to the end of the current line.
    pub fn kill_to_end_of_line(&mut self) {
        let line = &mut self.lines[self.row];
        let start = char_to_byte_idx(line, self.col);
        line.truncate(start);
    }

    /// Deletes from the start of the current line up to the cursor.
    pub fn kill_to_start_of_line(&mut self) {
        let line = &mut self.lines[self.row];
        let end = char_to_byte_idx(line, self.col);
        line.replace_range(..end, "");
        self.col = 0;
    }

    /// Replaces `char_count` characters immediately before the cursor with `replacement`.
    pub fn replace_before_cursor(&mut self, char_count: usize, replacement: &str) {
        let start_col = self.col.saturating_sub(char_count);
        let line = &mut self.lines[self.row];
        let start_byte = char_to_byte_idx(line, start_col);
        let end_byte = char_to_byte_idx(line, self.col);
        line.replace_range(start_byte..end_byte, replacement);
        self.col = start_col + replacement.chars().count();
    }

    /// Moves cursor one character left, wrapping to the end of the previous line.
    pub fn move_left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.lines[self.row].chars().count();
        }
    }

    /// Moves cursor one character right, wrapping to the start of the next line.
    pub fn move_right(&mut self) {
        let line_len = self.lines[self.row].chars().count();
        if self.col < line_len {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    /// Moves cursor one line up, clamping column to the target line length.
    pub fn move_up(&mut self) {
        if self.row > 0 {
            self.row -= 1;
            self.col = self.col.min(self.lines[self.row].chars().count());
        }
    }

    /// Moves cursor one line down, clamping column to the target line length.
    pub fn move_down(&mut self) {
        if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = self.col.min(self.lines[self.row].chars().count());
        }
    }

    /// Moves cursor to the start of the current line.
    pub fn move_home(&mut self) {
        self.col = 0;
    }

    /// Moves cursor to the end of the current line.
    pub fn move_end(&mut self) {
        self.col = self.lines[self.row].chars().count();
    }

    /// Moves cursor left by one word boundary on the current line.
    pub fn move_word_left(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let mut col = self.col;
        while col > 0 && chars[col - 1].is_whitespace() {
            col -= 1;
        }
        while col > 0 && !chars[col - 1].is_whitespace() {
            col -= 1;
        }
        self.col = col;
    }

    /// Moves cursor right by one word boundary on the current line.
    pub fn move_word_right(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let len = chars.len();
        let mut col = self.col;
        while col < len && !chars[col].is_whitespace() {
            col += 1;
        }
        while col < len && chars[col].is_whitespace() {
            col += 1;
        }
        self.col = col;
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map_or(s.len(), |(byte_idx, _)| byte_idx)
}
