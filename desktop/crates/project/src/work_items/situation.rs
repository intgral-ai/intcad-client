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
    /// The project has changes IntCAD did not make.
    ForeignChanges,
    /// Git is not installed or cannot run.
    GitMissing,
    /// The installed Git is below the required floor.
    GitTooOld,
    /// The Git version probe did not return a usable version.
    GitVersionUnknown,
    /// The design was saved but not recorded as a version.
    NotRecorded,
    /// The checkout has saved changes that would not be part of this write, and Record now
    /// can record all of them.
    UnrecordedChanges,
    /// The checkout has changes IntCAD did not make or cannot record from here.
    OtherProjectChanges,
    /// The checkout is in an unfinished merge, rebase or conflict state from outside IntCAD.
    UnfinishedProject,
    /// This task's delivery was undone and the task has not changed since.
    DeliveryUndone,
    /// The delivery target is open in another checkout, so this window cannot deliver into it.
    DeliveryTargetOpen,
    /// Something changed since the page looked.
    Changed,
    /// The project is not a usable Work Items repository.
    ProjectUnusable,
    /// Git has no author name and email for version records.
    Identity,
    /// Reading the project history took too long.
    Slow,
    /// Admission could not read the project folder before starting a write.
    CheckoutRead,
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
            Self::GitTooOld => "git_too_old",
            Self::GitVersionUnknown => "git_version_unknown",
            Self::NotRecorded => "not_recorded",
            Self::UnrecordedChanges => "unrecorded_changes",
            Self::OtherProjectChanges => "other_project_changes",
            Self::UnfinishedProject => "unfinished_project",
            Self::DeliveryUndone => "delivery_undone",
            Self::DeliveryTargetOpen => "delivery_target_open",
            Self::Changed => "changed",
            Self::ProjectUnusable => "project_unusable",
            Self::Identity => "identity",
            Self::Slow => "slow",
            Self::CheckoutRead => "checkout_read",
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
            "git_too_old" => Self::GitTooOld,
            "git_version_unknown" => Self::GitVersionUnknown,
            "not_recorded" => Self::NotRecorded,
            "unrecorded_changes" => Self::UnrecordedChanges,
            "other_project_changes" => Self::OtherProjectChanges,
            "unfinished_project" => Self::UnfinishedProject,
            "delivery_undone" => Self::DeliveryUndone,
            "delivery_target_open" => Self::DeliveryTargetOpen,
            "changed" => Self::Changed,
            "project_unusable" => Self::ProjectUnusable,
            "identity" => Self::Identity,
            "slow" => Self::Slow,
            "checkout_read" => Self::CheckoutRead,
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
                "The project has changes IntCAD did not make.",
                "项目中存在并非 IntCAD 所做的更改。",
            ),
            Self::GitMissing => (
                "Git is not installed.",
                "未安装 Git。",
            ),
            Self::GitTooOld => (
                "The installed Git is too old.",
                "已安装的 Git 版本过旧。",
            ),
            Self::GitVersionUnknown => (
                "IntCAD could not determine the Git version.",
                "IntCAD 无法确定 Git 的版本。",
            ),
            Self::NotRecorded => (
                "Your file is saved. It has not been recorded as a version yet.",
                "文件已保存，但尚未记录为版本。",
            ),
            Self::UnrecordedChanges => (
                "The project has saved changes that are not recorded yet.",
                "项目中存在已保存但尚未记录的更改。",
            ),
            Self::OtherProjectChanges => (
                "The project folder has changes IntCAD did not make or cannot record from here.",
                "项目文件夹中有 IntCAD 未做或无法从这里记录的更改。",
            ),
            Self::UnfinishedProject => (
                "The project folder is in an unfinished state from outside IntCAD.",
                "项目文件夹处于由外部操作留下的未完成状态。",
            ),
            Self::DeliveryUndone => (
                "This task's delivery was undone and the task has not changed since.",
                "此任务的交付已被撤销，且任务此后没有更改。",
            ),
            Self::DeliveryTargetOpen => (
                "The main design is open in another tab or window.",
                "主设计已在另一个标签页或窗口中打开。",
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
            Self::CheckoutRead => (
                "The project folder could not be checked.",
                "无法检查项目文件夹。",
            ),
            Self::Interrupted => (
                "An earlier IntCAD change did not finish.",
                "之前的一次 IntCAD 更改未完成。",
            ),
            Self::Incomplete => (
                "We couldn't verify what changed.",
                "无法确认发生了哪些更改。",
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
                "Wait for the other operation to finish, then try again.",
                "请等另一个操作完成后重试。",
            ),
            Self::ForeignChanges => (
                "Use Recover, or review the files, then try again.",
                "请使用“恢复”，或检查这些文件，然后重试。",
            ),
            Self::GitMissing | Self::GitVersionUnknown => (
                "Install a current version of Git, then restart IntCAD.",
                "请安装最新版 Git，然后重启 IntCAD。",
            ),
            Self::GitTooOld => (
                "Install a newer version of Git, then restart IntCAD.",
                "请安装较新版本的 Git，然后重启 IntCAD。",
            ),
            Self::NotRecorded => (
                "Use Recover or Record now to record the saved file.",
                "请使用“恢复”或“立即记录”来记录已保存的文件。",
            ),
            Self::UnrecordedChanges => (
                "Use Record now to record the saved changes, then try again.",
                "请使用“立即记录”记录这些已保存的更改，然后重试。",
            ),
            Self::OtherProjectChanges => (
                "Finish or put back those changes in the folder, then try again.",
                "请在文件夹中完成或放回这些更改，然后重试。",
            ),
            Self::UnfinishedProject => (
                "Ask whoever manages the folder to finish or undo that operation, then try again.",
                "请让管理此文件夹的人完成或撤销该操作，然后重试。",
            ),
            Self::DeliveryUndone => (
                "Change the task and review it again, or restore the delivered files from the task's history.",
                "请更改任务后重新审查，或从任务历史中恢复已交付的文件。",
            ),
            Self::DeliveryTargetOpen => (
                "Switch to the main design's tab, then deliver again.",
                "请切换到主设计的标签页，然后重新交付。",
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
            Self::CheckoutRead | Self::Unknown => (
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
    /// A saved file was not recorded; Retry attempts it again.
    SavedNotRecorded,
    /// Other project changes blocked recording the saved file.
    SavedNotRecordedForeignChanges,
    /// A saved file was not recorded because another program held the repository.
    SavedNotRecordedBusy,
    /// A saved file was not recorded and retrying it cannot succeed.
    SavedNotRecordedNoRetry,
    SavedDesignName,
    PublishOpenTask,
    /// An explicit Record now did not record the project changes and cannot be retried as a
    /// saved design.
    RecordNowNoRetry,
    RecordUnverified,
    SaveUnverified,
    SaveReadOnly,
    SaveChangedOnDisk,
    RecordFilesIncomplete,
    RecordOpenDesign,
    RecordUnfinishedProject,
    /// The contribution name is empty, too long, or contains forbidden characters.
    ContributionLabel,
    /// The requested name is already used.
    NameTaken,
    /// A conflicting file has no choice yet.
    ChooseEachFile,
    /// There is nothing to record.
    NothingToRecord,
    /// There is nothing to recover.
    NothingToRecover,
    /// The selected item is no longer in the displayed list.
    ItemNoLongerListed,
    /// The comparison was closed.
    ComparisonClosed,
    /// No version was selected.
    SelectVersion,
    /// The selected version cannot be undone this way.
    CannotUndo,
    /// The preview or review is not ready yet.
    NotReady,
    /// Starting the operation failed; retry is safe.
    TryAgain,
    /// The saved version needs an explicit replacement confirmation.
    ConfirmReplacement,
    /// A merge parent must be chosen.
    SelectMainline,
    /// The item belongs to a goal, so the goal must accept it first.
    ItemInGoal,
    /// The change carries a goal's own work, so the goal must accept it first.
    GoalWork,
    /// New work was started from a goal's own copy instead of the destination.
    NewWorkFromMain,
    /// Entered information is missing or invalid.
    InvalidInput,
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
            Self::SavedNotRecorded => "saved_not_recorded",
            Self::SavedNotRecordedForeignChanges => "saved_not_recorded_foreign_changes",
            Self::SavedNotRecordedBusy => "saved_not_recorded_busy",
            Self::SavedNotRecordedNoRetry => "saved_not_recorded_no_retry",
            Self::SavedDesignName => "saved_design_name",
            Self::PublishOpenTask => "publish_open_task",
            Self::RecordNowNoRetry => "record_now_no_retry",
            Self::RecordUnverified => "record_unverified",
            Self::SaveUnverified => "save_unverified",
            Self::SaveReadOnly => "save_read_only",
            Self::SaveChangedOnDisk => "save_changed_on_disk",
            Self::RecordFilesIncomplete => "record_files_incomplete",
            Self::RecordOpenDesign => "record_open_design",
            Self::RecordUnfinishedProject => "record_unfinished_project",
            Self::ContributionLabel => "contribution_label",
            Self::NameTaken => "name_taken",
            Self::ChooseEachFile => "choose_each_file",
            Self::NothingToRecord => "nothing_to_record",
            Self::NothingToRecover => "nothing_to_recover",
            Self::ItemNoLongerListed => "item_no_longer_listed",
            Self::ComparisonClosed => "comparison_closed",
            Self::SelectVersion => "select_version",
            Self::CannotUndo => "cannot_undo",
            Self::NotReady => "not_ready",
            Self::TryAgain => "try_again",
            Self::ConfirmReplacement => "confirm_replacement",
            Self::SelectMainline => "select_mainline",
            Self::ItemInGoal => "item_in_goal",
            Self::GoalWork => "goal_work",
            Self::NewWorkFromMain => "new_work_from_main",
            Self::InvalidInput => "invalid_input",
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
            "saved_not_recorded" => Self::SavedNotRecorded,
            "saved_not_recorded_foreign_changes" => Self::SavedNotRecordedForeignChanges,
            "saved_not_recorded_busy" => Self::SavedNotRecordedBusy,
            "saved_not_recorded_no_retry" => Self::SavedNotRecordedNoRetry,
            "saved_design_name" => Self::SavedDesignName,
            "publish_open_task" => Self::PublishOpenTask,
            "record_now_no_retry" => Self::RecordNowNoRetry,
            "record_unverified" => Self::RecordUnverified,
            "save_unverified" => Self::SaveUnverified,
            "save_read_only" => Self::SaveReadOnly,
            "save_changed_on_disk" => Self::SaveChangedOnDisk,
            "record_files_incomplete" => Self::RecordFilesIncomplete,
            "record_open_design" => Self::RecordOpenDesign,
            "record_unfinished_project" => Self::RecordUnfinishedProject,
            "contribution_label" => Self::ContributionLabel,
            "name_taken" => Self::NameTaken,
            "choose_each_file" => Self::ChooseEachFile,
            "nothing_to_record" => Self::NothingToRecord,
            "nothing_to_recover" => Self::NothingToRecover,
            "item_no_longer_listed" => Self::ItemNoLongerListed,
            "comparison_closed" => Self::ComparisonClosed,
            "select_version" => Self::SelectVersion,
            "cannot_undo" => Self::CannotUndo,
            "not_ready" => Self::NotReady,
            "try_again" => Self::TryAgain,
            "confirm_replacement" => Self::ConfirmReplacement,
            "select_mainline" => Self::SelectMainline,
            "item_in_goal" => Self::ItemInGoal,
            "goal_work" => Self::GoalWork,
            "new_work_from_main" => Self::NewWorkFromMain,
            "invalid_input" => Self::InvalidInput,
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
                "The project's file settings would change this file.",
                "项目的文件设置会更改此文件。",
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
                "The open project is not at the starting version.",
                "当前项目不在起始版本。",
            ),
            Self::SavedNotRecorded => (
                "Your file is saved. It has not been recorded as a version yet.",
                "文件已保存，但尚未记录为版本。",
            ),
            Self::SavedNotRecordedForeignChanges => (
                "Your file is saved. Other project changes blocked recording it.",
                "文件已保存。项目中的其他更改阻止了记录。",
            ),
            Self::SavedNotRecordedBusy => (
                "Your file is saved. Another program was using the project, so it has not been recorded as a version yet.",
                "文件已保存。另一个程序当时正在使用此项目，因此尚未记录为版本。",
            ),
            Self::SavedNotRecordedNoRetry | Self::SavedDesignName => (
                "Your change was saved but could not be recorded.",
                "更改已保存，但无法记录。",
            ),
            Self::PublishOpenTask => Self::CheckoutMoved.summary(),
            Self::RecordUnverified | Self::SaveUnverified => Situation::Incomplete.summary(),
            Self::SaveReadOnly => ("The design is read-only.", "此设计为只读。"),
            Self::SaveChangedOnDisk => ("The file changed on disk.", "磁盘上的文件已更改。"),
            Self::RecordFilesIncomplete => (
                "Your change was recorded, but some project files may be incomplete.",
                "你的更改已记录，但部分项目文件可能不完整。",
            ),
            Self::RecordOpenDesign => (
                "Your saved design was not recorded.",
                "已保存的设计尚未记录。",
            ),
            Self::RecordUnfinishedProject => (
                "Your design was saved but not recorded. An operation outside IntCAD has not finished.",
                "设计已保存但尚未记录。IntCAD 之外的操作尚未完成。",
            ),
            Self::RecordNowNoRetry => (
                "Record now did not record the project changes.",
                "“立即记录”未能记录项目更改。",
            ),
            Self::ContributionLabel => (
                "The name is not allowed.",
                "此名称不可用。",
            ),
            Self::NameTaken => (
                "That name is already used.",
                "该名称已被使用。",
            ),
            Self::ChooseEachFile => (
                "A file still needs a choice.",
                "还有文件尚未选择。",
            ),
            Self::NothingToRecord => (
                "There is nothing to record.",
                "没有需要记录的内容。",
            ),
            Self::NothingToRecover => (
                "There is nothing to recover.",
                "没有需要恢复的内容。",
            ),
            Self::ItemNoLongerListed => (
                "That item is no longer listed.",
                "该项目已不在列表中。",
            ),
            Self::ComparisonClosed => (
                "The comparison was closed.",
                "对比已关闭。",
            ),
            Self::SelectVersion => (
                "No version is selected.",
                "尚未选择版本。",
            ),
            Self::CannotUndo => (
                "The selected version cannot be undone this way.",
                "无法用这种方式撤销所选版本。",
            ),
            Self::NotReady => (
                "The preview is not ready yet.",
                "预览尚未准备好。",
            ),
            Self::TryAgain => (
                "This could not be started.",
                "此操作无法开始。",
            ),
            Self::ConfirmReplacement => (
                "The saved version needs confirmation before it replaces the current file.",
                "保存的版本需要确认后才能替换当前文件。",
            ),
            Self::SelectMainline => (
                "No version is selected.",
                "尚未选择版本。",
            ),
            Self::ItemInGoal => (
                "This Work Item is part of the goal {file}.",
                "此工作项属于目标 {file}。",
            ),
            Self::GoalWork => (
                "This change includes work of the goal {file} that has not been accepted.",
                "此更改包含目标 {file} 尚未验收的工作。",
            ),
            Self::NewWorkFromMain => (
                "New work starts from the main design.",
                "新工作从主设计开始。",
            ),
            Self::InvalidInput => (
                "Some information is missing or not valid.",
                "部分信息缺失或无效。",
            ),
            Self::Unspecified => (
                "This could not be done.",
                "此操作未能完成。",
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
                "Ask whoever set up the project to update its file settings, then try again.",
                "请让项目的设置者更新文件设置，然后重试。",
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
            Self::SavedNotRecorded => (
                "Use Retry to record it.",
                "请使用“重试”来记录。",
            ),
            Self::SavedNotRecordedForeignChanges => (
                "Review or put back those changes, then use Retry.",
                "请检查或放回这些更改，然后使用“重试”。",
            ),
            Self::SavedNotRecordedBusy => (
                "Wait for the other operation to finish, then use Retry to record it.",
                "请等另一个操作完成后，再使用“重试”来记录。",
            ),
            Self::SavedNotRecordedNoRetry => (
                "Save the design again, then try recording it.",
                "请重新保存设计，然后再次尝试记录。",
            ),
            Self::SavedDesignName | Self::PublishOpenTask => ("", ""),
            Self::SaveUnverified => (
                "Check the file on disk before saving again.",
                "请先检查磁盘上的文件，再重新保存。",
            ),
            Self::SaveReadOnly => ("Use Save As to save a copy.", "请使用“另存为”保存副本。"),
            Self::SaveChangedOnDisk => ("Review the changes on disk before saving.", "请先检查磁盘上的更改，再保存。"),
            Self::RecordUnverified | Self::RecordFilesIncomplete => (
                "Use Recover to check before trying again.",
                "请先使用“恢复”检查，再重试。",
            ),
            Self::RecordOpenDesign => (
                "Open the design you saved, then use Retry.",
                "请打开之前保存的设计，再选择“重试”。",
            ),
            Self::RecordUnfinishedProject => Situation::UnfinishedProject.next(),
            Self::RecordNowNoRetry => (
                "Refresh to check the project, then try again.",
                "请刷新以检查项目，然后重试。",
            ),
            Self::ContributionLabel => (
                "Use 1–64 characters without line breaks or control characters.",
                "请使用 1–64 个字符，且不要包含换行或控制字符。",
            ),
            Self::NameTaken => (
                "Choose another name.",
                "请选择另一个名称。",
            ),
            Self::ChooseEachFile => (
                "Choose current or incoming for every file.",
                "请为每个文件选择“当前”或“传入”。",
            ),
            Self::NothingToRecord => (
                "Refresh to check for changes.",
                "请刷新以检查更改。",
            ),
            Self::NothingToRecover => (
                "Refresh to check again.",
                "请刷新后重试。",
            ),
            Self::ItemNoLongerListed => (
                "Refresh and choose it again.",
                "请刷新后重新选择。",
            ),
            Self::ComparisonClosed => (
                "Refresh and open a new comparison.",
                "请刷新后重新打开对比。",
            ),
            Self::SelectVersion => (
                "Choose one of the listed versions.",
                "请选择一个列出的版本。",
            ),
            Self::CannotUndo => (
                "Choose another version or restore one file.",
                "请选择其他版本或恢复单个文件。",
            ),
            Self::NotReady => (
                "Wait for it, then try again.",
                "请稍等，然后重试。",
            ),
            Self::TryAgain => (
                "Try again. If it keeps happening, refresh.",
                "请重试。如果问题持续出现，请刷新。",
            ),
            Self::ConfirmReplacement => (
                "Confirm the replacement or keep the current file.",
                "请确认替换或保留当前文件。",
            ),
            Self::SelectMainline => (
                "Choose the first version to keep the current side.",
                "请选择第一个版本以保留当前侧。",
            ),
            Self::ItemInGoal | Self::GoalWork => (
                "Add it to the goal, then accept the goal.",
                "请将其添加到目标中，然后验收目标。",
            ),
            Self::NewWorkFromMain => (
                "Switch to the main design, then create it.",
                "请切换到主设计，然后创建。",
            ),
            Self::InvalidInput => (
                "Check what you entered, then try again.",
                "请检查输入内容，然后重试。",
            ),
            Self::Unspecified => (
                "Refresh and try again.",
                "请刷新后重试。",
            ),
        }
    }
}

