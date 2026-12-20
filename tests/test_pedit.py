"""Tests for pedit."""

import subprocess
from collections.abc import Sequence
from pathlib import Path

import pytest
from prompt_toolkit import PromptSession
from prompt_toolkit.completion import CompleteEvent, DummyCompleter
from prompt_toolkit.document import Document
from prompt_toolkit.input.defaults import create_pipe_input
from prompt_toolkit.output import DummyOutput

import pedit


def test_git_it_returns_stripped_non_empty_lines(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def fake_run(
        cmd: Sequence[str],
        *,
        check: bool,
        capture_output: bool,
        text: bool,
        encoding: str,
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.CompletedProcess(
            args=cmd,
            returncode=0,
            stdout="  main \n\n  other  \n",
            stderr="",
        )

    monkeypatch.setattr(subprocess, "run", fake_run)
    assert pedit.git_it(["git", "branch"]) == ["main", "other"]


@pytest.mark.parametrize(
    "exc",
    [
        subprocess.CalledProcessError(returncode=128, cmd=["git", "status"]),
        FileNotFoundError("git"),
    ],
)
def test_git_it_handles_git_errors(
    monkeypatch: pytest.MonkeyPatch,
    exc: Exception,
) -> None:
    def fake_run(*args: object, **kwargs: object) -> subprocess.CompletedProcess[str]:
        raise exc

    monkeypatch.setattr(subprocess, "run", fake_run)
    assert pedit.git_it(["git", "status"]) == []


def test_get_current_branch(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(pedit, "git_it", lambda _cmd: ["port-python-3.14"])
    assert pedit.get_current_branch() == "port-python-3.14"

    monkeypatch.setattr(pedit, "git_it", lambda _cmd: [])
    assert pedit.get_current_branch() == "unknown"


def test_get_modifications(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        pedit,
        "git_it",
        lambda _cmd: ["10\t2\tpedit.py", "5\t0\tREADME.md", "malformed"],
    )
    assert pedit.get_modifications() == {
        "pedit.py": ("10", "2"),
        "README.md": ("5", "0"),
    }


def test_get_authors(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(pedit, "git_it", lambda _cmd: ["Alice", "Bob", "Alice"])
    assert pedit.get_authors() == {"Alice", "Bob"}


def test_git_completer_files_and_authors(monkeypatch: pytest.MonkeyPatch) -> None:
    def fake_git_it(cmd: tuple[str, ...]) -> list[str]:
        if cmd == pedit.GIT_STATUS:
            return [
                "M  pedit.py",
                "A  added.py",
                "R  old.py -> new.py",
                "?? untracked.py",
            ]
        if cmd == pedit.GIT_MODIFICATIONS:
            return ["12\t3\tpedit.py"]
        if cmd == pedit.GIT_AUTHORS:
            return ["Zed", "Alice", "Alice"]
        return []

    monkeypatch.setattr(pedit, "git_it", fake_git_it)
    completer = pedit.GitCompleter()

    assert completer.files == ["pedit.py", "added.py", "old.py to new.py"]
    assert completer.authors == ["Alice", "Zed"]

    event = CompleteEvent()

    file_completions = list(completer.get_completions(Document("fix f:ped"), event))
    assert len(file_completions) == 1
    assert file_completions[0].text == "pedit.py"
    assert file_completions[0].start_position == -5
    assert file_completions[0].display_meta_text == "12 insertions(+), 3 deletions(-)"

    multiline_file_completions = list(
        completer.get_completions(Document("subject\nf:add"), event)
    )
    assert [c.text for c in multiline_file_completions] == ["added.py"]
    assert multiline_file_completions[0].display_meta_text == ""

    author_completions = list(completer.get_completions(Document("cc @A"), event))
    assert len(author_completions) == 1
    assert author_completions[0].text == "Alice"
    assert author_completions[0].start_position == -2

    assert list(completer.get_completions(Document("plain text"), event)) == []


def test_get_toolbar_states(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(pedit, "get_current_branch", lambda: "feature-x")

    state = pedit.EditorState()
    default_fragments = pedit.get_toolbar(state)
    assert default_fragments[0][0] == "class:toolbar"
    assert "Meta+Enter" in default_fragments[0][1]

    state.confirm_quit = True
    assert pedit.get_toolbar(state) == [
        ("class:quit", "Are you sure that you want to quit? press again")
    ]

    state.confirm_quit = False
    state.show_git = True
    assert pedit.get_toolbar(state) == [
        ("class:toolbar", "GIT Branch: "),
        ("class:scm", "feature-x"),
    ]
    assert state.show_git is False

    state.push_after = True
    assert pedit.get_toolbar(state) == [
        ("class:toolbar", "GIT Branch: "),
        ("class:scm", "feature-x"),
        ("class:toolbar", " Pushing after commit"),
    ]


def test_get_title() -> None:
    title = pedit.get_title()
    assert title.startswith("Pedit! ")
    assert title.removeprefix("Pedit! ") in pedit.TITLE_PHRASES


def test_read_initial_message_filters_comments_and_preserves_utf8(
    tmp_path: Path,
) -> None:
    commit_file = tmp_path / "COMMIT_EDITMSG"
    commit_file.write_text(
        "\n  Fix encoding, é, sensação!  \n# Please enter the commit message\n\nBody\n",
        encoding="utf-8",
    )
    assert pedit.read_initial_message(commit_file) == (
        "Fix encoding, é, sensação!\nBody"
    )


class RecordingOutput(DummyOutput):
    """DummyOutput that records terminal title changes."""

    def __init__(self) -> None:
        super().__init__()
        self.titles: list[str] = []

    def set_title(self, title: str) -> None:
        self.titles.append(title)

    def clear_title(self) -> None:
        self.titles.append("")


def test_run_editor_accepts_utf8_input_and_restores_title() -> None:
    output = RecordingOutput()
    with create_pipe_input() as pipe_input:
        pipe_input.send_text("Olá mundo\x1b\r")
        session: PromptSession[str] = PromptSession(input=pipe_input, output=output)
        result = pedit.run_editor(
            "",
            completer=DummyCompleter(),
            session=session,
        )

    assert result == "Olá mundo"
    assert len(output.titles) == 2
    assert output.titles[0].startswith("Pedit! ")
    assert output.titles[1] == ""


@pytest.mark.parametrize("quit_key", ["\x03", "\x04"])
def test_run_editor_requires_double_quit_keypress(quit_key: str) -> None:
    state = pedit.EditorState()
    with create_pipe_input() as pipe_input:
        pipe_input.send_text(quit_key + quit_key)
        session: PromptSession[str] = PromptSession(
            input=pipe_input,
            output=DummyOutput(),
        )
        with pytest.raises(SystemExit) as exc_info:
            pedit.run_editor(
                "",
                state=state,
                completer=DummyCompleter(),
                session=session,
            )

    assert exc_info.value.code == 0
    assert state.confirm_quit is True


def test_run_editor_git_and_push_shortcuts() -> None:
    state = pedit.EditorState()
    with create_pipe_input() as pipe_input:
        # Ctrl+C (confirm_quit), Ctrl+G (clears confirm_quit, sets show_git),
        # Ctrl+P (sets push_after), then Esc+Enter to accept.
        pipe_input.send_text("\x03\x07\x10ok\x1b\r")
        session: PromptSession[str] = PromptSession(
            input=pipe_input,
            output=DummyOutput(),
        )
        result = pedit.run_editor(
            "",
            state=state,
            completer=DummyCompleter(),
            session=session,
        )

    assert result == "ok"
    assert state.confirm_quit is False
    assert state.push_after is True


def test_main_without_args_prints_git_config(
    capsys: pytest.CaptureFixture[str],
) -> None:
    assert pedit.main(["pedit"]) == 1
    assert capsys.readouterr().out.strip() == "git config --global core.editor pedit"


def test_main_with_missing_file_prints_git_config(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    missing = tmp_path / "does-not-exist"
    assert pedit.main(["pedit", str(missing)]) == 1
    assert capsys.readouterr().out.strip() == "git config --global core.editor pedit"


def test_main_reads_and_writes_commit_file(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    commit_file = tmp_path / "COMMIT_EDITMSG"
    commit_file.write_text("Initial line\n# Comment\n", encoding="utf-8")

    captured_default: list[str] = []

    def fake_run_editor(default: str = "") -> str:
        captured_default.append(default)
        return f"{default}\nUpdated: sensação!"

    monkeypatch.setattr(pedit, "run_editor", fake_run_editor)

    assert pedit.main(["pedit", str(commit_file)]) == 0
    assert captured_default == ["Initial line"]
    assert commit_file.read_text(encoding="utf-8") == "Initial line\nUpdated: sensação!"


def test_main_preserves_file_on_quit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    commit_file = tmp_path / "COMMIT_EDITMSG"
    original = "Keep me\n# Comment\n"
    commit_file.write_text(original, encoding="utf-8")

    def fake_run_editor(default: str = "") -> str:
        raise SystemExit(0)

    monkeypatch.setattr(pedit, "run_editor", fake_run_editor)

    assert pedit.main(["pedit", str(commit_file)]) == 0
    assert commit_file.read_text(encoding="utf-8") == original
