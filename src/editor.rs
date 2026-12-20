//! Interactive inline terminal editor powered by `ratatui` and `crossterm`.

use std::io::{self, Write};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::Local;
use crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{self, SetTitle};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use unicode_width::UnicodeWidthStr;

use crate::buffer::TextBuffer;
use crate::completer::{Completer, CompletionItem};

/// Randomized phrases displayed in the terminal title bar.
pub const TITLE_PHRASES: &[&str] = &[
    "Drink a lot of fluids",
    "Remember to take breaks",
    "50 chars per line at most",
    "Less is more",
    "Press CTRL+G to view GIT info",
    "Press META+! to run system commands",
    "Write f: to view modified files",
    "Write @ to view authors names",
];

const TOOLBAR_HINT: &str = "Press [Esc] followed by [Enter] to accept input. ";
const PROMPT_PREFIX: &str = ">> ";
const CONTINUATION_PREFIX: &str = "   ";
const PROMPT_WIDTH: usize = 3;
const INLINE_VIEWPORT_HEIGHT: u16 = 10;

const TOOLBAR_BG: Color = Color::Rgb(0x33, 0x33, 0x33);
const TOOLBAR_FG: Color = Color::White;
const SCM_FG: Color = Color::Rgb(0xff, 0x1a, 0x00);
const QUIT_BG: Color = Color::Rgb(0xff, 0x00, 0x00);
const COMPLETION_BG: Color = Color::Rgb(0x26, 0x26, 0x26);
const COMPLETION_SELECTED_BG: Color = Color::Rgb(0x55, 0x55, 0x55);

/// Result of running an interactive editor session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorOutcome {
    /// User accepted the edited message.
    Accepted(String),
    /// User aborted editing without saving.
    Quit,
}

/// Action returned by [`EditorApp::handle_key`] to drive the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopControl {
    /// Keep reading events.
    Continue,
    /// Accept the current buffer contents and exit.
    Accept,
    /// Abort without saving and exit.
    Quit,
    /// Temporarily suspend the TUI and run a shell command.
    RunShell(String),
}

/// Mutable UI state for a single pedit session.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EditorState {
    /// True after the first `Ctrl+C` / `Ctrl+D`, awaiting confirmation.
    pub confirm_quit: bool,
    /// True after `Ctrl+G`; displays the Git branch once in the toolbar.
    pub show_git: bool,
    /// True after `Ctrl+P`; displays the push-after indicator in the toolbar.
    pub push_after: bool,
    /// True after pressing `Esc`, enabling `Esc` + `Enter` and `Esc` + `!`.
    pub pending_esc: bool,
    /// Active `Meta+!` shell command input, if open.
    pub shell_prompt: Option<String>,
}

/// Returns a deterministic terminal title for a given phrase index.
pub fn title_for_index(index: usize) -> String {
    let phrase = TITLE_PHRASES[index % TITLE_PHRASES.len()];
    format!("Pedit! {phrase}")
}

/// Returns a randomized terminal title string prefixed with `"Pedit! "`.
pub fn random_title() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0);
    let seed = nanos ^ (std::process::id() as usize);
    title_for_index(seed)
}

/// Default local timestamp formatter matching `pedit`'s `DD/MM/YYYY HH:MM` format.
pub fn current_timestamp() -> String {
    Local::now().format("%d/%m/%Y %H:%M").to_string()
}

/// Stateful TUI editor application (backend-agnostic for headless testing).
pub struct EditorApp {
    /// Multiline text buffer.
    pub buffer: TextBuffer,
    /// UI state flags.
    pub state: EditorState,
    branch: String,
    completer: Box<dyn Completer>,
    clock: Box<dyn Fn() -> String>,
    completions: Vec<CompletionItem>,
    selected_completion: Option<usize>,
    scroll_offset: usize,
}

impl EditorApp {
    /// Creates a new [`EditorApp`] with pre-populated text, branch name, and completer.
    pub fn new(
        default_text: &str,
        branch: String,
        completer: Box<dyn Completer>,
        clock: Box<dyn Fn() -> String>,
    ) -> Self {
        Self {
            buffer: TextBuffer::from_text(default_text),
            state: EditorState::default(),
            branch,
            completer,
            clock,
            completions: Vec::new(),
            selected_completion: None,
            scroll_offset: 0,
        }
    }

    /// Returns the currently visible completion items.
    pub fn completions(&self) -> &[CompletionItem] {
        &self.completions
    }