impl Situation {
    pub const ALL: [Self; 20] = [
        Self::Busy, Self::ForeignChanges, Self::GitMissing, Self::GitTooOld, Self::GitVersionUnknown, Self::NotRecorded, Self::UnrecordedChanges,
        Self::OtherProjectChanges, Self::UnfinishedProject, Self::DeliveryUndone, Self::DeliveryTargetOpen, Self::Changed,
        Self::ProjectUnusable, Self::Identity, Self::Slow, Self::Interrupted, Self::Incomplete,
        Self::Refused, Self::Unknown, Self::CheckoutRead,
    ];

    pub fn action(self) -> Action {
        match self {
            Self::Busy => Action::RetryRead,
            Self::ForeignChanges => Action::Recover,
            Self::GitMissing | Self::GitTooOld | Self::GitVersionUnknown => Action::None,
            Self::NotRecorded | Self::UnrecordedChanges => Action::RecordNow,
            Self::OtherProjectChanges | Self::UnfinishedProject | Self::DeliveryUndone | Self::DeliveryTargetOpen => Action::None,
            Self::Changed => Action::Refresh,
            Self::ProjectUnusable => Action::Refresh,
            Self::Identity => Action::Identity,
            Self::Slow => Action::RetryRead,
            Self::Interrupted => Action::Recover,
            Self::Incomplete => Action::Recover,
            Self::Refused => Action::Refresh,
            Self::Unknown | Self::CheckoutRead => Action::RetryRead,
        }
    }
}

