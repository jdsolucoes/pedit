//! Simple terminal editor for short text, such as Git commit messages.

pub mod buffer;
pub mod completer;
pub mod editor;
pub mod file;
pub mod git;

use std::io::{self, Write};
use std::path::Path;

use crate::completer::GitCompleter;
use crate::editor::{EditorOutcome, run_editor};
use crate::file::{read_initial_message, write_message};
use crate::git::{GitProvider, SystemGit};

/// Executes the `pedit` CLI logic with injectable editor and output streams.
///
/// Returns an OS exit code (`0` on success or clean quit, `1` on usage error).
pub fn run_cli<W, F>(args: &[String], stdout: &mut W, mut edit_fn: F) -> io::Result<u8>
where
    W: Write,
    F: FnMut(&str) -> io::Result<EditorOutcome>,
{
    let Some(command) = args.first() else {
        writeln!(stdout, "git config --global core.editor pedit")?;
        return Ok(1);
    };

    let Some(target) = args.get(1..).and_then(|rest| rest.last()) else {
        writeln!(stdout, "git config --global core.editor {command}")?;
        return Ok(1);
    };

    let target_path = Path::new(target);
    if !target_path.exists() {
        writeln!(stdout, "git config --global core.editor {command}")?;
        return Ok(1);
    }

    let default_message = read_initial_message(target_path)?;
    match edit_fn(&default_message)? {
        EditorOutcome::Accepted(message) => {
            write_message(target_path, &message)?;
            Ok(0)
        }
        EditorOutcome::Quit => Ok(0),
    }
}

/// Runs `pedit` using the real Git provider and interactive terminal editor.
pub fn run_default_cli(args: &[String]) -> io::Result<u8> {
    let mut stdout = io::stdout();
    let git = SystemGit;
    run_cli(args, &mut stdout, |default_message| {
        let branch = git.current_branch();
        let completer = Box::new(GitCompleter::from_provider(&git));
        run_editor(default_message, branch, completer)
    })
}
