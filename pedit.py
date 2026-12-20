#!/usr/bin/env python3
"""Simple terminal editor for short text, such as Git commit messages."""

import random
import subprocess
import sys
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path

from prompt_toolkit import PromptSession
from prompt_toolkit.completion import CompleteEvent, Completer, Completion
from prompt_toolkit.document import Document
from prompt_toolkit.formatted_text import StyleAndTextTuples
from prompt_toolkit.key_binding import KeyBindings, KeyPressEvent
from prompt_toolkit.shortcuts import CompleteStyle
from prompt_toolkit.styles import Style

TOOLBAR_STYLE = Style.from_dict(
    {
        "bottom-toolbar": "noreverse #ffffff bg:#333333",
        "toolbar": "noreverse #ffffff bg:#333333",
        "scm": "noreverse #ff1a00 bg:#333333",
        "quit": "noreverse #ffffff bg:#ff0000",
    }
)

# Git commands
GIT_STATUS: tuple[str, ...] = ("git", "status", "--porcelain")
GIT_BRANCH: tuple[str, ...] = ("git", "rev-parse", "--abbrev-ref", "HEAD")
GIT_MODIFICATIONS: tuple[str, ...] = ("git", "--no-pager", "diff", "--numstat", "HEAD")
GIT_AUTHORS: tuple[str, ...] = ("git", "log", "--format=%aN")

TITLE_PHRASES: tuple[str, ...] = (
    "Drink a lot of fluids",
    "Remember to take breaks",
    "50 chars per line at most",
    "Less is more",
    "Press CTRL+G to view GIT info",
    "Press META+! to run system commands",
    "Write f: to view modified files",
    "Write @ to view authors names",
)


@dataclass
class EditorState:
    """Mutable UI state for a single pedit prompt session."""

    confirm_quit: bool = False
    show_git: bool = False
    push_after: bool = False


def create_key_bindings(state: EditorState) -> KeyBindings:
    """Build key bindings bound to the given editor state.

    Args:
        state: Session state updated by keyboard shortcuts.

    Returns:
        Configured prompt_toolkit KeyBindings instance.
    """
    bindings = KeyBindings()

    @bindings.add("c-c")
    @bindings.add("c-d")
    def _handle_quit(event: KeyPressEvent) -> None:
        if state.confirm_quit:
            event.app.exit(exception=SystemExit(0))
            return
        state.confirm_quit = True
        event.app.invalidate()

    @bindings.add("c-g")
    def _show_git(event: KeyPressEvent) -> None:
        state.confirm_quit = False
        state.show_git = True
        event.app.invalidate()

    @bindings.add("c-p")
    def _push_after(event: KeyPressEvent) -> None:
        state.confirm_quit = False
        state.push_after = True
        event.app.invalidate()

    return bindings