impl RefusalReason {
    pub const ALL: [Self; 51] = [
        Self::SaveOrDiscardChanges, Self::FinishEditing, Self::WaitForSave, Self::SignIn,
        Self::AlreadyDone, Self::Folder, Self::FileChanged, Self::LineEndings, Self::PersonOnly,
        Self::CloseComparison, Self::SelectItem, Self::ProjectUnavailable, Self::CheckoutChanged,
        Self::WaitForOperation, Self::ItemUnavailable, Self::RecoveryManual, Self::RecoveryNotDelivery,
        Self::DeliveryMoved, Self::CheckoutMoved, Self::SavedNotRecorded, Self::SavedNotRecordedForeignChanges,
        Self::SavedNotRecordedBusy, Self::SavedNotRecordedNoRetry, Self::SavedDesignName, Self::PublishOpenTask, Self::RecordNowNoRetry, Self::ContributionLabel,
        Self::RecordUnverified, Self::SaveUnverified, Self::SaveReadOnly, Self::SaveChangedOnDisk,
        Self::RecordFilesIncomplete, Self::RecordOpenDesign, Self::RecordUnfinishedProject,
        Self::NameTaken, Self::ChooseEachFile, Self::NothingToRecord, Self::NothingToRecover,
        Self::ItemNoLongerListed, Self::ComparisonClosed, Self::SelectVersion, Self::CannotUndo,
        Self::NotReady, Self::TryAgain, Self::ConfirmReplacement, Self::SelectMainline,
        Self::ItemInGoal, Self::GoalWork, Self::NewWorkFromMain,
        Self::InvalidInput, Self::Unspecified,
    ];

