//! Native host's proof of a specific editor process exiting.

use std::{path::{Path, PathBuf}, process::Child};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThirdEditorStatus {
    Running,
    Ready,
    Failed,
}

/// Track the launched writer, never a caller-supplied PID or a webview claim.
pub struct ThirdEditorProcess {
    child: Child,
    context: String,
    comparison: String,
    file: PathBuf,
}

impl ThirdEditorProcess {
    pub fn track(child: Child, context: &str, comparison: &str, file: PathBuf) -> Self {
        Self { child, context: context.into(), comparison: comparison.into(), file }
    }

    pub fn matches(&self, context: &str, comparison: &str) -> bool {
        self.context == context && self.comparison == comparison
    }

    pub fn comparison(&self) -> &str { &self.comparison }
    pub fn context(&self) -> &str { &self.context }
    pub fn file(&self) -> &Path { &self.file }

    pub fn status(&mut self) -> Result<ThirdEditorStatus, String> {
        self.child.try_wait().map(|status| match status {
            None => ThirdEditorStatus::Running,
            Some(exit) if exit.success() => ThirdEditorStatus::Ready,
            Some(_) => ThirdEditorStatus::Failed,
        }).map_err(|error| format!("cannot verify the editor's exit: {error}"))
    }

    pub fn require_exit(&mut self, context: &str, comparison: &str, import: bool) -> Result<(), String> {
        if !self.matches(context, comparison) {
            return Err("this editor belongs to a different checkout or comparison".into());
        }
        match self.status()? {
            ThirdEditorStatus::Running => Err("close the third-result editor first".into()),
            ThirdEditorStatus::Failed if import => Err("the third-result editor exited unsuccessfully; its draft was not imported".into()),
            ThirdEditorStatus::Ready | ThirdEditorStatus::Failed => Ok(()),
        }
    }
}
