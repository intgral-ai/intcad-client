//! Every page-visible summary and next step must come from a closed set. Dynamic error text,
//! paths, refs, ids and hashes belong only in `details`.

use intcad_project::work_items::check::CheckError;
use intcad_project::work_items::panel::DeliverySnapshotError;
use intcad_project::work_items::{Action, FileName,
    ActionError, ContributionError, GitError, LockError, PageError, RefusalReason, Situation,
    StoreError, WorkItemsError,
};
use std::process::{ExitStatus, Output};

fn markers() -> [&'static str; 7] {
    [
        "git -c core.hooksPath=/tmp/hooks add -- Box.sc",
        "fatal: Unable to create '/home/x/.git/index.lock': File exists",
        "refs/heads/x",
        "C:\\x\\Box.sc",
        "/home/x/Box.sc",
        "0123456789abcdef0123456789abcdef01234567",
        "123e4567-e89b-12d3-a456-426614174000",
    ]
}

fn dynamic() -> String {
    markers().join(" ")
}

fn output(stderr: &str) -> Output {
    #[cfg(unix)]
    let status = {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(1 << 8)
    };
    #[cfg(not(unix))]
    let status = ExitStatus::from_raw(1);
    Output { status, stdout: Vec::new(), stderr: stderr.as_bytes().to_vec() }
}

fn assert_words_closed(error: &PageError, label: &str) {
    let dynamic = dynamic();
    for zh in [false, true] {
        let (summary, next) = error.localized(zh);
        for marker in markers() {
            assert!(!summary.contains(marker), "{label}: summary leaked {marker:?}: {summary}");
            assert!(!next.contains(marker), "{label}: next leaked {marker:?}: {next}");
        }
        assert!(!summary.contains(&dynamic), "{label}: summary leaked the error value: {summary}");
    }
}

/// A case constructed with the injected text keeps every marker in details.
fn assert_closed(error: &PageError, label: &str) {
    assert_words_closed(error, label);
    let details = error.details();
    for marker in markers() {
        assert!(details.contains(marker), "{label}: details lost {marker:?}: {details}");
    }
}

fn assert_git_details(notice: &PageError, source: &GitError, label: &str) {
    match source {
        GitError::TooOld { found, required } => {
            assert_words_closed(notice, label);
            assert_eq!(notice.details(), format!("Work Items needs Git {required} or later; this computer has Git {found}"));
        }
        GitError::VersionUnknown(probe) => {
            assert_closed(notice, label);
            assert_eq!(notice.details(), probe);
        }
        _ => assert_closed(notice, label),
    }
}

/// A case that has no original text (a typed read limit or an empty snapshot refusal).
fn assert_closed_empty(error: &PageError, label: &str) {
    assert_words_closed(error, label);
}

