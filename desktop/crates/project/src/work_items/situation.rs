//! What a person should do when a Work Items operation does not finish.
//!
//! Every page error is classified by the typed error variant that reached the boundary, never by
//! looking for words in a message. The page shows the summary and the next step; the original
//! text, with commands, refs and paths, is kept in `details` for reporting.
//!
//! Summaries and next steps come only from this file's closed sets. A refusal may add one
//! explicit display name (a design's file name, never a full path), which the page isolates for
//! bidirectional text. Nothing taken from an error value, Git output, path, ref, id or hash can
//! become a summary.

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
    /// An earlier write did not finish; the outcome must be checked before retrying.
    Interrupted,
    /// A write may have been only partly done; the page offers Recover.
    Incomplete,
    /// A rule refused the action.
    Refused,
    /// A provably read-only operation failed. Nothing was written.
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
            Self::Incomplete => "incomplete",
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
            "incomplete" => Self::Incomplete,
            "refused" => Self::Refused,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }

    /// The summary sentence, in English and Chinese.
    pub fn summary(self) -> (&'static str, &'static str) {
        match self {
            Self::Busy => (
                "Another program is using this project. Nothing was lost.",
                "另一个程序正在使用此项目。没有丢失任何内容。",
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
            Self::Incomplete => (
                "This may have been only partly done.",
                "此操作可能只完成了一部分。",
            ),
            Self::Refused => (
                "This cannot be done right now.",
                "现在无法执行此操作。",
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
            Self::Incomplete => (
                "Use Recover to check before trying again.",
                "请先使用“恢复”检查，再重试。",
            ),
            Self::Refused => (
                "Open Technical details for the original message.",
                "请打开“技术详情”查看原始信息。",
            ),
            Self::Unknown => (
                "Try again. If it keeps happening, copy the technical details for support.",
                "请重试。如果问题持续出现，请复制技术详情以便报告。",
            ),
        }
    }
}

/// The closed set of person-facing refusal summaries. Each is produced where the refusal is
/// created, never derived from its message text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    /// Save or discard the open design's changes.
    SaveOrDiscardChanges,
    /// Finish or cancel an edit inside the page.
    FinishEditing,
    /// Wait until the save or file load stops.
    WaitForSave,
    /// The action needs a signed-in person.
    SignIn,
    /// The same action already ran.
    AlreadyDone,
    /// A folder is not new or empty, or cannot be a sibling of the project.
    Folder,
    /// The file changed after the person looked.
    FileChanged,
    /// The repository's attributes would convert the file's bytes.
    LineEndings,
    /// Only a person may take this step.
    PersonOnly,
    /// A comparison is open and must be closed first.
    CloseComparison,
    /// A local Work Item must be chosen first.
    SelectItem,
    /// The local project is not open.
    ProjectUnavailable,
    /// The checkout or displayed selection changed.
    CheckoutChanged,
    /// Another Tickets operation is running.
    WaitForOperation,
    /// This Work Item has no local branch or definition.
    ItemUnavailable,
    /// This recovery archive needs manual handling.
    RecoveryManual,
    /// This recovery archive is not an unfinished delivery.
    RecoveryNotDelivery,
    /// The delivery target moved after the page looked.
    DeliveryMoved,
    /// The checkout is not at the unfinished delivery's starting commit.
    CheckoutMoved,
    /// A saved file was not recorded because another program held the repository.
    SavedNotRecordedBusy,
    /// A specific reason was not recorded.
    #[default]
    Unspecified,
}