def git_it(cmd: Sequence[str]) -> list[str]:
    """Execute a Git command and return stripped non-empty output lines.

    Args:
        cmd: Command and arguments to execute.

    Returns:
        Non-empty output lines stripped of surrounding whitespace, or an empty
        list if Git is unavailable or exits with an error.
    """
    try:
        result = subprocess.run(
            cmd,
            check=True,
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
    except subprocess.CalledProcessError, FileNotFoundError:
        return []
    return [line.strip() for line in result.stdout.splitlines() if line.strip()]


def get_current_branch() -> str:
    """Return the current Git branch name for display in the toolbar.

    Returns:
        Active Git branch name, or ``"unknown"`` if unavailable.
    """
    branch_name = git_it(GIT_BRANCH)
    return branch_name[0] if branch_name else "unknown"


def get_modifications() -> dict[str, tuple[str, str]]:
    """Return line insertion and deletion counts keyed by modified file path.

    Returns:
        Mapping of relative file paths to ``(insertions, deletions)`` strings.
    """
    output: dict[str, tuple[str, str]] = {}
    for modification in git_it(GIT_MODIFICATIONS):
        parts = modification.split("\t", maxsplit=2)
        if len(parts) == 3:
            added, removed, filename = parts
            output[filename] = (added, removed)
    return output


def get_authors() -> set[str]:
    """Return the set of Git commit author names in the repository history.

    Returns:
        Unique commit author names.
    """
    return set(git_it(GIT_AUTHORS))


class GitCompleter(Completer):
    """Completer for modified Git files (``f:``) and commit authors (``@``)."""

    def __init__(self) -> None:
        """Initialize cached Git status files, diff stats, and authors."""
        super().__init__()
        self.files: list[str] = []
        self.modifications = get_modifications()
        self.authors = sorted(get_authors())
        for entry in git_it(GIT_STATUS):
            if entry.startswith(("M", "A")):
                # Modified or added file
                self.files.append(entry[2:].strip())
            elif entry.startswith("R"):
                # Renamed file
                self.files.append(entry[2:].replace("->", "to").strip())

    def get_files(self, current_word: str) -> Iterator[Completion]:
        """Yield file completions for a token prefixed with ``f:``.

        Args:
            current_word: Current whitespace-delimited token starting with ``f:``.

        Yields:
            Matching file Completion objects with diff stat metadata.
        """
        prefix = current_word[2:]
        for filename in self.files:
            if filename.startswith(prefix):
                meta_info = self.modifications.get(filename)
                if meta_info is not None:
                    added, removed = meta_info
                    meta_msg = f"{added} insertions(+), {removed} deletions(-)"
                else:
                    meta_msg = ""
                yield Completion(
                    filename,
                    start_position=-len(prefix) - 2,
                    display_meta=meta_msg,
                )

    def get_authors(self, current_word: str) -> Iterator[Completion]:
        """Yield author completions for a token prefixed with ``@``.

        Args:
            current_word: Current whitespace-delimited token starting with ``@``.

        Yields:
            Matching author Completion objects.
        """
        prefix = current_word[1:]
        for author in self.authors:
            if author.startswith(prefix):
                yield Completion(author, start_position=-len(prefix) - 1)

    def get_completions(
        self,
        document: Document,
        complete_event: CompleteEvent,
    ) -> Iterator[Completion]:
        """Yield completions when the current token starts with ``f:`` or ``@``.

        Args:
            document: Current prompt document.
            complete_event: Completion trigger event.

        Yields:
            Matching Completion objects.
        """
        current_word = document.current_line_before_cursor.split(" ")[-1]
        if current_word.startswith("f:"):
            yield from self.get_files(current_word)
        elif current_word.startswith("@"):
            yield from self.get_authors(current_word)


def get_toolbar(state: EditorState) -> StyleAndTextTuples:
    """Build formatted text fragments for the bottom toolbar.

    Args:
        state: Current editor UI state.

    Returns:
        List of ``(style, text)`` tuples for prompt_toolkit rendering.
    """
    toolbar_text = "Press [Meta+Enter] or [Esc] followed by [Enter] to accept input. "
    if state.confirm_quit:
        return [("class:quit", "Are you sure that you want to quit? press again")]
    if state.show_git:
        state.show_git = False
        return [
            ("class:toolbar", "GIT Branch: "),
            ("class:scm", get_current_branch()),
        ]
    if state.push_after:
        return [
            ("class:toolbar", "GIT Branch: "),
            ("class:scm", get_current_branch()),
            ("class:toolbar", " Pushing after commit"),
        ]
    now = datetime.now(UTC).astimezone().strftime("%d/%m/%Y %H:%M")
    return [
        ("class:toolbar", toolbar_text),
        ("class:toolbar", now),
    ]


def get_title() -> str:
    """Return a randomized terminal title string for pedit.

    Returns:
        Title string prefixed with ``"Pedit! "``.
    """
    return f"Pedit! {random.choice(TITLE_PHRASES)}"


def read_initial_message(path: Path) -> str:
    """Read non-empty, non-comment lines from a commit message file.

    Args:
        path: Path to the file being edited.

    Returns:
        Initial text joined by newlines.
    """
    lines = [
        stripped
        for raw_line in path.read_text(encoding="utf-8").splitlines()
        if (stripped := raw_line.strip()) and not stripped.startswith("#")
    ]
    return "\n".join(lines)


def run_editor(
    default: str = "",
    *,
    state: EditorState | None = None,
    completer: Completer | None = None,
    session: PromptSession[str] | None = None,
) -> str:
    """Run the interactive prompt_toolkit editor and return the entered message.

    Args:
        default: Initial message text pre-populated in the editor.
        state: Optional editor state instance.
        completer: Optional prompt completer (defaults to :class:`GitCompleter`).
        session: Optional prompt session (useful for testing).

    Returns:
        The text accepted by the user.
    """
    active_state = state if state is not None else EditorState()
    active_completer = completer if completer is not None else GitCompleter()
    active_session: PromptSession[str] = (
        session if session is not None else PromptSession()
    )
    key_bindings = create_key_bindings(active_state)

    active_session.output.set_title(get_title())
    active_session.output.flush()
    try:
        return active_session.prompt(
            ">> ",
            multiline=True,
            completer=active_completer,
            complete_style=CompleteStyle.MULTI_COLUMN,
            bottom_toolbar=lambda: get_toolbar(active_state),
            key_bindings=key_bindings,
            default=default,
            enable_system_prompt=True,
            style=TOOLBAR_STYLE,
        )
    finally:
        active_session.output.clear_title()
        active_session.output.flush()


def main(argv: Sequence[str] | None = None) -> int:
    """CLI entry point for pedit.

    Args:
        argv: Command-line arguments including program name. Defaults to ``sys.argv``.

    Returns:
        Process exit status code.
    """
    effective_argv = list(sys.argv if argv is None else argv)
    command, *args = effective_argv
    if not args:
        print(f"git config --global core.editor {command}")
        return 1

    target_path = Path(args[-1])
    if not target_path.exists():
        print(f"git config --global core.editor {command}")
        return 1

    default = read_initial_message(target_path)
    try:
        message = run_editor(default)
    except SystemExit as exc:
        return exc.code if isinstance(exc.code, int) else 0

    target_path.write_text(message, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
