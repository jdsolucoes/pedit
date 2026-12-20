# pedit

A simple, lightweight terminal editor for short text such as Git commit messages, built with [prompt-toolkit](https://github.com/prompt-toolkit/python-prompt-toolkit).

## Requirements

- Python 3.14+
- Git (optional; enables branch info and completions)

## Installation

```bash
git clone https://github.com/jdsolucoes/pedit.git
cd pedit
pip install .
```

To use `pedit` as your default Git editor:

```bash
git config --global core.editor pedit
```

## Usage

Once configured, run `git commit` as usual, or edit any existing file directly:

```bash
pedit path/to/file
```

### Shortcuts & Completions

| Input | Action |
| --- | --- |
| `Meta+Enter` or `Esc`, `Enter` | Save and exit |
| `Ctrl+C` or `Ctrl+D` (twice) | Quit without saving |
| `Ctrl+G` | Show current Git branch in the toolbar |
| `Meta+!` | Run a shell command |
| `f:` | Autocomplete modified, added, or renamed Git files |
| `@` | Autocomplete Git commit authors |

## Development

```bash
pytest
ruff check .
ruff format --check .
mypy .
```