    pub fn action(self) -> Action {
        match self {
            Self::SaveOrDiscardChanges | Self::FinishEditing | Self::Folder
            | Self::LineEndings | Self::PersonOnly | Self::CloseComparison | Self::SelectItem
            | Self::ProjectUnavailable | Self::RecoveryManual | Self::RecoveryNotDelivery
            | Self::ChooseEachFile | Self::SelectVersion | Self::CannotUndo
            | Self::ConfirmReplacement | Self::SelectMainline | Self::InvalidInput
            | Self::ContributionLabel | Self::NameTaken
            | Self::ItemInGoal | Self::GoalWork | Self::NewWorkFromMain
            | Self::SavedNotRecordedNoRetry | Self::SavedDesignName | Self::PublishOpenTask | Self::RecordNowNoRetry | Self::RecordOpenDesign
            | Self::RecordUnfinishedProject => Action::None,
            Self::RecordUnverified | Self::RecordFilesIncomplete => Action::Recover,
            Self::SaveUnverified | Self::SaveReadOnly | Self::SaveChangedOnDisk => Action::None,
            Self::WaitForSave | Self::WaitForOperation | Self::NotReady | Self::TryAgain => Action::RetryRead,
            Self::SavedNotRecorded | Self::SavedNotRecordedForeignChanges | Self::SavedNotRecordedBusy => Action::Retry,
            Self::SignIn => Action::SignIn,
            Self::AlreadyDone | Self::FileChanged | Self::CheckoutChanged | Self::ItemUnavailable
            | Self::DeliveryMoved | Self::CheckoutMoved | Self::NothingToRecord
            | Self::NothingToRecover | Self::ItemNoLongerListed | Self::ComparisonClosed
            | Self::Unspecified => Action::Refresh,
        }
    }
}

