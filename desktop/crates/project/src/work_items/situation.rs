//! What a person should do when a Work Items operation does not finish.
//!
//! Every page error is classified by the typed error variant that reached the boundary, never by
//! looking for words in a message. The page shows the summary and the next step; the original
//! text, with commands, refs and paths, is kept in `details` for reporting.

use serde::{Deserialize, Serialize};

use super::{
    action::ActionError,
    check::CheckError,
    contribution::ContributionError,
    deliver::DeliveryError,
    git::GitError,
    integrate::IntegrationError,
    lock::LockError,
    panel_history_snapshot::DeliverySnapshotError,
    store::StoreError,
    WorkItemsError,
};

/// One actionable situation a Work Items page error can describe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Situation {
    /// Another program is using the project's Git index or writer lock.
    Busy,
    /// The project has changes Intcad did not make.
    ForeignChanges,
    /// Git is not installed, or older than Work Items requires.
    GitMissing,
    /// The design was saved but not recorded as a version.
    NotRecorded,
    /// Something changed since the page looked.
    Changed,
    /// The project is not a usable Work Items repository.
    ProjectUnusable,
    /// Git has no author name and email for version records.
    Identity,
    /// Reading the project history took too long.
    Slow,
    /// An earlier write did not finish.
    Interrupted,
    /// A rule refused the action with a sentence already written for people.
    Refused,
    /// Anything else.
    #[default]
    Unknown,
}

impl Situation {
    /// The stable code the page reads.
    pub fn code(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::ForeignChanges => "foreign_changes",
            Self::GitMissing => "git_missing",
            Self::NotRecorded => "not_recorded",
            Self::Changed => "changed",
            Self::ProjectUnusable => "project_unusable",
            Self::Identity => "identity",
            Self::Slow => "slow",
            Self::Interrupted => "interrupted",
            Self::Refused => "refused",
            Self::Unknown => "unknown",
        }
    }

    /// The stable code, read back without matching message text.
    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "busy" => Self::Busy,
            "foreign_changes" => Self::ForeignChanges,
            "git_missing" => Self::GitMissing,
            "not_recorded" => Self::NotRecorded,
            "changed" => Self::Changed,
            "project_unusable" => Self::ProjectUnusable,
            "identity" => Self::Identity,
            "slow" => Self::Slow,
            "interrupted" => Self::Interrupted,
            "refused" => Self::Refused,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }

    /// The summary sentence, in English and Chinese.
    pub fn summary(self) -> (&'static str, &'static str) {
        match self {
            Self::Busy => (
                "Another program is using this project. Nothing was lost. Wait a moment, then try again.",
                "另一个程序正在使用此项目。没有丢失任何内容。请稍等片刻，然后重试。",
            ),
            Self::ForeignChanges => (
                "The project has changes Intcad did not make.",
                "项目中存在并非 Intcad 所做的更改。",
            ),
            Self::GitMissing => (
                "Git is not installed or is too old for Work Items.",
                "未安装 Git，或 Git 版本过旧，无法使用工作项。",
            ),
            Self::NotRecorded => (
                "Your file is saved. It has not been recorded as a version yet.",
                "文件已保存，但尚未记录为版本。",
            ),
            Self::Changed => (
                "Something changed since you looked.",
                "自你上次查看后，内容已发生变化。",
            ),
            Self::ProjectUnusable => (
                "This project cannot be used for Work Items.",
                "此项目无法用于工作项。",
            ),
            Self::Identity => (
                "Your name and email for version records are missing.",
                "用于版本记录的姓名和邮箱缺失。",
            ),
            Self::Slow => (
                "Reading the project history took too long.",
                "读取项目历史耗时过长。",
            ),
            Self::Interrupted => (
                "The last operation did not finish.",
                "上一次操作未完成。",
            ),
            Self::Refused => (
                "The action was refused.",
                "此操作被拒绝。",
            ),
            Self::Unknown => (
                "Something went wrong and this was not completed. Nothing was changed.",
                "出了问题，此操作未完成。没有更改任何内容。",
            ),
        }
    }

    /// The next step, in English and Chinese.
    pub fn next(self) -> (&'static str, &'static str) {
        match self {
            Self::Busy => (
                "Wait a moment, then try again.",
                "请稍等片刻，然后重试。",
            ),
            Self::ForeignChanges => (
                "Use Recover, or review the files, then try again.",
                "请使用“恢复”，或检查这些文件，然后重试。",
            ),
            Self::GitMissing => (
                "Install Git 2.26 or later. Work Items is unavailable until it is installed.",
                "请安装 Git 2.26 或更高版本。安装前无法使用工作项。",
            ),
            Self::NotRecorded => (
                "Use Recover or Record now to record the saved file.",
                "请使用“恢复”或“立即记录”来记录已保存的文件。",
            ),
            Self::Changed => (
                "Refresh, then review it again.",
                "请刷新，然后重新查看。",
            ),
            Self::ProjectUnusable => (
                "Check the project's version setup or settings, then try again.",
                "请检查项目的版本设置或配置，然后重试。",
            ),
            Self::Identity => (
                "Enter your name and email, then try again.",
                "请输入姓名和邮箱，然后重试。",
            ),
            Self::Slow => (
                "Try again in a moment.",
                "请稍后重试。",
            ),
            Self::Interrupted => (
                "Use Recover to finish it.",
                "请使用“恢复”来完成它。",
            ),
            Self::Refused => (
                "Resolve the issue described above, then try again.",
                "请解决上述问题，然后重试。",
            ),
            Self::Unknown => (
                "Try again. If it keeps happening, copy the technical details for support.",
                "请重试。如果问题持续出现，请复制技术详情以便报告。",
            ),
        }
    }
}