    /// Returns the index of the currently highlighted completion, if any.
    pub fn selected_completion(&self) -> Option<usize> {
        self.selected_completion
    }

    /// Returns the full text currently in the editor buffer.
    pub fn text(&self) -> String {
        self.buffer.text()
    }

    /// Handles a bracketed paste event.
    pub fn handle_paste(&mut self, text: &str) {
        self.state.confirm_quit = false;
        self.state.pending_esc = false;
        if let Some(cmd) = self.state.shell_prompt.as_mut() {
            cmd.push_str(text.trim_end_matches(['\r', '\n']));
            return;
        }
        self.buffer.insert_str(text);
        self.refresh_completions();
    }

    /// Processes a single key event and returns the resulting [`LoopControl`].
    pub fn handle_key(&mut self, key: KeyEvent) -> LoopControl {
        if key.kind == KeyEventKind::Release {
            return LoopControl::Continue;
        }

        if self.state.shell_prompt.is_some() {
            return self.handle_shell_prompt_key(key);
        }

        if self.state.pending_esc {
            self.state.pending_esc = false;
            match (key.code, key.modifiers) {
                (KeyCode::Enter, KeyModifiers::NONE) => return LoopControl::Accept,
                (KeyCode::Char('!'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                    self.state.confirm_quit = false;
                    self.state.shell_prompt = Some(String::new());
                    return LoopControl::Continue;
                }
                (KeyCode::Char('b'), KeyModifiers::NONE) => {
                    self.buffer.move_word_left();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                (KeyCode::Char('f'), KeyModifiers::NONE) => {
                    self.buffer.move_word_right();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                (KeyCode::Backspace, KeyModifiers::NONE) => {
                    self.buffer.delete_word_backward();
                    self.refresh_completions();
                    return LoopControl::Continue;
                }
                _ => {}
            }
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c' | 'd') => {
                    if self.state.confirm_quit {
                        return LoopControl::Quit;
                    }
                    self.state.confirm_quit = true;
                    return LoopControl::Continue;
                }
                KeyCode::Char('g') => {
                    self.state.confirm_quit = false;
                    self.state.show_git = true;
                    return LoopControl::Continue;
                }
                KeyCode::Char('p') => {
                    self.state.confirm_quit = false;
                    self.state.push_after = true;
                    return LoopControl::Continue;
                }
                KeyCode::Char('a') => {
                    self.state.confirm_quit = false;
                    self.buffer.move_home();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Char('e') => {
                    self.state.confirm_quit = false;
                    self.buffer.move_end();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Char('b') => {
                    self.state.confirm_quit = false;
                    self.buffer.move_left();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Char('f') => {
                    self.state.confirm_quit = false;
                    self.buffer.move_right();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Char('k') => {
                    self.state.confirm_quit = false;
                    self.buffer.kill_to_end_of_line();
                    self.refresh_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Char('u') => {
                    self.state.confirm_quit = false;
                    self.buffer.kill_to_start_of_line();
                    self.refresh_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Char('w') => {
                    self.state.confirm_quit = false;
                    self.buffer.delete_word_backward();
                    self.refresh_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Left => {
                    self.state.confirm_quit = false;
                    self.buffer.move_word_left();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                KeyCode::Right => {
                    self.state.confirm_quit = false;
                    self.buffer.move_word_right();
                    self.clear_completions();
                    return LoopControl::Continue;
                }
                _ => return LoopControl::Continue,
            }
        }

        self.state.confirm_quit = false;

        if key.modifiers.contains(KeyModifiers::ALT) {
            match key.code {
                KeyCode::Char('!') => {
                    self.state.shell_prompt = Some(String::new());
                    return LoopControl::Continue;
                }
                KeyCode::Char('b') | KeyCode::Left => {
                    self.buffer.move_word_left();
                    self.clear_completions();
                }
                KeyCode::Char('f') | KeyCode::Right => {
                    self.buffer.move_word_right();
                    self.clear_completions();
                }
                KeyCode::Backspace => {
                    self.buffer.delete_word_backward();
                    self.refresh_completions();
                }
                _ => {}
            }
            return LoopControl::Continue;
        }

        match key.code {
            KeyCode::Esc => {
                if !self.completions.is_empty() {
                    self.clear_completions();
                } else {
                    self.state.pending_esc = true;
                }
            }
            KeyCode::Tab => {
                if self.completions.is_empty() {
                    self.refresh_completions();
                }
                if !self.completions.is_empty() {
                    self.selected_completion = Some(match self.selected_completion {
                        None => 0,
                        Some(idx) => (idx + 1) % self.completions.len(),
                    });
                }
            }
            KeyCode::BackTab => {
                if !self.completions.is_empty() {
                    let len = self.completions.len();
                    self.selected_completion = Some(match self.selected_completion {
                        None | Some(0) => len - 1,
                        Some(idx) => idx - 1,
                    });
                }
            }
            KeyCode::Enter => {
                if let Some(idx) = self.selected_completion
                    && let Some(item) = self.completions.get(idx).cloned()
                {
                    self.buffer
                        .replace_before_cursor(item.replace_chars, &item.text);
                    self.clear_completions();
                } else {
                    self.buffer.insert_newline();
                    self.refresh_completions();
                }
            }
            KeyCode::Backspace => {
                self.buffer.backspace();
                self.refresh_completions();
            }
            KeyCode::Delete => {
                self.buffer.delete();
                self.refresh_completions();
            }
            KeyCode::Left => {
                self.buffer.move_left();
                self.clear_completions();
            }
            KeyCode::Right => {
                self.buffer.move_right();
                self.clear_completions();
            }
            KeyCode::Up => {
                if !self.completions.is_empty() && self.selected_completion.is_some() {
                    let len = self.completions.len();
                    self.selected_completion =
                        self.selected_completion.map(|i| (i + len - 1) % len);
                } else {
                    self.buffer.move_up();
                    self.clear_completions();
                }
            }
            KeyCode::Down => {
                if !self.completions.is_empty() && self.selected_completion.is_some() {
                    let len = self.completions.len();
                    self.selected_completion = self.selected_completion.map(|i| (i + 1) % len);
                } else {
                    self.buffer.move_down();
                    self.clear_completions();
                }
            }
            KeyCode::Home => {
                self.buffer.move_home();
                self.clear_completions();
            }
            KeyCode::End => {
                self.buffer.move_end();
                self.clear_completions();
            }
            KeyCode::Char(ch) => {
                self.buffer.insert_char(ch);
                self.refresh_completions();
            }
            _ => {}
        }

        LoopControl::Continue
    }

    fn handle_shell_prompt_key(&mut self, key: KeyEvent) -> LoopControl {
        let is_ctrl_c =
            key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c'));
        if matches!(key.code, KeyCode::Esc) || is_ctrl_c {
            self.state.shell_prompt = None;
            return LoopControl::Continue;
        }

        match key.code {
            KeyCode::Enter => {
                let cmd = self.state.shell_prompt.take().unwrap_or_default();
                let trimmed = cmd.trim().to_owned();
                if trimmed.is_empty() {
                    LoopControl::Continue
                } else {
                    LoopControl::RunShell(trimmed)
                }
            }
            KeyCode::Backspace => {
                if let Some(cmd) = self.state.shell_prompt.as_mut() {
                    cmd.pop();
                }
                LoopControl::Continue
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if let Some(cmd) = self.state.shell_prompt.as_mut() {
                    cmd.push(ch);
                }
                LoopControl::Continue
            }
            _ => LoopControl::Continue,
        }
    }

    fn refresh_completions(&mut self) {
        self.completions = self.completer.completions(self.buffer.line_before_cursor());
        self.selected_completion = None;
    }

    fn clear_completions(&mut self) {
        self.completions.clear();
        self.selected_completion = None;
    }

    /// Builds the styled toolbar [`Line`] for the current [`EditorState`].
    pub fn toolbar_line(&mut self) -> (Line<'static>, Style) {
        let base_style = Style::default().fg(TOOLBAR_FG).bg(TOOLBAR_BG);
        if let Some(cmd) = &self.state.shell_prompt {
            let line = Line::from(vec![
                Span::styled("Shell command: ", base_style.add_modifier(Modifier::BOLD)),
                Span::styled(cmd.clone(), base_style),
            ]);
            return (line, base_style);
        }
        if self.state.confirm_quit {
            let quit_style = Style::default().fg(TOOLBAR_FG).bg(QUIT_BG);
            let line = Line::from(Span::styled(
                "Are you sure that you want to quit? press again",
                quit_style,
            ));
            return (line, quit_style);
        }
        if self.state.show_git {
            self.state.show_git = false;
            let scm_style = Style::default().fg(SCM_FG).bg(TOOLBAR_BG);
            let line = Line::from(vec![
                Span::styled("GIT Branch: ", base_style),
                Span::styled(self.branch.clone(), scm_style),
            ]);
            return (line, base_style);
        }
        if self.state.push_after {
            let scm_style = Style::default().fg(SCM_FG).bg(TOOLBAR_BG);
            let line = Line::from(vec![
                Span::styled("GIT Branch: ", base_style),
                Span::styled(self.branch.clone(), scm_style),
                Span::styled(" Pushing after commit", base_style),
            ]);
            return (line, base_style);
        }
        let now = (self.clock)();
        let line = Line::from(vec![
            Span::styled(TOOLBAR_HINT, base_style),
            Span::styled(now, base_style),
        ]);
        (line, base_style)
    }

    /// Renders the multiline editor, completion menu, and bottom toolbar into `frame`.
    pub fn render(&mut self, frame: &mut Frame) {
        let area = frame.area();
        if area.height == 0 || area.width == 0 {
            return;
        }

        let completion_rows = self.completion_area_height(area.height);
        let chunks = Layout::vertical([
            Constraint::Min(1),
            Constraint::Length(completion_rows),
            Constraint::Length(1),
        ])
        .split(area);

        let editor_area = chunks[0];
        let completion_area = chunks[1];
        let toolbar_area = chunks[2];

        self.render_editor(frame, editor_area);
        if completion_rows > 0 {
            self.render_completions(frame, completion_area);
        }
        self.render_toolbar(frame, toolbar_area);

        if let Some(cmd) = &self.state.shell_prompt {
            let prefix_width = UnicodeWidthStr::width("Shell command: ");
            let cmd_width = UnicodeWidthStr::width(cmd.as_str());
            let cursor_x = toolbar_area.x.saturating_add(
                u16::try_from(prefix_width + cmd_width)
                    .unwrap_or(u16::MAX)
                    .min(toolbar_area.width.saturating_sub(1)),
            );
            frame.set_cursor_position(Position::new(cursor_x, toolbar_area.y));
        } else {
            let visual_row = self.buffer.row().saturating_sub(self.scroll_offset);
            let cursor_x = editor_area.x.saturating_add(
                u16::try_from(PROMPT_WIDTH + self.buffer.cursor_display_col())
                    .unwrap_or(u16::MAX)
                    .min(editor_area.width.saturating_sub(1)),
            );
            let cursor_y = editor_area.y.saturating_add(
                u16::try_from(visual_row)
                    .unwrap_or(u16::MAX)
                    .min(editor_area.height.saturating_sub(1)),
            );
            frame.set_cursor_position(Position::new(cursor_x, cursor_y));
        }
    }

    fn completion_area_height(&self, total_height: u16) -> u16 {
        if self.completions.is_empty() || total_height < 3 {
            return 0;
        }
        let max_rows = total_height.saturating_sub(2).min(4);
        let has_meta = self.selected_meta().is_some();
        let needed = u16::try_from(self.completions.len().min(3))
            .unwrap_or(3)
            .saturating_add(u16::from(has_meta));
        needed.min(max_rows)
    }

    fn selected_meta(&self) -> Option<&str> {
        let idx = self.selected_completion.unwrap_or(0);
        self.completions
            .get(idx)
            .map(|item| item.meta.as_str())
            .filter(|meta| !meta.is_empty())
    }

    fn render_editor(&mut self, frame: &mut Frame, area: Rect) {
        let visible_height = usize::from(area.height.max(1));
        if self.buffer.row() < self.scroll_offset {
            self.scroll_offset = self.buffer.row();
        } else if self.buffer.row() >= self.scroll_offset + visible_height {
            self.scroll_offset = self.buffer.row() + 1 - visible_height;
        }

        let prompt_style = Style::default().add_modifier(Modifier::BOLD);
        let lines: Vec<Line<'_>> = self
            .buffer
            .lines()
            .iter()
            .enumerate()
            .skip(self.scroll_offset)
            .take(visible_height)
            .map(|(idx, line)| {
                let prefix = if idx == 0 {
                    PROMPT_PREFIX
                } else {
                    CONTINUATION_PREFIX
                };
                Line::from(vec![
                    Span::styled(prefix, prompt_style),
                    Span::raw(line.as_str()),
                ])
            })
            .collect();

        frame.render_widget(Paragraph::new(lines), area);
    }

    fn render_completions(&self, frame: &mut Frame, area: Rect) {
        if area.height == 0 || area.width == 0 || self.completions.is_empty() {
            return;
        }

        let meta = self.selected_meta();
        let list_rows = usize::from(if meta.is_some() && area.height > 1 {
            area.height - 1
        } else {
            area.height
        });

        let max_item_width = self
            .completions
            .iter()
            .map(|item| UnicodeWidthStr::width(item.text.as_str()))
            .max()
            .unwrap_or(1)
            .max(8);
        let col_width = (max_item_width + 2).min(usize::from(area.width).max(1));
        let num_cols = (usize::from(area.width) / col_width).max(1);

        let base_style = Style::default().fg(Color::White).bg(COMPLETION_BG);
        let selected_style = Style::default()
            .fg(Color::White)
            .bg(COMPLETION_SELECTED_BG)
            .add_modifier(Modifier::BOLD);

        let mut lines = Vec::with_capacity(usize::from(area.height));
        for row in 0..list_rows {
            let mut spans = Vec::new();
            for col in 0..num_cols {
                let idx = col * list_rows + row;
                if let Some(item) = self.completions.get(idx) {
                    let is_selected = self.selected_completion == Some(idx);
                    let style = if is_selected {
                        selected_style
                    } else {
                        base_style
                    };
                    let width = UnicodeWidthStr::width(item.text.as_str());
                    let pad = col_width.saturating_sub(width);
                    spans.push(Span::styled(
                        format!("{}{}", item.text, " ".repeat(pad)),
                        style,
                    ));
                }
            }
            lines.push(Line::from(spans));
        }

        if let Some(meta_text) = meta
            && area.height > 1
        {
            let meta_style = Style::default().fg(Color::Yellow).bg(COMPLETION_BG);
            lines.push(Line::from(Span::styled(
                format!(" {meta_text}"),
                meta_style,
            )));
        }

        frame.render_widget(Paragraph::new(lines).style(base_style), area);
    }

    fn render_toolbar(&mut self, frame: &mut Frame, area: Rect) {
        let (line, style) = self.toolbar_line();
        frame.render_widget(Paragraph::new(line).style(style), area);
    }
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter(title: &str) -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnableBracketedPaste, SetTitle(title))?;
        Ok(Self)
    }

    fn suspend(&self) -> io::Result<()> {
        let mut stdout = io::stdout();
        execute!(stdout, DisableBracketedPaste)?;
        terminal::disable_raw_mode()?;
        Ok(())
    }

    fn resume(&self, title: &str) -> io::Result<()> {
        terminal::enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(stdout, EnableBracketedPaste, SetTitle(title))?;
        Ok(())
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        let _ = execute!(stdout, DisableBracketedPaste, SetTitle(""));
        let _ = stdout.flush();
        let _ = terminal::disable_raw_mode();
    }
}

/// Runs the interactive terminal editor on stdout and returns the [`EditorOutcome`].
pub fn run_editor(
    default_text: &str,
    branch: String,
    completer: Box<dyn Completer>,
) -> io::Result<EditorOutcome> {
    let title = random_title();
    let guard = TerminalGuard::enter(&title)?;

    let term_height = terminal::size().map(|(_, h)| h).unwrap_or(24);
    let inline_height = INLINE_VIEWPORT_HEIGHT.min(term_height.max(3));

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::with_options(
        backend,
        TerminalOptions {
            viewport: Viewport::Inline(inline_height),
        },
    )?;

    let mut app = EditorApp::new(default_text, branch, completer, Box::new(current_timestamp));

    let outcome = loop {
        terminal.draw(|frame| app.render(frame))?;

        if !event::poll(Duration::from_secs(1))? {
            continue;
        }

        match event::read()? {
            Event::Key(key) => match app.handle_key(key) {
                LoopControl::Continue => {}
                LoopControl::Accept => break EditorOutcome::Accepted(app.text()),
                LoopControl::Quit => break EditorOutcome::Quit,
                LoopControl::RunShell(cmd) => {
                    terminal.clear()?;
                    guard.suspend()?;
                    let _ = run_shell_command(&cmd);
                    guard.resume(&title)?;
                }
            },
            Event::Paste(text) => app.handle_paste(&text),
            Event::Resize(_, _) => {}
            _ => {}
        }
    };

    terminal.clear()?;
    drop(guard);
    Ok(outcome)
}

fn run_shell_command(cmd: &str) -> io::Result<()> {
    #[cfg(windows)]
    let status = Command::new("cmd").args(["/C", cmd]).status();
    #[cfg(not(windows))]
    let status = Command::new("sh").args(["-c", cmd]).status();

    if let Err(err) = status {
        eprintln!("pedit: failed to run command: {err}");
    }
    Ok(())
}
