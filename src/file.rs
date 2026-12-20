//! File reading and writing utilities for commit message files.

use std::fs;
use std::io;
use std::path::Path;

/// Reads non-empty, non-comment (`#`) lines from a UTF-8 file.
pub fn read_initial_message(path: &Path) -> io::Result<String> {
    let content = fs::read_to_string(path)?;
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    Ok(lines.join("\n"))
}

/// Writes the accepted message as UTF-8 text to `path`.
pub fn write_message(path: &Path, message: &str) -> io::Result<()> {
    fs::write(path, message)
}