/// One page error: a typed situation and the exact original text behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageError {
    pub situation: Situation,
    /// Set only when the existing text is already a sentence for people (the `refused`
    /// situation). The page then shows it as the summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub details: String,
}

impl From<&str> for PageError {
    fn from(message: &str) -> Self {
        Self::refused(message)
    }
}

impl From<String> for PageError {
    fn from(message: String) -> Self {
        Self::refused(message)
    }
}

impl std::fmt::Display for PageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.details)
    }
}

impl PageError {
    /// Whether the original technical text contains `needle` (tests and diagnostics).
    pub fn contains(&self, needle: &str) -> bool {
        self.details.contains(needle)
    }

    pub fn new(situation: Situation, details: impl Into<String>) -> Self {
        Self { situation, summary: None, details: details.into() }
    }

    /// A refusal whose existing text is already a plain sentence.
    pub fn refused(message: impl Into<String>) -> Self {
        let message = message.into();
        Self { situation: Situation::Refused, summary: Some(message.clone()), details: message }
    }

    /// The last write did not finish; the page offers Recover.
    pub fn interrupted(details: impl Into<String>) -> Self {
        Self::new(Situation::Interrupted, details)
    }

    /// A record attempt that failed. The save itself is safe, so every failure that is not a
    /// different known situation reads as `not_recorded`.
    pub fn of_record(error: &ActionError) -> Self {
        let situation = match error {
            ActionError::Git(GitError::Busy { .. }) => Situation::Busy,
            ActionError::Lock(LockError::Busy { .. }) | ActionError::Lock(LockError::Io { .. }) => Situation::Busy,
            ActionError::Identity(_) | ActionError::Git(GitError::Identity(_)) => Situation::Identity,
            ActionError::Dirty(_) => Situation::ForeignChanges,
            ActionError::UnsafeConfiguration(_) | ActionError::UnsupportedCheckout(_) | ActionError::Format(_) => {
                Situation::ProjectUnusable
            }
            _ => Situation::NotRecorded,
        };
        Self::new(situation, error.to_string())
    }

    pub fn of_git(error: &GitError) -> Self {
        Self::new(Situation::of_git(error), error.to_string())
    }

    pub fn of_store(error: &StoreError) -> Self {
        Self::new(Situation::of_store(error), error.to_string())
    }

    pub fn of_action(error: &ActionError) -> Self {
        Self::new(Situation::of_action(error), error.to_string())
    }

    pub fn of_work_items(error: &WorkItemsError) -> Self {
        Self::new(Situation::of_work_items(error), error.to_string())
    }

    pub fn of_contribution(error: &ContributionError) -> Self {
        Self::new(Situation::of_contribution(error), error.to_string())
    }

    pub fn of_check(error: &CheckError) -> Self {
        Self::new(Situation::of_check(error), error.to_string())
    }

    pub fn of_delivery_snapshot(error: &DeliverySnapshotError) -> Self {
        Self::new(Situation::of_delivery_snapshot(error), error.details())
    }
}

impl Situation {
    pub(crate) fn of_git(error: &GitError) -> Self {
        match error {
            GitError::Unavailable(_) => Self::GitMissing,
            GitError::Busy { .. } => Self::Busy,
            GitError::Failed { .. } => Self::Unknown,
            GitError::Identity(_) => Self::Identity,
            GitError::Repository(_) | GitError::OutsideRepository(_) => Self::ProjectUnusable,
            GitError::ReadLimited => Self::Slow,
        }
    }