#[test]
fn every_public_constructor_and_mapping_keeps_dynamic_text_out_of_summary_and_next() {
    let text = dynamic();
    let raw = output(&text);
    let git = GitError::Failed {
        command: "add -- Box.sc".to_owned(),
        status: Some(128),
        stderr: text.clone(),
    };
    let action = ActionError::Io(text.clone());
    let store = StoreError::Io(text.clone());
    let contribution = ContributionError::Refused {
        reason: RefusalReason::Unspecified,
        message: text.clone(),
    };
    let check = CheckError::Missing(text.clone());

    let cases = [
        ("new/unknown", PageError::new(Situation::Unknown, text.clone())),
        ("incomplete", PageError::incomplete(text.clone())),
        ("unknown", PageError::unknown(text.clone())),
        ("interrupted", PageError::interrupted(text.clone())),
        ("refused", PageError::refused(RefusalReason::Unspecified, text.clone())),
        ("refused_file", PageError::refused_file(RefusalReason::SaveOrDiscardChanges, "Box.sc", text.clone())),
        ("of_git", PageError::of_git(&git)),
        ("of_store", PageError::of_store(&store)),
        ("of_action", PageError::of_action(&action)),
        (
            "of_action_checkout_conversion",
            PageError::of_action(&ActionError::UnsupportedCheckout(text.clone())),
        ),
        ("of_work_items", PageError::of_work_items(&WorkItemsError::Store(StoreError::Io(text.clone())))),
        ("of_contribution", PageError::of_contribution(&contribution)),
        ("of_check", PageError::of_check(&check)),
        (
            "of_delivery_snapshot",
            PageError::of_delivery_snapshot(&DeliverySnapshotError::Incomplete {
                error: PageError::new(Situation::Slow, text.clone()),
            }),
        ),
        ("of_record", PageError::of_record(&ActionError::Verification(text.clone()))),
        (
            "of_action_git_failed",
            PageError::of_action(&ActionError::Git(GitError::Failed {
                command: "add -- Box.sc".to_owned(),
                status: Some(128),
                stderr: String::from_utf8_lossy(&raw.stderr).into_owned(),
            })),
        ),
    ];
    for (label, error) in &cases {
        assert_closed(error, label);
    }
    let busy_record = PageError::of_record(&ActionError::Git(GitError::Busy {
        command: "add -- Box.sc".into(),
        status: Some(128),
        stderr: "fatal: Unable to create '/tmp/x/.git/index.lock': File exists".into(),
    }));
    let (busy_summary, busy_next) = busy_record.localized(false);
    assert_eq!(busy_summary, "Your file is saved. Another program was using the project, so it has not been recorded as a version yet.");
    assert_eq!(busy_next, "Wait for the other operation to finish, then use Retry to record it.");
    let conversion = PageError::of_action(&ActionError::UnsupportedCheckout(
        ".gitattributes converts this file through C:\\x\\Box.sc".to_string(),
    ));
    assert_eq!(conversion.situation(), Situation::ProjectUnusable);
    let (summary, next) = conversion.localized(false);
    assert!(!summary.contains(".gitattributes") && !next.contains(".gitattributes"),
        "visible words keep the attributes file in details: {summary} / {next}");
    assert!(conversion.details().contains(".gitattributes"), "the details keep the original text");

    for reason in RefusalReason::ALL {
        assert_closed(&PageError::refused(reason, text.clone()), reason.code());
    }
}

#[test]
fn every_public_constructor_keeps_the_original_error_in_details() {
    let text = dynamic();
    let git = GitError::Failed {
        command: "add -- Box.sc".to_owned(),
        status: Some(128),
        stderr: text.clone(),
    };
    let cases = [
        ("new/unknown", PageError::new(Situation::Unknown, text.clone())),
        ("refused", PageError::refused(RefusalReason::Unspecified, text.clone())),
        ("of_git", PageError::of_git(&git)),
        ("of_store", PageError::of_store(&StoreError::Io(text.clone()))),
        ("of_action", PageError::of_action(&ActionError::Io(text.clone()))),
        ("of_record", PageError::of_record(&ActionError::Verification(text.clone()))),
        ("of_contribution", PageError::of_contribution(&ContributionError::Stale(text.clone()))),
        ("of_check", PageError::of_check(&CheckError::Missing(text.clone()))),
    ];
    for (label, error) in &cases {
        assert!(error.details().contains("git -c"), "{label}: details lost the original text: {}", error.details());
        assert!(error.details().contains("fatal:"), "{label}: details lost stderr: {}", error.details());
    }
}

#[test]
fn visible_words_do_not_name_git_internals() {
    for zh in [false, true] {
        let (summary, next) = PageError::refused(RefusalReason::SelectMainline, "details").localized(zh);
        assert!(!summary.to_lowercase().contains("parent"), "{summary}");
        assert!(!summary.contains("父提交") && !next.contains("父提交"), "{summary} / {next}");
        let (summary, next) = PageError::refused(RefusalReason::LineEndings, "details").localized(zh);
        assert!(!summary.contains(".gitattributes") && !next.contains(".gitattributes"), "{summary} / {next}");
        let (summary, next) = PageError::refused(RefusalReason::CheckoutMoved, "details").localized(zh);
        assert!(!summary.to_lowercase().contains("checkout") && !next.to_lowercase().contains("checkout"));
        assert!(!summary.contains("检出") && !next.contains("检出"), "{summary} / {next}");
        let (summary, next) = PageError::refused(RefusalReason::SavedNotRecordedForeignChanges, "details").localized(zh);
        assert!(!summary.to_lowercase().contains("commit") && !next.to_lowercase().contains("commit"), "{summary} / {next}");
        assert!(!summary.contains("提交") && !next.contains("提交"), "{summary} / {next}");
    }
}

