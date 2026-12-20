//! Autocompletion for modified Git files (`f:`) and commit authors (`@`).

use std::collections::BTreeMap;

use crate::git::{GitProvider, parse_status_files};

/// A single completion candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// Text inserted when this completion is accepted.
    pub text: String,
    /// Number of characters before the cursor to replace.
    pub replace_chars: usize,
    /// Optional metadata shown alongside the completion (e.g., diff stats).
    pub meta: String,
}

/// Trait for providing completion candidates based on the current line prefix.
pub trait Completer {
    /// Returns matching completions for the current line up to the cursor.
    fn completions(&self, line_before_cursor: &str) -> Vec<CompletionItem>;
}

/// Completer that yields no candidates (useful in tests or non-Git sessions).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopCompleter;

impl Completer for NoopCompleter {
    fn completions(&self, _line_before_cursor: &str) -> Vec<CompletionItem> {
        Vec::new()
    }
}

/// Completer for modified Git files (`f:`) and commit authors (`@`).
#[derive(Debug, Clone)]
pub struct GitCompleter {
    files: Vec<String>,
    modifications: BTreeMap<String, (String, String)>,
    authors: Vec<String>,
}

impl GitCompleter {
    /// Builds a [`GitCompleter`] by querying the given [`GitProvider`].
    pub fn from_provider(git: &dyn GitProvider) -> Self {
        let files = parse_status_files(&git.status_lines());
        let modifications = git.modifications();
        let authors = git.authors();
        Self {
            files,
            modifications,
            authors,
        }
    }

    /// Returns cached modified, added, and renamed file paths.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// Returns cached unique sorted author names.
    pub fn authors(&self) -> &[String] {
        &self.authors
    }

    fn file_completions(&self, current_word: &str, prefix: &str) -> Vec<CompletionItem> {
        let replace_chars = current_word.chars().count();
        self.files
            .iter()
            .filter(|filename| filename.starts_with(prefix))
            .map(|filename| {
                let meta = match self.modifications.get(filename) {
                    Some((added, removed)) => {
                        format!("{added} insertions(+), {removed} deletions(-)")
                    }
                    None => String::new(),
                };
                CompletionItem {
                    text: filename.clone(),
                    replace_chars,
                    meta,
                }
            })
            .collect()
    }

    fn author_completions(&self, current_word: &str, prefix: &str) -> Vec<CompletionItem> {
        let replace_chars = current_word.chars().count();
        self.authors
            .iter()
            .filter(|author| author.starts_with(prefix))
            .map(|author| CompletionItem {
                text: author.clone(),
                replace_chars,
                meta: String::new(),
            })
            .collect()
    }
}

impl Completer for GitCompleter {
    fn completions(&self, line_before_cursor: &str) -> Vec<CompletionItem> {
        let current_word = line_before_cursor.rsplit(' ').next().unwrap_or("");
        if let Some(prefix) = current_word.strip_prefix("f:") {
            self.file_completions(current_word, prefix)
        } else if let Some(prefix) = current_word.strip_prefix('@') {
            self.author_completions(current_word, prefix)
        } else {
            Vec::new()
        }
    }
}