    pub(crate) fn of_store(error: &StoreError) -> Self {
        match error {
            StoreError::NotAProject(_) => Self::ProjectUnusable,
            StoreError::Git(error) => Self::of_git(error),
            StoreError::Format(_) => Self::ProjectUnusable,
            StoreError::Ambiguous { .. } | StoreError::Missing(_) | StoreError::Conflict { .. } => Self::Changed,
            StoreError::Action(error) => Self::of_action(error),
            StoreError::Lock(error) => Self::of_lock(error),
            StoreError::Io(_) => Self::Unknown,
            StoreError::GitMissing(_) => Self::GitMissing,
        }
    }

    pub(crate) fn of_action(error: &ActionError) -> Self {
        match error {
            ActionError::Git(error) => Self::of_git(error),
            ActionError::Lock(error) => Self::of_lock(error),
            ActionError::UnsafeConfiguration(_) | ActionError::UnsupportedCheckout(_) => Self::ProjectUnusable,
            ActionError::Dirty(_) => Self::ForeignChanges,
            ActionError::Identity(_) => Self::Identity,
            ActionError::Path(_) | ActionError::Io(_) | ActionError::Verification(_) => Self::Unknown,
            ActionError::Refused(_) => Self::Refused,
            ActionError::UnsafeFile(_) => Self::ProjectUnusable,
            ActionError::Format(_) => Self::ProjectUnusable,
        }
    }

    fn of_lock(error: &LockError) -> Self {
        match error {
            LockError::Busy { .. } | LockError::Io { .. } => Self::Busy,
        }
    }

    fn of_work_items(error: &WorkItemsError) -> Self {
        match error {
            WorkItemsError::Store(error) => Self::of_store(error),
            WorkItemsError::Git(error) => Self::of_git(error),
            WorkItemsError::Lock(error) => Self::of_lock(error),
            WorkItemsError::Format(_) => Self::ProjectUnusable,
            WorkItemsError::Action(error) => Self::of_action(error),
            WorkItemsError::Integration(error) => Self::of_integration(error),
        }
    }

    fn of_integration(error: &IntegrationError) -> Self {
        match error {
            IntegrationError::Git(error) => Self::of_git(error),
            IntegrationError::Lock(error) => Self::of_lock(error),
            IntegrationError::Missing(_) => Self::Changed,
            IntegrationError::Unrelated { .. } => Self::ProjectUnusable,
            IntegrationError::Unresolved(_) => Self::ForeignChanges,
            IntegrationError::Invalid(_) | IntegrationError::Io(_) => Self::Unknown,
        }
    }

    fn of_contribution(error: &ContributionError) -> Self {
        match error {
            ContributionError::Store(error) => Self::of_store(error),
            ContributionError::Git(error) => Self::of_git(error),
            ContributionError::Action(error) => Self::of_action(error),
            ContributionError::Stale(_) => Self::Changed,
            ContributionError::Refused(_) => Self::Refused,
        }
    }

    fn of_check(error: &CheckError) -> Self {
        match error {
            CheckError::Git(error) => Self::of_git(error),
            CheckError::Action(error) => Self::of_action(error),
            CheckError::Format(_) => Self::ProjectUnusable,
            CheckError::Missing(_) => Self::Changed,
        }
    }

    fn of_delivery_snapshot(error: &DeliverySnapshotError) -> Self {
        match error {
            DeliverySnapshotError::Stale | DeliverySnapshotError::Refused { .. } => Self::Changed,
            DeliverySnapshotError::Busy => Self::Busy,
            DeliverySnapshotError::Limited { .. } | DeliverySnapshotError::Incomplete { .. } => Self::Slow,
            DeliverySnapshotError::Unsupported { .. } => Self::ProjectUnusable,
        }
    }
}

impl DeliverySnapshotError {
    /// The original text of this refusal, if it has one.
    pub fn details(&self) -> String {
        match self {
            Self::Stale | Self::Busy => String::new(),
            Self::Limited { error }
            | Self::Incomplete { error }
            | Self::Unsupported { error }
            | Self::Refused { error } => error.details.clone(),
        }
    }
}

/// Classify a delivery refusal that has a typed Git origin.
impl From<&IntegrationError> for Situation {
    fn from(error: &IntegrationError) -> Self {
        match error {
            IntegrationError::Git(error) => Situation::of_git(error),
            IntegrationError::Lock(error) => Situation::of_lock(error),
            IntegrationError::Missing(_) => Situation::Changed,
            IntegrationError::Unrelated { .. } => Situation::ProjectUnusable,
            IntegrationError::Unresolved(_) => Situation::ForeignChanges,
            IntegrationError::Invalid(_) | IntegrationError::Io(_) => Situation::Unknown,
        }
    }
}