/// The one button a notice may offer. Each code maps to an existing native page route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Run Work Items recovery.
    Recover,
    /// Retry the saved design whose record failed.
    Retry,
    /// Retry the read-only operation that failed.
    RetryRead,
    /// Refresh the Work Items page.
    Refresh,
    /// Record the saved file now.
    RecordNow,
    /// Open the account sign-in.
    SignIn,
    /// Open the Git identity form.
    Identity,
    /// No button; the next step is outside the notice.
    #[default]
    None,
}

impl Action {
    pub const ALL: [Self; 8] = [
        Self::Recover, Self::Retry, Self::RetryRead, Self::Refresh, Self::RecordNow, Self::SignIn, Self::Identity, Self::None,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Recover => "recover",
            Self::Retry => "retry",
            Self::RetryRead => "retry_read",
            Self::Refresh => "refresh",
            Self::RecordNow => "record_now",
            Self::SignIn => "sign_in",
            Self::Identity => "identity",
            Self::None => "none",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Some(match code {
            "recover" => Self::Recover,
            "retry" => Self::Retry,
            "retry_read" => Self::RetryRead,
            "refresh" => Self::Refresh,
            "record_now" => Self::RecordNow,
            "sign_in" => Self::SignIn,
            "identity" => Self::Identity,
            "none" => Self::None,
            _ => return None,
        })
    }
}

/// One safe display name. Construction keeps the final component and removes path separators,
/// control characters and bidi format/isolate characters, so no full path or override can enter a
/// summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct FileName(String);

impl FileName {
    pub fn new(path: &str) -> Option<Self> {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path).trim();
        let file: String = file.chars().filter(|character| !is_hidden(*character)).take(128).collect();
        let file = file.trim();
        (!file.is_empty() && file != "." && file != "..").then(|| Self(file.to_owned()))
    }

    /// A Work Item title as one display name. A title is text, not a path: separators stay,
    /// while control and bidi formatting characters are removed so it cannot break the sentence.
    pub fn title(title: &str) -> Option<Self> {
        let title: String = title.chars().filter(|character| !is_hidden(*character)).take(200).collect();
        let title = title.trim();
        (!title.is_empty()).then(|| Self(title.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Characters that would break a one-line display name: control codes and bidi overrides.
fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(character,
            '\u{061C}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
}

/// One page error: a typed situation, an optional closed-set refusal, the one action it offers,
/// and the exact original text behind it. Fields are private: summaries and next steps cannot be
/// supplied at runtime.
///
/// A summary cannot be written from outside:
/// ```compile_fail
/// let mut error = intcad_project::work_items::PageError::new(
///     intcad_project::work_items::Situation::Unknown,
///     "details",
/// );
/// error.details = "raw".to_string();
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageError {
    situation: Situation,
    #[serde(skip_serializing_if = "Option::is_none")]
    refusal: Option<RefusalReason>,
    action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<FileName>,
    details: String,
}

impl std::fmt::Display for PageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.details)
    }
}