impl RefusalReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::SaveOrDiscardChanges => "save_or_discard_changes",
            Self::FinishEditing => "finish_editing",
            Self::WaitForSave => "wait_for_save",
            Self::SignIn => "sign_in",
            Self::AlreadyDone => "already_done",
            Self::Folder => "folder",
            Self::FileChanged => "file_changed",
            Self::LineEndings => "line_endings",
            Self::PersonOnly => "person_only",
            Self::CloseComparison => "close_comparison",
            Self::SelectItem => "select_item",
            Self::ProjectUnavailable => "project_unavailable",
            Self::CheckoutChanged => "checkout_changed",
            Self::WaitForOperation => "wait_for_operation",
            Self::ItemUnavailable => "item_unavailable",
            Self::RecoveryManual => "recovery_manual",
            Self::RecoveryNotDelivery => "recovery_not_delivery",
            Self::DeliveryMoved => "delivery_moved",
            Self::CheckoutMoved => "checkout_moved",
            Self::SavedNotRecordedBusy => "saved_not_recorded_busy",
            Self::Unspecified => "unspecified",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "save_or_discard_changes" => Self::SaveOrDiscardChanges,
            "finish_editing" => Self::FinishEditing,
            "wait_for_save" => Self::WaitForSave,
            "sign_in" => Self::SignIn,
            "already_done" => Self::AlreadyDone,
            "folder" => Self::Folder,
            "file_changed" => Self::FileChanged,
            "line_endings" => Self::LineEndings,
            "person_only" => Self::PersonOnly,
            "close_comparison" => Self::CloseComparison,
            "select_item" => Self::SelectItem,
            "project_unavailable" => Self::ProjectUnavailable,
            "checkout_changed" => Self::CheckoutChanged,
            "wait_for_operation" => Self::WaitForOperation,
            "item_unavailable" => Self::ItemUnavailable,
            "recovery_manual" => Self::RecoveryManual,
            "recovery_not_delivery" => Self::RecoveryNotDelivery,
            "delivery_moved" => Self::DeliveryMoved,
            "checkout_moved" => Self::CheckoutMoved,
            "saved_not_recorded_busy" => Self::SavedNotRecordedBusy,
            "unspecified" => Self::Unspecified,
            _ => return None,
        })
    }

    /// `{file}` is replaced by the one explicit display name, isolated by the page.
    pub fn summary(self) -> (&'static str, &'static str) {
        match self {
            Self::SaveOrDiscardChanges => (
                "Your changes to {file} have not been saved.",
                "你对 {file} 的更改尚未保存。",
            ),
            Self::FinishEditing => (
                "An edit in {file} has not finished.",
                "{file} 中的编辑尚未完成。",
            ),
            Self::WaitForSave => (
                "The current save has not finished.",
                "当前保存尚未完成。",
            ),
            Self::SignIn => (
                "You are not signed in.",
                "当前未登录。",
            ),
            Self::AlreadyDone => (
                "This was already done.",
                "此操作已经完成。",
            ),
            Self::Folder => (
                "This folder cannot be used.",
                "无法使用此文件夹。",
            ),
            Self::FileChanged => (
                "The file changed since you looked.",
                "自你上次查看后文件已变化。",
            ),
            Self::LineEndings => (
                "The project's `.gitattributes` settings would change this file.",
                "项目的 `.gitattributes` 设置会更改此文件。",
            ),
            Self::PersonOnly => (
                "Only a person can take this step.",
                "只有本人可以执行此步骤。",
            ),
            Self::CloseComparison => (
                "A comparison is open.",
                "当前有一个已打开的对比。",
            ),
            Self::SelectItem => (
                "No local Work Item is selected.",
                "尚未选择本地工作项。",
            ),
            Self::ProjectUnavailable => (
                "The local project is not open.",
                "本地项目未打开。",
            ),
            Self::CheckoutChanged => (
                "The project changed since you looked.",
                "自你上次查看后项目已变化。",
            ),
            Self::WaitForOperation => (
                "Another Tickets operation is running.",
                "另一个工作项操作正在运行。",
            ),
            Self::ItemUnavailable => (
                "This Work Item is not available locally.",
                "此工作项在本地不可用。",
            ),
            Self::RecoveryManual => (
                "This recovery archive must be handled by hand.",
                "此恢复归档需要手动处理。",
            ),
            Self::RecoveryNotDelivery => (
                "This recovery archive is not an unfinished delivery.",
                "此恢复归档不是未完成的交付。",
            ),
            Self::DeliveryMoved => (
                "The delivery target moved.",
                "交付目标已变化。",
            ),
            Self::CheckoutMoved => (
                "The checkout is not at the starting version.",
                "当前检出不在起始版本。",
            ),
            Self::SavedNotRecordedBusy => (
                "Your file is saved. Another program was using the project, so it has not been recorded as a version yet.",
                "文件已保存。另一个程序当时正在使用此项目，因此尚未记录为版本。",
            ),
            Self::Unspecified => (
                "This cannot be done right now.",
                "现在无法执行此操作。",
            ),
        }
    }

    pub fn next(self) -> (&'static str, &'static str) {
        match self {
            Self::SaveOrDiscardChanges => (
                "Save or discard them, then try again.",
                "请保存或放弃更改，然后重试。",
            ),
            Self::FinishEditing => (
                "Finish or cancel it, then try again.",
                "请完成或取消编辑，然后重试。",
            ),
            Self::WaitForSave | Self::WaitForOperation => (
                "Wait for it to finish, then try again.",
                "请等待其完成，然后重试。",
            ),
            Self::SignIn => (
                "Sign in, then try again.",
                "请登录后重试。",
            ),
            Self::AlreadyDone => (
                "Refresh to see the current state.",
                "请刷新以查看当前状态。",
            ),
            Self::Folder => (
                "Choose a new or empty folder outside the project, then try again.",
                "请选择项目外的一个新文件夹或空文件夹，然后重试。",
            ),
            Self::FileChanged => (
                "Review the file, then try again.",
                "请检查文件，然后重试。",
            ),
            Self::LineEndings => (
                "Ask whoever set up the project to update `.gitattributes` or `.git/info/attributes`, then try again.",
                "请让项目的设置者更新 `.gitattributes` 或 `.git/info/attributes`，然后重试。",
            ),
            Self::PersonOnly => (
                "Ask a person to take this step.",
                "请让本人执行此步骤。",
            ),
            Self::CloseComparison => (
                "Close it, then try again.",
                "请关闭后再重试。",
            ),
            Self::SelectItem => (
                "Choose one, then try again.",
                "请选择一个，然后重试。",
            ),
            Self::ProjectUnavailable => (
                "Reopen the project, then try again.",
                "请重新打开项目，然后重试。",
            ),
            Self::CheckoutChanged => (
                "Refresh, then try again.",
                "请刷新后重试。",
            ),
            Self::ItemUnavailable => (
                "Refresh, then choose an available Work Item.",
                "请刷新后选择可用的工作项。",
            ),
            Self::RecoveryManual => (
                "Open the recovery folder and handle it by hand.",
                "请打开恢复文件夹并手动处理。",
            ),
            Self::RecoveryNotDelivery => (
                "Close it and choose an unfinished delivery.",
                "请关闭它并选择未完成的交付。",
            ),
            Self::DeliveryMoved => (
                "Refresh and inspect the delivery before trying again.",
                "请刷新并检查交付后再重试。",
            ),
            Self::CheckoutMoved => (
                "Return to the starting version, then try again.",
                "请回到起始版本，然后重试。",
            ),
            Self::SavedNotRecordedBusy => (
                "Wait a moment, then use Retry to record it.",
                "请稍等片刻，然后重试记录。",
            ),
            Self::Unspecified => (
                "Open Technical details for the original message.",
                "请打开“技术详情”查看原始信息。",
            ),
        }
    }
}

