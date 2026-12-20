# pedit

A simple, lightweight terminal editor for short text such as Git commit messages, built in Rust with [ratatui](https://ratatui.rs) and [crossterm](https://github.com/crossterm-rs/crossterm).

## Requirements

- Rust (Edition 2024 / Cargo)
- Git (optional; enables branch info and completions)

## Installation

```bash
git clone https://github.com/jdsolucoes/pedit.git
cd pedit
cargo install --path .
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
| `Esc`, `Enter` | Save and exit |
| `Ctrl+C` or `Ctrl+D` (twice) | Quit without saving |
| `Ctrl+G` | Show current Git branch in the toolbar |
| `Meta+!` or `Esc`, `!` | Run a shell command |
| `f:` | Autocomplete modified, added, or renamed Git files (`Tab` / `Enter`) |
| `@` | Autocomplete Git commit authors (`Tab` / `Enter`) |

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
