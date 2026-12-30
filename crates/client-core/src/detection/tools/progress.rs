//! Findings are delivered while a check is still running. The finished report
//! replaces them, so anything sent here is only a preview.
use super::{Entry, Row, Tool, rows, target_name};
use crate::{config::Language, messages};
use std::future::Future;
use tokio::sync::mpsc::UnboundedSender;

tokio::task_local! {
    static UPDATES: Option<UnboundedSender<Entry>>;
}

pub(super) async fn stream<F: Future>(updates: UnboundedSender<Entry>, work: F) -> F::Output {
    UPDATES.scope(Some(updates), work).await
}

/// Keeps the steps of a nested check out of the preview.
pub(super) async fn quiet<F: Future>(work: F) -> F::Output {
    UPDATES.scope(None, work).await
}

pub(super) fn send(entry: &Entry) {
    let _ = UPDATES.try_with(|updates| {
        if let Some(updates) = updates {
            let _ = updates.send(entry.clone());
        }
    });
}

/// A value that changes while the check runs and never enters the report.
pub(super) fn update(entry: Entry) {
    debug_assert_eq!(entry.code, "progress");
    send(&entry);
}

/// What a running check has found so far, laid out like its final report.
#[derive(Debug, Clone)]
pub struct Progress {
    tool: Tool,
    target: String,
    entries: Vec<Entry>,
}

impl Progress {
    pub fn new(tool: Tool, target: &str) -> Self {
        Self {
            tool,
            target: target_name(tool, target).unwrap_or_default(),
            entries: Vec::new(),
        }
    }

    /// A changing value replaces its previous state, and the next finding takes
    /// its place.
    pub fn push(&mut self, entry: Entry) {
        if self
            .entries
            .last()
            .is_some_and(|last| last.code == "progress")
        {
            self.entries.pop();
        }
        self.entries.push(entry);
    }

    pub fn lines_in(&self, language: Language) -> Vec<String> {
        self.heading(language)
            .into_iter()
            .chain(self.entries.iter().map(|entry| entry.line_in(language)))
            .collect()
    }

    pub fn rows_in(&self, language: Language) -> Vec<Row> {
        rows(self.heading(language), &self.entries, language)
    }

    fn heading(&self, language: Language) -> [String; 2] {
        let target = if self.tool.needs_target() {
            &self.target
        } else {
            language.text("当前节点", "Current node")
        };
        [
            messages::network_tool_report_running(language).to_owned(),
            messages::network_tool_report_target(language, target),
        ]
    }
}