#[test]
fn missing_git_on_a_store_read_offers_restart_and_no_retry() {
    let error = StoreError::GitMissing("could not run `git`: installer-path".to_owned());
    for notice in [PageError::of_store_read(&error), PageError::of_store(&error)] {
        assert_eq!(notice.situation(), Situation::GitMissing);
        assert_eq!(notice.action(), Action::None);
        assert_eq!(notice.localized(false), (
            "Git is not installed.".into(),
            "Install a current version of Git, then restart IntCAD.".into(),
        ));
        assert_eq!(notice.localized(true), (
            "未安装 Git。".into(),
            "请安装最新版 Git，然后重启 IntCAD。".into(),
        ));
        assert!(notice.details().contains("installer-path"));
    }
}

#[test]
fn store_conversion_preserves_the_same_typed_version_error_as_direct_construction() {
    use intcad_project::work_items::git::Version;
    let found = Version(2, 25, 9);
    let required = Version(2, 26, 0);
    let old = || GitError::TooOld { found, required };
    for error in [StoreError::from(old()), StoreError::Git(old())] {
        assert!(matches!(&error, StoreError::Git(GitError::TooOld { found: installed, required: floor })
            if (*installed, *floor) == (found, required)), "{error:?}");
        for notice in [PageError::of_store(&error), PageError::of_store_read(&error)] {
            assert_eq!(notice.situation(), Situation::GitTooOld);
            assert_eq!(notice.action(), Action::None);
            assert!(notice.details().contains("2.25.9"));
        }
    }

    let unknown = || GitError::VersionUnknown("unusable probe".into());
    for error in [StoreError::from(unknown()), StoreError::Git(unknown())] {
        assert!(matches!(&error, StoreError::Git(GitError::VersionUnknown(_))));
        for notice in [PageError::of_store(&error), PageError::of_store_read(&error)] {
            assert_eq!(notice.situation(), Situation::GitVersionUnknown);
            assert_eq!(notice.action(), Action::None);
            assert_eq!(notice.details(), "unusable probe");
        }
    }
}

#[test]
fn every_situation_and_refusal_speaks_without_git_words() {
    let plain = |text: &str, label: &str| {
        let lower = text.to_ascii_lowercase();
        for word in ["branch", "commit", "checkout", "worktree", "detached", "repository", "hash", "parent", "merge", "rebase", "blob"] {
            assert!(
                !lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|part| part == word),
                "{label} names Git as {word:?}: {text}"
            );
        }
        for word in ["分支", "引用", "顶端", "检出", "工作树", "分离头", "仓库", "哈希", "父提交", "合并", "变基", "对象"] {
            assert!(!text.contains(word), "{label} names Git as {word:?}: {text}");
        }
    };
    for situation in Situation::ALL {
        for zh in [false, true] {
            let (summary, next) = PageError::new(situation, "details").localized(zh);
            plain(&summary, situation.code());
            plain(&next, situation.code());
        }
    }
    for reason in RefusalReason::ALL {
        for zh in [false, true] {
            let (summary, next) = PageError::refused(reason, "details").localized(zh);
            plain(&summary, reason.code());
            plain(&next, reason.code());
        }
    }
}

#[test]
fn a_record_status_offers_retry_only_for_a_retryable_save() {
    let retry = PageError::of_record_status(Situation::NotRecorded, true, false, "the record failed");
    assert_eq!(retry.action(), Action::Retry);
    let (summary, next) = retry.localized(false);
    assert_eq!(summary, "Your file is saved. It has not been recorded as a version yet.");
    assert_eq!(next, "Use Retry to record it.");
    let blocked = PageError::of_record_status(Situation::NotRecorded, false, false, "the record cannot be retried");
    assert_eq!(blocked.action(), Action::None);
    let identity = PageError::of_record_status(Situation::Identity, false, true, "no Git identity");
    assert_eq!(identity.action(), Action::Identity);
}

fn assert_disjoint(summary: &str, next: &str, label: &str) {
    assert!(next.is_empty() || !summary.contains(next), "{label}: summary contains the whole next step: {summary}");
    assert!(!next.contains(summary), "{label}: next repeats the whole summary: {next}");
    let sentences = |text: &str| text.split(['.', '。'])
        .map(str::trim).filter(|sentence| sentence.chars().count() > 3)
        .map(str::to_owned).collect::<Vec<_>>();
    let first = sentences(summary);
    for sentence in sentences(next) {
        assert!(!first.contains(&sentence), "{label}: the same sentence appears twice: {sentence}");
    }
}