impl PageError {
    pub fn situation(&self) -> Situation { self.situation }
    pub fn refusal(&self) -> Option<RefusalReason> { self.refusal }
    pub fn action(&self) -> Action { self.action }
    pub fn file(&self) -> Option<&str> { self.file.as_ref().map(FileName::as_str) }
    pub fn details(&self) -> &str { &self.details }

    /// Whether the original technical text contains `needle` (tests and diagnostics).
    pub fn contains(&self, needle: &str) -> bool {
        self.details.contains(needle)
    }

    /// A non-refusal situation; its summary, next step and action come from [`Situation`].
    pub fn new(situation: Situation, details: impl Into<String>) -> Self {
        Self { situation, refusal: None, action: situation.action(), file: None, details: details.into() }
    }

    /// A rule refusal with a closed-set summary and action.
    pub fn refused(reason: RefusalReason, details: impl Into<String>) -> Self {
        Self {
            situation: Situation::Refused,
            refusal: Some(reason),
            action: reason.action(),
            file: None,
            details: details.into(),
        }
    }

    /// A rule refusal that names one safe display name.
    pub fn refused_file(reason: RefusalReason, file: &str, details: impl Into<String>) -> Self {
        Self {
            situation: Situation::Refused,
            refusal: Some(reason),
            action: reason.action(),
            file: FileName::new(file),
            details: details.into(),
        }
    }

    /// A rule refusal that names one Work Item title, which is text rather than a file path.
    pub fn refused_title(reason: RefusalReason, title: &str, details: impl Into<String>) -> Self {
        Self {
            situation: Situation::Refused,
            refusal: Some(reason),
            action: reason.action(),
            file: FileName::title(title),
            details: details.into(),
        }
    }

    /// A write may have been only partly done; the notice offers Recover.
    pub fn incomplete(details: impl Into<String>) -> Self {
        Self::new(Situation::Incomplete, details)
    }

    pub fn unverified_record(details: impl Into<String>) -> Self {
        Self::incomplete(details).with_refusal(RefusalReason::RecordUnverified)
    }

    pub fn incomplete_record_files(details: impl Into<String>) -> Self {
        Self::incomplete(details).with_refusal(RefusalReason::RecordFilesIncomplete)
    }

    /// A provably read-only operation failed; the notice offers Retry.
    pub fn unknown(details: impl Into<String>) -> Self {
        Self::new(Situation::Unknown, details)
    }

    /// The last write did not finish; the notice offers Recover.
    pub fn interrupted(details: impl Into<String>) -> Self {
        Self::new(Situation::Interrupted, details)
    }