/// One page error: a typed situation, an optional closed-set refusal, and the exact original
/// text behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageError {
    pub situation: Situation,
    /// Set only for a rule refusal; its summary comes from [`RefusalReason`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<RefusalReason>,
    /// One display name the summary may use (a design's file name, never a full path).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub details: String,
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

    /// A non-refusal situation; its summary and next step come from [`Situation`].
    pub fn new(situation: Situation, details: impl Into<String>) -> Self {
        Self { situation, refusal: None, file: None, details: details.into() }
    }

    /// A rule refusal with a closed-set summary.
    pub fn refused(reason: RefusalReason, details: impl Into<String>) -> Self {
        Self { situation: Situation::Refused, refusal: Some(reason), file: None, details: details.into() }
    }

    /// A rule refusal that names one display name (a basename, never a full path).
    pub fn refused_file(reason: RefusalReason, file: &str, details: impl Into<String>) -> Self {
        Self {
            situation: Situation::Refused,
            refusal: Some(reason),
            file: display_file_name(file),
            details: details.into(),
        }
    }

    /// A write may have been only partly done.
    pub fn incomplete(details: impl Into<String>) -> Self {
        Self::new(Situation::Incomplete, details)
    }

    /// A provably read-only operation failed.
    pub fn unknown(details: impl Into<String>) -> Self {
        Self::new(Situation::Unknown, details)
    }

    /// The last write did not finish; the page offers Recover.
    pub fn interrupted(details: impl Into<String>) -> Self {
        Self::new(Situation::Interrupted, details)
    }

    /// A non-refusal situation with a refusal-style closed summary (for example unsupported
    /// checkout attributes under `project_unusable`).
    pub fn with_refusal(mut self, reason: RefusalReason) -> Self {
        self.refusal = Some(reason);
        self
    }

    /// The localized summary and next step. Only closed-set words and one isolated display name
    /// can appear here; `details` never does.
    pub fn localized(&self, zh: bool) -> (String, String) {
        let (summary, next) = if let Some(reason) = self.refusal {
            (reason.summary(), reason.next())
        } else {
            (self.situation.summary(), self.situation.next())
        };
        let summary = if zh { summary.1 } else { summary.0 }.replace(
            "{file}",
            &self.file.as_deref().map_or_else(
                || if zh { "此文件" } else { "this file" }.to_string(),
                |file| format!("\u{2068}{file}\u{2069}"),
            ),
        );
        (summary, if zh { next.1 } else { next.0 }.to_string())
    }

    /// A record attempt that failed. The save itself is safe, so every failure that is not a
    /// different known situation reads as `not_recorded`.
    pub fn of_record(error: &ActionError) -> Self {
        let situation = match error {
            ActionError::Git(GitError::Busy { .. }) => Situation::Busy,
            ActionError::Lock(LockError::Busy { .. }) | ActionError::Lock(LockError::Io { .. }) => Situation::Busy,
            ActionError::Identity(_) | ActionError::Git(GitError::Identity(_)) => Situation::Identity,
            ActionError::Dirty(_) => Situation::ForeignChanges,
            ActionError::UnsafeConfiguration(_) | ActionError::Format(_) => Situation::ProjectUnusable,
            ActionError::Refused { .. } => Situation::Refused,
            _ => Situation::NotRecorded,
        };
        match error {
            ActionError::Refused { reason, message } => Self::refused(*reason, message),
            ActionError::UnsupportedCheckout(message) => {
                Self::new(Situation::ProjectUnusable, message).with_refusal(RefusalReason::LineEndings)
            }
            ActionError::Git(GitError::Busy { .. })
            | ActionError::Lock(LockError::Busy { .. })
            | ActionError::Lock(LockError::Io { .. }) => {
                Self::new(Situation::Busy, error.to_string()).with_refusal(RefusalReason::SavedNotRecordedBusy)
            }
            _ => Self::new(situation, error.to_string()),
        }
    }

    pub fn of_git(error: &GitError) -> Self {
        Self::new(Situation::of_git(error), error.to_string())
    }

    pub fn of_store(error: &StoreError) -> Self {
        Self::new(Situation::of_store(error), error.to_string())
    }

    pub fn of_action(error: &ActionError) -> Self {
        match error {
            ActionError::Refused { reason, message } => Self::refused(*reason, message),
            ActionError::UnsupportedCheckout(message) => {
                Self::new(Situation::ProjectUnusable, message).with_refusal(RefusalReason::LineEndings)
            }
            _ => Self::new(Situation::of_action(error), error.to_string()),
        }
    }

    pub fn of_work_items(error: &WorkItemsError) -> Self {
        match error {
            WorkItemsError::Action(error) => Self::of_action(error),
            _ => Self::new(Situation::of_work_items(error), error.to_string()),
        }
    }

    pub fn of_contribution(error: &ContributionError) -> Self {
        match error {
            ContributionError::Refused { reason, message } => Self::refused(*reason, message),
            ContributionError::Action(error) => Self::of_action(error),
            _ => Self::new(Situation::of_contribution(error), error.to_string()),
        }
    }

    pub fn of_check(error: &CheckError) -> Self {
        Self::new(Situation::of_check(error), error.to_string())
    }

    pub fn of_delivery_snapshot(error: &DeliverySnapshotError) -> Self {
        Self::new(Situation::of_delivery_snapshot(error), error.details())
    }
}

