//! Git command helpers and output parsers.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

/// Abstraction over Git repository queries to allow deterministic testing.
pub trait GitProvider {
    /// Returns raw lines from `git status --porcelain`.
    fn status_lines(&self) -> Vec<String>;

    /// Returns the active branch name, or `"unknown"` if unavailable.
    fn current_branch(&self) -> String;

    /// Returns line `(insertions, deletions)` counts keyed by relative file path.
    fn modifications(&self) -> BTreeMap<String, (String, String)>;

    /// Returns sorted, unique commit author names from repository history.
    fn authors(&self) -> Vec<String>;
}

/// Default [`GitProvider`] backed by the system `git` binary.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemGit;

impl SystemGit {
    /// Executes a `git` command and returns raw non-empty output lines.
    ///
    /// Returns an empty list if `git` is unavailable or exits with an error.
    pub fn run(args: &[&str]) -> Vec<String> {
        let output = match Command::new("git").args(args).output() {
            Ok(out) if out.status.success() => out,
            _ => return Vec::new(),
        };

        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(ToOwned::to_owned)
            .collect()
    }
}

impl GitProvider for SystemGit {
    fn status_lines(&self) -> Vec<String> {
        Self::run(&["status", "--porcelain"])
    }

    fn current_branch(&self) -> String {
        parse_branch(&Self::run(&["rev-parse", "--abbrev-ref", "HEAD"]))
    }

    fn modifications(&self) -> BTreeMap<String, (String, String)> {
        parse_modifications(&Self::run(&["--no-pager", "diff", "--numstat", "HEAD"]))
    }

    fn authors(&self) -> Vec<String> {
        parse_authors(&Self::run(&["log", "--format=%aN"]))
    }
}

/// Parses the current branch name from `git rev-parse --abbrev-ref HEAD` output.
pub fn parse_branch(lines: &[String]) -> String {
    lines
        .first()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown")
        .to_owned()
}

/// Parses modified, added, and renamed file paths from `git status --porcelain`.
pub fn parse_status_files(lines: &[String]) -> Vec<String> {
    let mut files = Vec::new();
    for line in lines {
        if line.len() < 3 {
            continue;
        }
        let status = &line[..2];
        let rest = line[2..].trim();
        if rest.is_empty() {
            continue;
        }
        if status.contains('R') {
            files.push(rest.replace("->", "to"));
        } else if status.contains('M') || status.contains('A') {
            files.push(rest.to_owned());
        }
    }
    files
}

/// Parses `(insertions, deletions)` counts from `git diff --numstat HEAD` output.
pub fn parse_modifications(lines: &[String]) -> BTreeMap<String, (String, String)> {
    let mut output = BTreeMap::new();
    for line in lines {
        let mut parts = line.trim().splitn(3, '\t');
        if let (Some(added), Some(removed), Some(filename)) =
            (parts.next(), parts.next(), parts.next())
            && !filename.is_empty()
        {
            output.insert(filename.to_owned(), (added.to_owned(), removed.to_owned()));
        }
    }
    output
}

/// Deduplicates and sorts author names from `git log --format=%aN` output.
pub fn parse_authors(lines: &[String]) -> Vec<String> {
    let unique: BTreeSet<String> = lines
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    unique.into_iter().collect()
}