/// Classify a delivery refusal that has a typed Git origin.
impl From<&DeliveryError> for Situation {
    fn from(error: &DeliveryError) -> Self {
        match error {
            DeliveryError::Git(error) => Situation::of_git(error),
            DeliveryError::Lock(error) => Situation::of_lock(error),
            DeliveryError::Invalid(_) | DeliveryError::Io(_) => Situation::Unknown,
            DeliveryError::Stale { .. } | DeliveryError::MissingCandidate(_) => Situation::Changed,
            DeliveryError::Unresolved(_) => Situation::ForeignChanges,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::{Git, test_support::scratch_repo};
    use std::path::Path;

    fn failed(stderr: &str) -> GitError {
        GitError::Failed { command: "add -- Box.sc".into(), status: Some(128), stderr: stderr.into() }
    }

    #[test]
    fn every_situation_has_a_stable_code_and_words_in_both_languages() {
        let all = [
            Situation::Busy,
            Situation::ForeignChanges,
            Situation::GitMissing,
            Situation::NotRecorded,
            Situation::Changed,
            Situation::ProjectUnusable,
            Situation::Identity,
            Situation::Slow,
            Situation::Interrupted,
            Situation::Refused,
            Situation::Unknown,
        ];
        for situation in all {
            assert_eq!(Situation::from_code(situation.code()), Some(situation));
            assert!(!situation.summary().0.is_empty() && !situation.summary().1.is_empty());
            assert!(!situation.next().0.is_empty() && !situation.next().1.is_empty());
        }
    }

    #[test]
    fn error_variants_map_to_their_typed_situation() {
        assert_eq!(
            Situation::of_git(&GitError::Busy {
                command: "add -- Box.sc".into(),
                status: Some(128),
                stderr: "fatal: Unable to create 'x/.git/index.lock': File exists".into(),
            }),
            Situation::Busy,
        );
        assert_eq!(Situation::of_action(&ActionError::Dirty(Vec::new())), Situation::ForeignChanges);
        assert_eq!(Situation::of_git(&GitError::Unavailable("not found".into())), Situation::GitMissing);
        assert_eq!(Situation::of_store(&StoreError::GitMissing("not found".into())), Situation::GitMissing);
        assert_eq!(PageError::of_record(&ActionError::Verification("the commit did not contain the file".into())).situation, Situation::NotRecorded);
        assert_eq!(
            Situation::of_store(&StoreError::Conflict { ref_name: "refs/heads/task/x".into(), expected: "a".into(), found: "b".into() }),
            Situation::Changed
        );
        assert_eq!(
            Situation::of_action(&ActionError::UnsafeConfiguration(vec!["filter=x".into()])),
            Situation::ProjectUnusable
        );
        assert_eq!(Situation::of_git(&GitError::Identity("no name".into())), Situation::Identity);
        assert_eq!(Situation::of_git(&GitError::ReadLimited), Situation::Slow);
        assert_eq!(PageError::interrupted("lost ack").situation, Situation::Interrupted);
        assert_eq!(PageError::refused("Save or discard your changes first").situation, Situation::Refused);
        assert_eq!(Situation::of_git(&failed("fatal: something else")), Situation::Unknown);
    }

    #[test]
    fn a_refused_page_error_keeps_the_person_sentence_as_its_summary() {
        let error = PageError::refused("Save or discard your changes to Box.sc first; this operation updates this window's files");
        assert_eq!(error.summary.as_deref(), Some("Save or discard your changes to Box.sc first; this operation updates this window's files"));
        assert_eq!(error.details, "Save or discard your changes to Box.sc first; this operation updates this window's files");
    }

    #[test]
    fn a_real_locked_index_is_busy() {
        let root = scratch_repo();
        let git = Git::open(Path::new(&root)).unwrap();
        std::fs::write(root.join("Box.sc"), b"synthetic design\n").unwrap();
        std::fs::write(root.join(".git/index.lock"), b"").unwrap();
        let error = git.text(&["add", "--", "Box.sc"]).unwrap_err();
        assert!(matches!(error, GitError::Busy { .. }), "the Git layer names the lock: {error:?}");
        let page = PageError::of_git(&error);
        assert_eq!(page.situation, Situation::Busy, "{}", page.details);
    }
}