/// One safe display name: the last component, no separators or control characters.
fn display_file_name(file: &str) -> Option<String> {
    let file = file.rsplit(['/', '\\']).next().unwrap_or(file).trim();
    let file: String = file.chars().filter(|character| !character.is_control()).take(128).collect();
    (!file.is_empty()).then_some(file)
}

impl Situation {
    pub(crate) fn of_git(error: &GitError) -> Self {
        match error {
            GitError::Unavailable(_) => Self::GitMissing,
            GitError::Busy { .. } => Self::Busy,
            // A failed Git command may follow a write whose position is unknown.
            GitError::Failed { .. } => Self::Incomplete,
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
            // A store I/O failure may follow a write whose position is unknown.
            StoreError::Io(_) => Self::Incomplete,
            StoreError::GitMissing(_) => Self::GitMissing,
        }
    }

    pub(crate) fn of_action(error: &ActionError) -> Self {
        match error {
            ActionError::Git(error) => Self::of_git(error),
            ActionError::Lock(error) => Self::of_lock(error),
            ActionError::UnsafeConfiguration(_) => Self::ProjectUnusable,
            ActionError::UnsupportedCheckout(_) => Self::ProjectUnusable,
            ActionError::Dirty(_) => Self::ForeignChanges,
            ActionError::Identity(_) => Self::Identity,
            // These can follow a partial write.
            ActionError::Path(_) | ActionError::Io(_) | ActionError::Verification(_) => Self::Incomplete,
            ActionError::Refused { .. } => Self::Refused,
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
            IntegrationError::Invalid(_) | IntegrationError::Io(_) => Self::Incomplete,
        }
    }