#[test]
fn every_situation_and_refusal_summary_is_disjoint_from_its_next_step() {
    for situation in Situation::ALL {
        for zh in [false, true] {
            let error = PageError::new(situation, "details");
            let (summary, next) = error.localized(zh);
            assert_disjoint(&summary, &next, &format!("{}/{}", situation.code(), if zh { "zh" } else { "en" }));
            assert_eq!(error.action(), situation.action());
        }
    }
    for reason in RefusalReason::ALL {
        for zh in [false, true] {
            let (summary, next) = PageError::refused_file(reason, "Box.sc", "details").localized(zh);
            if next.is_empty() {
                assert_eq!(reason.action(), Action::None, "an actionable refusal needs instructions");
            }
            assert_disjoint(&summary, &next, &format!("{}/{}", reason.code(), if zh { "zh" } else { "en" }));
        }
    }
}

#[test]
fn the_closed_sets_are_exhaustive_and_file_names_are_neutralized() {
    fn action_name(action: Action) -> &'static str {
        match action {
            Action::Recover => "recover", Action::Retry => "retry", Action::RetryRead => "retry_read",
            Action::Refresh => "refresh", Action::RecordNow => "record_now", Action::SignIn => "sign_in",
            Action::Identity => "identity", Action::None => "none",
        }
    }
    for action in Action::ALL {
        assert_eq!(Action::from_code(action_name(action)), Some(action));
    }
    assert_eq!(FileName::new("C:\\x\\evil\u{202E}.sc").unwrap().as_str(), "evil.sc");
    assert_eq!(FileName::new("/home/x/Box.sc").unwrap().as_str(), "Box.sc");
    assert_eq!(FileName::new("a\u{202B}b\u{2066}c\u{200F}.sc").unwrap().as_str(), "abc.sc");
    assert_eq!(FileName::new("a\u{061C}b\u{200B}c\u{2060}d\u{2028}e.sc").unwrap().as_str(), "abcde.sc");
    for invalid in ["", ".", "..", "   ", "/", "\\"] {
        assert_eq!(FileName::new(invalid), None, "{invalid:?}");
    }
}

#[test]
fn incomplete_and_unknown_words_state_the_right_write_position() {
    let incomplete = PageError::incomplete("the write may have landed");
    assert_eq!(incomplete.situation(), Situation::Incomplete);
    let (summary, next) = incomplete.localized(false);
    assert_eq!(summary, "We couldn't verify what changed.");
    assert_eq!(next, "Use Recover to check before trying again.");

    let read_only = PageError::unknown("the preview failed");
    assert_eq!(read_only.situation(), Situation::Unknown);
    let (summary, _) = read_only.localized(false);
    assert_eq!(summary, "Something went wrong and this was not completed. Nothing was changed.");

    for error in [
        ActionError::Io("io".into()),
        ActionError::Verification("verification".into()),
    ] {
        assert_eq!(PageError::of_action(&error).situation(), Situation::Incomplete);
    }
    assert_eq!(PageError::of_action(&ActionError::Path("path".into())).situation(), Situation::Unknown);
    assert_eq!(PageError::of_store(&StoreError::Io("io".into())).situation(), Situation::Incomplete);
    assert_eq!(PageError::of_git(&GitError::Failed {
        command: "add".into(),
        status: None,
        stderr: "failed".into(),
    }).situation(), Situation::Incomplete);
}