    /// A closed summary on another situation (for example unsupported checkout attributes under
    /// `project_unusable`).
    pub(crate) fn with_refusal(mut self, reason: RefusalReason) -> Self {
        self.refusal = Some(reason);
        self.action = reason.action();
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
            &self.file.as_ref().map_or_else(
                || if zh { "此文件" } else { "this file" }.to_string(),
                |file| format!("\u{2068}{}\u{2069}", file.as_str()),
            ),
        );
        (summary, if zh { next.1 } else { next.0 }.to_string())
    }

    /// A record attempt that failed. The save itself is safe, so every failure that is not a
    /// different known situation reads as `not_recorded`.
    pub fn of_record(error: &ActionError) -> Self {
        let situation = match error {
            ActionError::Git(GitError::Busy { .. }) => Situation::Busy,
            ActionError::Lock(LockError::Busy { .. }) => Situation::Busy,
            // A failed lock acquisition happens before any write, so the saved file is simply
            // not recorded, never possibly published.
            ActionError::Lock(LockError::Io { .. }) => Situation::NotRecorded,
            ActionError::Identity(_) | ActionError::Git(GitError::Identity(_)) => Situation::Identity,
            ActionError::Dirty(_) | ActionError::OtherChanges(_) | ActionError::UnfinishedChanges(_) => Situation::ForeignChanges,
            ActionError::UnsafeConfiguration(_) | ActionError::Format(_) => Situation::ProjectUnusable,
            ActionError::Refused { .. } => Situation::Refused,
            _ => Situation::NotRecorded,
        };
        match error {
            ActionError::Refused { reason, message } => Self::refused(*reason, message),
            ActionError::UnsupportedCheckout(message) => {
                Self::new(Situation::ProjectUnusable, message).with_refusal(RefusalReason::LineEndings)
            }
            ActionError::Git(GitError::Busy { .. }) | ActionError::Lock(LockError::Busy { .. }) => {
                Self::new(Situation::Busy, error.to_string()).with_refusal(RefusalReason::SavedNotRecordedBusy)
            }
            _ => Self::new(situation, error.to_string()),
        }
    }

    pub fn of_git(error: &GitError) -> Self {
        Self::new(Situation::of_git(error), error.to_string())
    }

    /// A provably read-only Git operation. A failed command did not write, so it never claims
    /// a partial write or offers recovery.
    pub fn of_git_read(error: &GitError) -> Self {
        Self::new(Situation::of_git_read(error), error.to_string())
    }

    /// The status of a record attempt: Retry only the saved design whose record failed,
    /// Identity for a missing Git identity, and no retry action when the failure is not
    /// retryable.
    pub fn of_record_status(
        situation: Situation,
        retryable: bool,
        identity: bool,
        details: impl Into<String>,
    ) -> Self {
        Self::of_record_status_for(true, situation, retryable, identity, details)
    }

    /// The status of a record attempt, with the one native fact the page needs to choose a
    /// control that can succeed: whether the failed attempt was a saved design (Retry) or an
    /// explicit Record now (`saved_design == false`, never a saved-design retry).
    pub fn of_record_status_for(
        saved_design: bool,
        situation: Situation,
        retryable: bool,
        identity: bool,
        details: impl Into<String>,
    ) -> Self {
        if matches!(situation, Situation::Incomplete | Situation::Interrupted) {
            return Self::unverified_record(details);
        }
        if situation == Situation::UnfinishedProject {
            return Self::new(situation, details).with_refusal(RefusalReason::RecordUnfinishedProject);
        }
        if situation == Situation::Changed {
            return Self::new(situation, details);
        }
        if !retryable && matches!(situation, Situation::CheckoutRead | Situation::Slow) {
            return Self::new(situation, details);
        }
        if identity {
            let mut error = Self::new(Situation::Identity, details);
            error.action = Action::Identity;
            return error;
        }
        if !saved_design {
            if matches!(situation, Situation::Unknown | Situation::Slow | Situation::CheckoutRead | Situation::Busy) {
                return Self::new(situation, details);
            }
            let mut error = match situation {
                Situation::NotRecorded => {
                    Self::new(situation, details).with_refusal(RefusalReason::RecordNowNoRetry)
                }
                _ => Self::new(situation, details),
            };
            error.action = Action::None;
            return error;
        }
        if retryable {
            let mut error = match situation {
                Situation::NotRecorded => Self::new(situation, details).with_refusal(RefusalReason::SavedNotRecorded),
                Situation::ForeignChanges => Self::new(situation, details).with_refusal(RefusalReason::SavedNotRecordedForeignChanges),
                Situation::Busy => Self::new(situation, details).with_refusal(RefusalReason::SavedNotRecordedBusy),
                _ => Self::new(situation, details),
            };
            error.action = Action::Retry;
            return error;
        }
        match situation {
            Situation::NotRecorded => {
                Self::new(situation, details).with_refusal(RefusalReason::SavedNotRecordedNoRetry)
            }
            Situation::Incomplete | Situation::Interrupted => Self::new(situation, details),
            _ => {
                let mut error = Self::new(situation, details);
                error.action = Action::None;
                error
            }
        }
    }

    pub fn of_store(error: &StoreError) -> Self {
        Self::new(Situation::of_store(error), error.to_string())
    }

    pub fn of_store_read(error: &StoreError) -> Self {
        Self::new(Situation::of_store_read(error), error.to_string())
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

    pub fn of_check_read(error: &CheckError) -> Self {
        Self::new(Situation::of_check_read(error), error.to_string())
    }

    pub fn of_integration_read(error: &IntegrationError) -> Self {
        Self::new(Situation::of_integration_read(error), error.to_string())
    }

    pub fn of_action_read(error: &ActionError) -> Self {
        Self::new(Situation::of_action_read(error), error.to_string())
    }

    pub fn of_work_items_read(error: &WorkItemsError) -> Self {
        Self::new(Situation::of_work_items_read(error), error.to_string())
    }

    pub fn of_contribution_read(error: &ContributionError) -> Self {
        Self::new(Situation::of_contribution_read(error), error.to_string())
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

impl Situation {
    pub(crate) fn of_git(error: &GitError) -> Self {
        match error {
            GitError::Unavailable(_) => Self::GitMissing,
            GitError::TooOld { .. } => Self::GitTooOld,
            GitError::VersionUnknown(_) => Self::GitVersionUnknown,
            GitError::Busy { .. } => Self::Busy,
            // A failed Git command may follow a write whose position is unknown.
            GitError::Failed { .. } => Self::Incomplete,
            GitError::Identity(_) => Self::Identity,
            GitError::UnrecordedChanges(_) => Self::UnrecordedChanges,
            GitError::OtherChanges(_) => Self::OtherProjectChanges,
            GitError::UnfinishedChanges(_) => Self::UnfinishedProject,
            GitError::InterruptedAction(_) => Self::Interrupted,
            GitError::CheckoutRead(_) => Self::CheckoutRead,
            GitError::Repository(_) | GitError::OutsideRepository(_) => Self::ProjectUnusable,
            GitError::ReadLimited => Self::Slow,
        }
    }

    pub(crate) fn of_git_read(error: &GitError) -> Self {
        match error {
            // A failed read command may follow a read whose position is unknown, but nothing
            // in the project was written: the notice retries the read, never recovery.
            GitError::Failed { .. } => Self::Unknown,
            other => Self::of_git(other),
        }
    }

    pub(crate) fn of_check_read(error: &CheckError) -> Self {
        match error {
            CheckError::Git(error) => Self::of_git_read(error),
            other => Self::of_check(other),
        }
    }

    pub(crate) fn of_store_read(error: &StoreError) -> Self {
        match error {
            StoreError::Git(error) => Self::of_git_read(error),
            StoreError::Action(ActionError::Git(error)) => Self::of_git_read(error),
            StoreError::Action(error) => Self::of_action_read(error),
            // A read that failed before writing says so; no recovery is claimed.
            StoreError::Io(_) => Self::Unknown,
            other => Self::of_store(other),
        }
    }

    pub fn of_action_read(error: &ActionError) -> Self {
        match error {
            ActionError::Git(error) => Self::of_git_read(error),
            // A read does not partially publish the project's files.
            ActionError::Io(_) | ActionError::Verification(_) => Self::Unknown,
            other => Self::of_action(other),
        }
    }

    pub(crate) fn of_work_items_read(error: &WorkItemsError) -> Self {
        match error {
            WorkItemsError::Git(error) => Self::of_git_read(error),
            WorkItemsError::Store(error) => Self::of_store_read(error),
            WorkItemsError::Action(error) => Self::of_action_read(error),
            other => Self::of_work_items(other),
        }
    }

    pub(crate) fn of_contribution_read(error: &ContributionError) -> Self {
        match error {
            ContributionError::Git(error) => Self::of_git_read(error),
            ContributionError::Action(error) => Self::of_action_read(error),
            ContributionError::Store(error) => Self::of_store_read(error),
            other => Self::of_contribution(other),
        }
    }

    pub(crate) fn of_integration_read(error: &IntegrationError) -> Self {
        match error {
            IntegrationError::Git(error) => Self::of_git_read(error),
            // A comparison's private scratch is not the project's published state.
            IntegrationError::Io(_) => Self::Unknown,
            other => Self::of_integration(other),
        }
    }

    pub(crate) fn of_store(error: &StoreError) -> Self {
        match error {
            StoreError::NotAProject(_) => Self::ProjectUnusable,
            StoreError::Git(error) => Self::of_git(error),
            StoreError::Format(_) | StoreError::Mismatch(_) => Self::ProjectUnusable,
            StoreError::Refused(_) => Self::Refused,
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
            ActionError::Dirty(_) => Self::UnrecordedChanges,
            ActionError::OtherChanges(_) => Self::OtherProjectChanges,
            ActionError::UnfinishedChanges(_) => Self::UnfinishedProject,
            ActionError::Identity(_) => Self::Identity,
            // Path validation happens before a write.
            ActionError::Path(_) => Self::Unknown,
            // These can follow a partial write.
            ActionError::Io(_) | ActionError::Verification(_) => Self::Incomplete,
            ActionError::Refused { .. } => Self::Refused,
            ActionError::RefMoved { .. } => Self::Changed,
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
            WorkItemsError::GateBlocked(..) => Self::Incomplete,
            WorkItemsError::WriterRevoked => Self::Changed,
        }
    }

    pub(crate) fn of_integration(error: &IntegrationError) -> Self {
        match error {
            IntegrationError::Git(error) => Self::of_git(error),
            IntegrationError::Lock(error) => Self::of_lock(error),
            IntegrationError::Missing(_) => Self::Changed,
            IntegrationError::Unrelated { .. } => Self::ProjectUnusable,
            IntegrationError::Unresolved(_) => Self::ForeignChanges,
            IntegrationError::Invalid(_) => Self::Unknown,
            IntegrationError::Refused { .. } => Self::Refused,
            IntegrationError::DeliveryUndone { .. } => Self::DeliveryUndone,
            IntegrationError::Io(_) => Self::Incomplete,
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
            IntegrationError::Invalid(_) => Situation::Unknown,
            IntegrationError::Refused { .. } => Situation::Refused,
            IntegrationError::DeliveryUndone { .. } => Situation::DeliveryUndone,
            IntegrationError::Io(_) => Situation::Incomplete,
        }
    }
}

/// Classify a delivery refusal that has a typed Git origin.
impl From<&DeliveryError> for Situation {
    fn from(error: &DeliveryError) -> Self {
        match error {
            DeliveryError::Git(error) => Situation::of_git(error),
            DeliveryError::Lock(error) => Situation::of_lock(error),
            DeliveryError::Invalid(_) => Situation::Unknown,
            DeliveryError::TargetOpenElsewhere { .. } => Situation::DeliveryTargetOpen,
            DeliveryError::Undone { .. } => Situation::DeliveryUndone,
            DeliveryError::ItemInGoal { .. } | DeliveryError::GoalWorkNotAccepted { .. } => {
                Situation::Refused
            }
            DeliveryError::Io(_) => Situation::Incomplete,
            DeliveryError::Stale { .. } | DeliveryError::MissingCandidate(_) => Situation::Changed,
            DeliveryError::Unresolved(_) => Situation::ForeignChanges,
            DeliveryError::GateBlocked(..) => Situation::Incomplete,
            DeliveryError::WriterRevoked => Situation::Changed,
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
            Situation::GitTooOld,
            Situation::GitVersionUnknown,
            Situation::NotRecorded,
            Situation::UnrecordedChanges,
            Situation::OtherProjectChanges,
            Situation::UnfinishedProject,
            Situation::DeliveryUndone,
            Situation::DeliveryTargetOpen,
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
        let dirty = Situation::of_action(&ActionError::Dirty(Vec::new()));
        assert_eq!(
            dirty.summary(),
            (
                "The project has saved changes that are not recorded yet.",
                "项目中存在已保存但尚未记录的更改。",
            )
        );
        assert_eq!(dirty.next(), ("Use Record now to record the saved changes, then try again.", "请使用“立即记录”记录这些已保存的更改，然后重试。"));
        assert_eq!(dirty.action(), Action::RecordNow);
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
    fn a_work_item_title_is_one_display_name_with_its_own_words() {
        let error = PageError::refused_title(
            RefusalReason::GoalWork,
            "Ship 2/3 bracket\u{202E}",
            "details",
        );
        let (summary, next) = error.localized(false);
        assert_eq!(summary, "This change includes work of the goal \u{2068}Ship 2/3 bracket\u{2069} that has not been accepted.");
        assert_eq!(next, "Add it to the goal, then accept the goal.");
        assert_eq!(error.localized(true).0, "此更改包含目标 \u{2068}Ship 2/3 bracket\u{2069} 尚未验收的工作。");
        assert_eq!(FileName::title("Ship\nbracket").unwrap().as_str(), "Shipbracket");
        assert!(FileName::title(" \u{2066} ").is_none(), "a title of nothing but hidden characters names nothing");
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
