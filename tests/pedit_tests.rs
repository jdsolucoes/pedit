//! Unit and headless TUI tests for pedit.

use std::collections::BTreeMap;
use std::fs;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tempfile::tempdir;

use pedit::buffer::TextBuffer;
use pedit::completer::{Completer, GitCompleter, NoopCompleter};
use pedit::editor::{
    EditorApp, EditorOutcome, LoopControl, TITLE_PHRASES, random_title, title_for_index,
};
use pedit::file::{read_initial_message, write_message};
use pedit::git::{
    GitProvider, parse_authors, parse_branch, parse_modifications, parse_status_files,
};
use pedit::run_cli;

struct FakeGit {
    status: Vec<String>,
    branch: String,
    mods: BTreeMap<String, (String, String)>,
    authors: Vec<String>,
}

impl GitProvider for FakeGit {
    fn status_lines(&self) -> Vec<String> {
        self.status.clone()
    }

    fn current_branch(&self) -> String {
        self.branch.clone()
    }

    fn modifications(&self) -> BTreeMap<String, (String, String)> {
        self.mods.clone()
    }

    fn authors(&self) -> Vec<String> {
        self.authors.clone()
    }
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

fn render_buffer_text(terminal: &Terminal<TestBackend>) -> String {
    let buf = terminal.backend().buffer();
    let mut rows = Vec::new();
    for y in 0..buf.area.height {
        let mut row = String::new();
        for x in 0..buf.area.width {
            row.push_str(buf[(x, y)].symbol());
        }
        rows.push(row.trim_end().to_owned());
    }
    rows.join("\n")
}

#[test]
fn git_parsers_handle_normal_and_edge_cases() {
    assert_eq!(parse_branch(&["  port-rust ".to_owned()]), "port-rust");
    assert_eq!(parse_branch(&[]), "unknown");
    assert_eq!(parse_branch(&["   ".to_owned()]), "unknown");

    let status = vec![
        "M  src/main.rs".to_owned(),
        " M src/lib.rs".to_owned(),
        "A  added.rs".to_owned(),
        "R  old.rs -> new.rs".to_owned(),
        "?? untracked.rs".to_owned(),
        "x".to_owned(),
    ];
    assert_eq!(
        parse_status_files(&status),
        vec!["src/main.rs", "src/lib.rs", "added.rs", "old.rs to new.rs"]
    );

    let mods = parse_modifications(&[
        "10\t2\tsrc/main.rs".to_owned(),
        "5\t0\tREADME.md".to_owned(),
        "malformed".to_owned(),
    ]);
    assert_eq!(
        mods.get("src/main.rs"),
        Some(&("10".to_owned(), "2".to_owned()))
    );
    assert_eq!(
        mods.get("README.md"),
        Some(&("5".to_owned(), "0".to_owned()))
    );
    assert_eq!(mods.len(), 2);

    let authors = parse_authors(&[
        "Zed".to_owned(),
        "  Alice ".to_owned(),
        "Alice".to_owned(),
        "  ".to_owned(),
    ]);
    assert_eq!(authors, vec!["Alice", "Zed"]);
}

#[test]
fn git_completer_completes_files_and_authors() {
    let mut mods = BTreeMap::new();
    mods.insert("src/main.rs".to_owned(), ("12".to_owned(), "3".to_owned()));
    let git = FakeGit {
        status: vec![
            "M  src/main.rs".to_owned(),
            "A  added.rs".to_owned(),
            "R  old.rs -> new.rs".to_owned(),
            "?? untracked.rs".to_owned(),
        ],
        branch: "port-rust".to_owned(),
        mods,
        authors: vec!["Alice".to_owned(), "Álex".to_owned(), "Zed".to_owned()],
    };

    let completer = GitCompleter::from_provider(&git);
    assert_eq!(
        completer.files(),
        &["src/main.rs", "added.rs", "old.rs to new.rs"]
    );
    assert_eq!(completer.authors(), &["Alice", "Álex", "Zed"]);

    let file_matches = completer.completions("fix f:src");
    assert_eq!(file_matches.len(), 1);
    assert_eq!(file_matches[0].text, "src/main.rs");
    assert_eq!(file_matches[0].replace_chars, 5);
    assert_eq!(file_matches[0].meta, "12 insertions(+), 3 deletions(-)");

    let added_matches = completer.completions("f:add");
    assert_eq!(added_matches.len(), 1);
    assert_eq!(added_matches[0].text, "added.rs");
    assert_eq!(added_matches[0].meta, "");

    let utf8_author_matches = completer.completions("cc @Ál");
    assert_eq!(utf8_author_matches.len(), 1);
    assert_eq!(utf8_author_matches[0].text, "Álex");
    assert_eq!(utf8_author_matches[0].replace_chars, 3);

    assert!(completer.completions("plain text").is_empty());
}

#[test]
fn text_buffer_supports_utf8_and_multiline_editing() {
    let mut buf = TextBuffer::from_text("Olá\nmundo");
    assert_eq!(buf.row(), 1);
    assert_eq!(buf.col(), 5);

    buf.insert_char('!');
    assert_eq!(buf.text(), "Olá\nmundo!");

    buf.move_up();
    buf.move_end();
    buf.insert_str(" sensação");
    assert_eq!(buf.text(), "Olá sensação\nmundo!");

    buf.delete_word_backward();
    assert_eq!(buf.text(), "Olá \nmundo!");

    buf.backspace();
    buf.backspace();
    assert_eq!(buf.text(), "Ol\nmundo!");

    buf.move_down();
    buf.move_home();
    buf.backspace();
    assert_eq!(buf.text(), "Olmundo!");
}

#[test]
fn file_helpers_filter_comments_and_preserve_utf8() {
    let dir = tempdir().expect("tempdir");
    let commit_file = dir.path().join("COMMIT_EDITMSG");
    fs::write(
        &commit_file,
        "\n  Fix encoding, é, sensação!  \n# Please enter the commit message\n\nBody\n",
    )
    .expect("write fixture");

    let initial = read_initial_message(&commit_file).expect("read initial");
    assert_eq!(initial, "Fix encoding, é, sensação!\nBody");

    write_message(&commit_file, "Novo título\nCorpo").expect("write message");
    assert_eq!(
        fs::read_to_string(&commit_file).expect("read back"),
        "Novo título\nCorpo"
    );
}

#[test]
fn title_helpers_use_known_phrases() {
    let title = random_title();
    let suffix = title.strip_prefix("Pedit! ").expect("Pedit! prefix");
    assert!(TITLE_PHRASES.contains(&suffix));

    let fixed = title_for_index(0);
    assert_eq!(fixed, format!("Pedit! {}", TITLE_PHRASES[0]));
}

#[test]
fn editor_accepts_utf8_via_esc_enter_only() {
    let mut app = EditorApp::new(
        "",
        "port-rust".to_owned(),
        Box::new(NoopCompleter),
        Box::new(|| "20/12/2026 16:30".to_owned()),
    );

    for ch in "Olá mundo".chars() {
        assert_eq!(
            app.handle_key(key(KeyCode::Char(ch))),
            LoopControl::Continue
        );
    }
    assert_eq!(app.handle_key(alt(KeyCode::Enter)), LoopControl::Continue);
    assert_eq!(app.handle_key(key(KeyCode::Esc)), LoopControl::Continue);
    assert_eq!(app.handle_key(key(KeyCode::Enter)), LoopControl::Accept);
    assert_eq!(app.text(), "Olá mundo");
}

#[test]
fn editor_requires_double_ctrl_c_or_ctrl_d_to_quit() {
    for quit_char in ['c', 'd'] {
        let mut app = EditorApp::new(
            "",
            "main".to_owned(),
            Box::new(NoopCompleter),
            Box::new(|| "20/12/2026 16:30".to_owned()),
        );
        assert_eq!(app.handle_key(ctrl(quit_char)), LoopControl::Continue);
        assert!(app.state.confirm_quit);
        assert_eq!(app.handle_key(ctrl(quit_char)), LoopControl::Quit);
    }
}

#[test]
fn editor_git_push_and_toolbar_states() {
    let mut app = EditorApp::new(
        "",
        "feature-x".to_owned(),
        Box::new(NoopCompleter),
        Box::new(|| "20/12/2026 16:30".to_owned()),
    );

    let (default_line, _) = app.toolbar_line();
    let default_str = default_line.to_string();
    assert!(default_str.contains("Press [Esc] followed by [Enter]"));
    assert!(!default_str.contains("Meta+Enter"));
    assert!(default_str.contains("20/12/2026 16:30"));

    assert_eq!(app.handle_key(ctrl('c')), LoopControl::Continue);
    let (quit_line, _) = app.toolbar_line();
    assert_eq!(
        quit_line.to_string(),
        "Are you sure that you want to quit? press again"
    );

    assert_eq!(app.handle_key(ctrl('g')), LoopControl::Continue);
    assert!(!app.state.confirm_quit);
    assert!(app.state.show_git);
    let (git_line, _) = app.toolbar_line();
    assert_eq!(git_line.to_string(), "GIT Branch: feature-x");
    assert!(!app.state.show_git);

    assert_eq!(app.handle_key(ctrl('p')), LoopControl::Continue);
    assert!(app.state.push_after);
    let (push_line, _) = app.toolbar_line();
    assert_eq!(
        push_line.to_string(),
        "GIT Branch: feature-x Pushing after commit"
    );
}

#[test]
fn editor_completion_selection_and_shell_prompt() {
    let mut mods = BTreeMap::new();
    mods.insert("src/main.rs".to_owned(), ("8".to_owned(), "1".to_owned()));
    let git = FakeGit {
        status: vec!["M  src/main.rs".to_owned(), "A  src/lib.rs".to_owned()],
        branch: "port-rust".to_owned(),
        mods,
        authors: vec!["Alice".to_owned()],
    };

    let mut app = EditorApp::new(
        "",
        "port-rust".to_owned(),
        Box::new(GitCompleter::from_provider(&git)),
        Box::new(|| "20/12/2026 16:30".to_owned()),
    );

    for ch in "fix f:src/m".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    assert_eq!(app.completions().len(), 1);
    assert_eq!(app.completions()[0].text, "src/main.rs");

    app.handle_key(key(KeyCode::Tab));
    assert_eq!(app.selected_completion(), Some(0));

    // Render into TestBackend while completion popup is open to verify UI output.
    let backend = TestBackend::new(90, 10);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    terminal.draw(|frame| app.render(frame)).expect("draw");
    let rendered = render_buffer_text(&terminal);
    assert!(rendered.contains(">> fix f:src/m"));
    assert!(rendered.contains("src/main.rs"));
    assert!(rendered.contains("8 insertions(+), 1 deletions(-)"));
    assert!(rendered.contains("20/12/2026 16:30"));

    // Accepting the selected completion replaces the `f:src/m` token.
    assert_eq!(app.handle_key(key(KeyCode::Enter)), LoopControl::Continue);
    assert_eq!(app.text(), "fix src/main.rs");
    assert!(app.completions().is_empty());

    // Meta+! opens the shell prompt and submits on Enter.
    assert_eq!(
        app.handle_key(alt(KeyCode::Char('!'))),
        LoopControl::Continue
    );
    assert!(app.state.shell_prompt.is_some());
    for ch in "git status".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    assert_eq!(
        app.handle_key(key(KeyCode::Enter)),
        LoopControl::RunShell("git status".to_owned())
    );
    assert!(app.state.shell_prompt.is_none());
}

#[test]
fn cli_prints_git_config_when_missing_args_or_file() {
    let mut out = Vec::new();
    let code = run_cli(&["pedit".to_owned()], &mut out, |_| {
        panic!("editor should not run")
    })
    .expect("run_cli");
    assert_eq!(code, 1);
    assert_eq!(
        String::from_utf8(out).expect("utf8").trim(),
        "git config --global core.editor pedit"
    );

    let dir = tempdir().expect("tempdir");
    let missing = dir.path().join("does-not-exist");
    let mut out = Vec::new();
    let code = run_cli(
        &["pedit".to_owned(), missing.to_string_lossy().into_owned()],
        &mut out,
        |_| panic!("editor should not run"),
    )
    .expect("run_cli");
    assert_eq!(code, 1);
    assert_eq!(
        String::from_utf8(out).expect("utf8").trim(),
        "git config --global core.editor pedit"
    );
}

#[test]
fn cli_reads_writes_and_preserves_file_on_quit() {
    let dir = tempdir().expect("tempdir");
    let commit_file = dir.path().join("COMMIT_EDITMSG");
    fs::write(&commit_file, "Initial line\n# Comment\n").expect("write");

    let mut captured_default = String::new();
    let mut out = Vec::new();
    let code = run_cli(
        &[
            "pedit".to_owned(),
            commit_file.to_string_lossy().into_owned(),
        ],
        &mut out,
        |default| {
            captured_default = default.to_owned();
            Ok(EditorOutcome::Accepted(format!(
                "{default}\nUpdated: sensação!"
            )))
        },
    )
    .expect("run_cli");

    assert_eq!(code, 0);
    assert_eq!(captured_default, "Initial line");
    assert_eq!(
        fs::read_to_string(&commit_file).expect("read"),
        "Initial line\nUpdated: sensação!"
    );

    let original = "Keep me\n# Comment\n";
    fs::write(&commit_file, original).expect("write");
    let code = run_cli(
        &[
            "pedit".to_owned(),
            commit_file.to_string_lossy().into_owned(),
        ],
        &mut out,
        |_| Ok(EditorOutcome::Quit),
    )
    .expect("run_cli");

    assert_eq!(code, 0);
    assert_eq!(fs::read_to_string(&commit_file).expect("read"), original);
}