#[test]
fn every_of_mapping_is_driven_over_every_source_variant() {
    use intcad_project::work_items::deliver::DeliveryError;
    use intcad_project::work_items::format::FormatError;
    use intcad_project::work_items::git::Version;
    use intcad_project::work_items::integrate::IntegrationError;
    use intcad_project::work_items::lock::LockError;

    let text = dynamic();
    let (found, required) = (Version(2, 25, 9), Version(2, 26, 0));
    let git_all = vec![
        GitError::Unavailable(text.clone()), GitError::Busy { command: text.clone(), status: Some(1), stderr: text.clone() },
        GitError::TooOld { found, required },
        GitError::VersionUnknown(text.clone()),
        GitError::InterruptedAction(text.clone()), GitError::CheckoutRead(text.clone()),
        GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() },
        GitError::Identity(text.clone()), GitError::UnrecordedChanges(text.clone()),
        GitError::OtherChanges(text.clone()), GitError::UnfinishedChanges(text.clone()),
        GitError::Repository(text.clone()), GitError::OutsideRepository(text.clone()),
    ];
    for error in &git_all {
        assert_git_details(&PageError::of_git(error), error, "git");
    }
    assert_closed_empty(&PageError::of_git(&GitError::ReadLimited), "git-read-limited");
    fn git_exhaustive(error: &GitError) {
        match error {
            GitError::Unavailable(_) | GitError::Busy { .. } | GitError::Failed { .. }
            | GitError::Identity(_) | GitError::UnrecordedChanges(_) | GitError::OtherChanges(_)
            | GitError::UnfinishedChanges(_) | GitError::Repository(_) | GitError::OutsideRepository(_)
            | GitError::ReadLimited | GitError::TooOld { .. } | GitError::VersionUnknown(_)
            | GitError::InterruptedAction(_) | GitError::CheckoutRead(_) => {}
        }
    }
    for error in &git_all { git_exhaustive(error); }

    let lock_all = vec![
        LockError::Busy { pid: Some(1), path: text.clone().into() },
        LockError::Io { path: text.clone().into(), message: text.clone() },
    ];
    for error in &lock_all {
        assert_closed(&PageError::of_store(&StoreError::Lock(match error {
            LockError::Busy { pid, path } => LockError::Busy { pid: *pid, path: path.clone() },
            LockError::Io { path, message } => LockError::Io { path: path.clone(), message: message.clone() },
        })), "lock");
    }
    fn lock_exhaustive(error: &LockError) {
        match error { LockError::Busy { .. } | LockError::Io { .. } => {} }
    }
    for error in &lock_all { lock_exhaustive(error); }

    let format_text = vec![
        FormatError::Missing("item", text.clone()),
        FormatError::UnsafeId(text.clone()),
        FormatError::Duplicate { member: "kind", id: text.clone() },
    ];
    for error in &format_text { assert_closed(&PageError::of_store(&StoreError::Format(match error {
        FormatError::Missing(a, b) => FormatError::Missing(a, b.clone()),
        FormatError::UnsafeId(id) => FormatError::UnsafeId(id.clone()),
        FormatError::Duplicate { member, id } => FormatError::Duplicate { member, id: id.clone() },
        _ => unreachable!(),
    })), "format"); }
    let format_empty = vec![
        FormatError::Json(serde_json::from_str::<serde_json::Value>("{").unwrap_err()),
        FormatError::NewerVersion { found: 2, supported: 1 },
    ];
    for error in &format_empty { assert_closed_empty(&PageError::of_store(&StoreError::Format(match error {
        FormatError::Json(e) => FormatError::Json(serde_json::from_str::<serde_json::Value>(&e.to_string()).unwrap_err()),
        FormatError::NewerVersion { found, supported } => FormatError::NewerVersion { found: *found, supported: *supported },
        _ => unreachable!(),
    })), "format-empty"); }
    fn format_exhaustive(error: &FormatError) {
        match error { FormatError::Json(_) | FormatError::Missing(_, _) | FormatError::NewerVersion { .. } | FormatError::UnsafeId(_) | FormatError::Duplicate { .. } => {} }
    }
    for error in &format_text { format_exhaustive(error); }
    for error in &format_empty { format_exhaustive(error); }

    let store_all = vec![
        StoreError::NotAProject(text.clone()), StoreError::Git(GitError::Repository(text.clone())),
        StoreError::Format(FormatError::UnsafeId(text.clone())), StoreError::Ambiguous { id: text.clone(), tips: vec![text.clone()] },
        StoreError::Missing(text.clone()), StoreError::Conflict { ref_name: text.clone(), expected: text.clone(), found: text.clone() },
        StoreError::Action(ActionError::Io(text.clone())), StoreError::Lock(LockError::Io { path: text.clone().into(), message: text.clone() }),
        StoreError::Io(text.clone()), StoreError::GitMissing(text.clone()), StoreError::Git(GitError::TooOld { found, required }),
        StoreError::Refused(text.clone()), StoreError::Mismatch(text.clone()),
        StoreError::Git(GitError::VersionUnknown(text.clone())),
    ];
    for error in &store_all {
        let notice = PageError::of_store(error);
        if let StoreError::Git(source) = error {
            assert_git_details(&notice, source, "store Git error");
        } else {
            assert_closed(&notice, "store");
        }
    }
    fn store_exhaustive(error: &StoreError) {
        match error {
            StoreError::NotAProject(_) | StoreError::Git(_) | StoreError::Format(_) | StoreError::Ambiguous { .. }
            | StoreError::Missing(_) | StoreError::Conflict { .. } | StoreError::Action(_) | StoreError::Lock(_)
            | StoreError::Io(_) | StoreError::GitMissing(_) | StoreError::Refused(_) | StoreError::Mismatch(_) => {}
        }
    }
    for error in &store_all { store_exhaustive(error); }
    let git = GitError::TooOld { found, required };
    let store = StoreError::Git(GitError::TooOld { found, required });
    for error in [
        PageError::of_git(&git),
        PageError::of_git_read(&git),
        PageError::of_store(&store),
        PageError::of_store_read(&store),
    ] {
        assert_git_details(&error, &git, "old Git");
        assert_eq!(error.situation(), Situation::GitTooOld);
        assert_eq!(error.action(), Action::None);
        assert_eq!(error.localized(false), (
            "The installed Git is too old.".into(),
            "Install a newer version of Git, then restart IntCAD.".into(),
        ));
        assert_eq!(error.localized(true), (
            "已安装的 Git 版本过旧。".into(),
            "请安装较新版本的 Git，然后重启 IntCAD。".into(),
        ));
    }

    let action_text = vec![
        ActionError::Git(GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() }),
        ActionError::Lock(LockError::Busy { pid: None, path: text.clone().into() }),
        ActionError::UnsafeConfiguration(vec![text.clone()]),
        ActionError::Identity(text.clone()), ActionError::Path(text.clone()), ActionError::UnsafeFile(text.clone()),
        ActionError::UnsupportedCheckout(text.clone()), ActionError::Io(text.clone()),
        ActionError::Verification(text.clone()),
        ActionError::Refused { reason: RefusalReason::TryAgain, message: text.clone() },
        ActionError::RefMoved { ref_name: text.clone(), expected: text.clone(), found: text.clone() },
        ActionError::Format(FormatError::UnsafeId(text.clone())),
    ];
    for error in &action_text { assert_closed(&PageError::of_action(error), "action"); }
    let action_empty = vec![
        ActionError::Dirty(Vec::new()), ActionError::OtherChanges(Vec::new()),
        ActionError::UnfinishedChanges(Vec::new()),
    ];
    for error in &action_empty { assert_closed_empty(&PageError::of_action(error), "action-empty"); }
    let action_all: Vec<ActionError> = action_text.into_iter().chain(action_empty).collect();
    fn action_exhaustive(error: &ActionError) {
        match error {
            ActionError::Git(_) | ActionError::Lock(_) | ActionError::UnsafeConfiguration(_) | ActionError::Dirty(_)
            | ActionError::OtherChanges(_) | ActionError::UnfinishedChanges(_)
            | ActionError::Identity(_) | ActionError::Path(_) | ActionError::UnsafeFile(_)
            | ActionError::UnsupportedCheckout(_) | ActionError::Io(_) | ActionError::Verification(_)
            | ActionError::Refused { .. } | ActionError::Format(_) | ActionError::RefMoved { .. } => {}
        }
    }
    for error in &action_all { action_exhaustive(error); }

    let integration_all = vec![
        IntegrationError::Git(GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() }),
        IntegrationError::Lock(LockError::Io { path: text.clone().into(), message: text.clone() }),
        IntegrationError::Missing(text.clone()), IntegrationError::Unrelated { source: text.clone(), target: text.clone() },
        IntegrationError::Unresolved(vec![text.clone()]), IntegrationError::Invalid(text.clone()),
        IntegrationError::Refused { reason: RefusalReason::PublishOpenTask, message: text.clone() },
        IntegrationError::DeliveryUndone { source: text.clone(), target: text.clone() }, IntegrationError::Io(text.clone()),
    ];
    for error in &integration_all { assert_closed(&PageError::new(Situation::from(error), error.to_string()), "integration"); }
    fn integration_exhaustive(error: &IntegrationError) {
        match error {
            IntegrationError::Git(_) | IntegrationError::Lock(_) | IntegrationError::Missing(_)
            | IntegrationError::Unrelated { .. } | IntegrationError::Unresolved(_) | IntegrationError::Invalid(_)
            | IntegrationError::DeliveryUndone { .. } | IntegrationError::Io(_) | IntegrationError::Refused { .. } => {}
        }
    }
    for error in &integration_all { integration_exhaustive(error); }

    let blocked_gate = || Box::new(intcad_project::work_items::GateReport {
        candidate: text.clone(),
        candidate_tree: text.clone(),
        requirements: vec![(text.clone(), intcad_project::work_items::RequirementVerdict::Malformed(text.clone()), None)],
        waiver_versions: Default::default(),
        unintegrated_tickets: Vec::new(),
        open_decisions: Vec::new(),
        unreadable_items: Vec::new(),
        confirmed_requirements: 0,
        current: true,
        satisfied: false,
    });
    let policy_refusal = || intcad_project::work_items::policy::Refusal(text.clone());
    let delivery_all = vec![
        DeliveryError::GateBlocked(blocked_gate(), policy_refusal()),
        DeliveryError::WriterRevoked,
        DeliveryError::Git(GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() }),
        DeliveryError::Lock(LockError::Io { path: text.clone().into(), message: text.clone() }),
        DeliveryError::Invalid(text.clone()), DeliveryError::Undone { source: text.clone(), target: text.clone() },
        DeliveryError::TargetOpenElsewhere { branch: text.clone(), folder: text.clone() },
        DeliveryError::Stale { reference: text.clone(), expected: text.clone(), found: text.clone() },
        DeliveryError::MissingCandidate(text.clone()), DeliveryError::Unresolved(vec![text.clone()]), DeliveryError::Io(text.clone()),
        DeliveryError::ItemInGoal { title: text.clone(), kind: "ticket" },
        DeliveryError::GoalWorkNotAccepted { title: text.clone() },
    ];
    for error in &delivery_all {
        let page = PageError::new(Situation::from(error), error.to_string());
        if matches!(error, DeliveryError::WriterRevoked) {
            assert_words_closed(&page, "delivery");
            assert_eq!(page.details(), "the original writer is no longer authorized");
        } else {
            assert_closed(&page, "delivery");
        }
    }
    fn delivery_exhaustive(error: &DeliveryError) {
        match error {
            DeliveryError::Git(_) | DeliveryError::Lock(_) | DeliveryError::Invalid(_)
            | DeliveryError::TargetOpenElsewhere { .. }
            | DeliveryError::Undone { .. } | DeliveryError::Stale { .. }
            | DeliveryError::MissingCandidate(_) | DeliveryError::Unresolved(_) | DeliveryError::Io(_)
            | DeliveryError::GateBlocked(..) | DeliveryError::WriterRevoked
            | DeliveryError::ItemInGoal { .. } | DeliveryError::GoalWorkNotAccepted { .. } => {}
        }
    }
    for error in &delivery_all { delivery_exhaustive(error); }

    let contribution_all = vec![
        ContributionError::Store(StoreError::Io(text.clone())),
        ContributionError::Git(GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() }),
        ContributionError::Action(ActionError::Io(text.clone())),
        ContributionError::Stale(text.clone()),
        ContributionError::Refused { reason: RefusalReason::TryAgain, message: text.clone() },
    ];
    for error in &contribution_all { assert_closed(&PageError::of_contribution(error), "contribution"); }
    fn contribution_exhaustive(error: &ContributionError) {
        match error { ContributionError::Store(_) | ContributionError::Git(_) | ContributionError::Action(_) | ContributionError::Stale(_) | ContributionError::Refused { .. } => {} }
    }
    for error in &contribution_all { contribution_exhaustive(error); }

    let check_all = vec![
        CheckError::Git(GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() }),
        CheckError::Action(ActionError::Io(text.clone())), CheckError::Format(text.clone()), CheckError::Missing(text.clone()),
    ];
    for error in &check_all { assert_closed(&PageError::of_check(error), "check"); }
    fn check_exhaustive(error: &CheckError) {
        match error { CheckError::Git(_) | CheckError::Action(_) | CheckError::Format(_) | CheckError::Missing(_) => {} }
    }
    for error in &check_all { check_exhaustive(error); }

    assert_closed_empty(&PageError::of_delivery_snapshot(&DeliverySnapshotError::Stale), "snapshot-stale");
    assert_closed_empty(&PageError::of_delivery_snapshot(&DeliverySnapshotError::Busy), "snapshot-busy");
    let snapshot_all = vec![
        DeliverySnapshotError::Limited { error: PageError::new(Situation::Slow, text.clone()) },
        DeliverySnapshotError::Incomplete { error: PageError::incomplete(text.clone()) },
        DeliverySnapshotError::Unsupported { error: PageError::new(Situation::ProjectUnusable, text.clone()) },
        DeliverySnapshotError::Refused { error: PageError::new(Situation::Changed, text.clone()) },
    ];
    for error in &snapshot_all { assert_closed(&PageError::of_delivery_snapshot(error), "snapshot"); }
    fn snapshot_exhaustive(error: &DeliverySnapshotError) {
        match error {
            DeliverySnapshotError::Stale | DeliverySnapshotError::Busy | DeliverySnapshotError::Limited { .. }
            | DeliverySnapshotError::Incomplete { .. } | DeliverySnapshotError::Unsupported { .. }
            | DeliverySnapshotError::Refused { .. } => {}
        }
    }
    for error in &snapshot_all { snapshot_exhaustive(error); }

    let work_items_all = vec![
        WorkItemsError::GateBlocked(blocked_gate(), policy_refusal()),
        WorkItemsError::WriterRevoked,
        WorkItemsError::Store(StoreError::Io(text.clone())),
        WorkItemsError::Git(GitError::Failed { command: text.clone(), status: Some(1), stderr: text.clone() }),
        WorkItemsError::Lock(LockError::Io { path: text.clone().into(), message: text.clone() }),
        WorkItemsError::Format(FormatError::UnsafeId(text.clone())),
        WorkItemsError::Action(ActionError::Io(text.clone())),
        WorkItemsError::Integration(IntegrationError::Invalid(text.clone())),
    ];
    for error in &work_items_all {
        let page = PageError::of_work_items(error);
        if matches!(error, WorkItemsError::WriterRevoked) {
            assert_words_closed(&page, "work-items");
            assert_eq!(page.details(), "the original writer is no longer authorized");
        } else {
            assert_closed(&page, "work-items");
        }
    }
    fn work_items_exhaustive(error: &WorkItemsError) {
        match error {
            WorkItemsError::Store(_) | WorkItemsError::Git(_) | WorkItemsError::Lock(_) | WorkItemsError::Format(_)
            | WorkItemsError::Action(_) | WorkItemsError::Integration(_)
            | WorkItemsError::GateBlocked(..) | WorkItemsError::WriterRevoked => {}
        }
    }
    for error in &work_items_all { work_items_exhaustive(error); }
}