    fn of_contribution(error: &ContributionError) -> Self {
        match error {
            ContributionError::Store(error) => Self::of_store(error),
            ContributionError::Git(error) => Self::of_git(error),
            ContributionError::Action(error) => Self::of_action(error),
            ContributionError::Stale(_) => Self::Changed,
            ContributionError::Refused { .. } => Self::Refused,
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
            // These are bounded reads of an already-recorded snapshot.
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
            IntegrationError::Invalid(_) | IntegrationError::Io(_) => Situation::Incomplete,
        }
    }
}

/// Classify a delivery refusal that has a typed Git origin.
impl From<&DeliveryError> for Situation {
    fn from(error: &DeliveryError) -> Self {
        match error {
            DeliveryError::Git(error) => Situation::of_git(error),
            DeliveryError::Lock(error) => Situation::of_lock(error),
            DeliveryError::Invalid(_) | DeliveryError::Io(_) => Situation::Incomplete,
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
            Situation::Incomplete,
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
        assert_eq!(PageError::refused(RefusalReason::Unspecified, "no").situation, Situation::Refused);
        assert_eq!(Situation::of_git(&failed("fatal: something else")), Situation::Incomplete);
    }

    #[test]
    fn a_refusal_summary_uses_only_the_closed_set_and_isolates_one_file_name() {
        let error = PageError::refused_file(
            RefusalReason::SaveOrDiscardChanges,
            "C:\\work\\Box.sc",
            "Save or discard your changes to C:\\work\\Box.sc first; this operation updates this window's files",
        );
        let (summary, next) = error.localized(false);
        assert_eq!(summary, "Your changes to \u{2068}Box.sc\u{2069} have not been saved.");
        assert_eq!(next, "Save or discard them, then try again.");
        assert!(error.details.contains("C:\\work\\Box.sc"));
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