#[test]
fn read_failures_never_offer_a_record_or_recovery_action() {
    let read = Action::from_code("retry_read").expect("the page has a read-only retry action");
    for situation in [Situation::Busy, Situation::Slow, Situation::Unknown] {
        let error = PageError::new(situation, "the history read timed out");
        assert_eq!(error.action(), read, "{} is a read situation, not a record to retry", situation.code());
    }
    let snapshot = DeliverySnapshotError::from(GitError::Failed {
        command: "log".into(),
        status: Some(128),
        stderr: "fatal: timeout".into(),
    });
    let DeliverySnapshotError::Incomplete { error } = snapshot else {
        panic!("a failed snapshot read is incomplete");
    };
    assert_eq!(error.action(), read, "a failed snapshot read must not offer write recovery");
    assert_ne!(error.situation(), Situation::Incomplete, "a failed read did not write anything");
}

#[test]
fn every_read_surface_retries_its_read_and_never_claims_a_write() {
    use intcad_project::work_items::integrate::IntegrationError;
    let read = Action::from_code("retry_read").expect("the page has a read-only retry action");
    let git = || GitError::Failed { command: "log".into(), status: Some(128), stderr: "fatal: timeout".into() };
    for error in [
        PageError::of_check_read(&CheckError::Git(git())),
        PageError::of_integration_read(&IntegrationError::Git(git())),
        PageError::of_work_items_read(&WorkItemsError::Git(git())),
    ] {
        assert_eq!(error.action(), read, "a failed read retries the read");
        assert_eq!(error.situation(), Situation::Unknown, "a failed read did not write");
    }
}

#[test]
fn a_lock_before_the_record_is_not_a_partial_write() {
    let error = PageError::of_record(&ActionError::Lock(LockError::Io {
        path: "/tmp/x/.git/intcad-work-items/writer".into(),
        message: "the lock could not be created".into(),
    }));
    assert_eq!(error.situation(), Situation::NotRecorded, "nothing was written before the lock");
    assert_ne!(error.action(), Action::Recover, "there is nothing to recover");
}
