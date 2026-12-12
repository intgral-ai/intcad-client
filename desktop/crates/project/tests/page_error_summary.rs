//! Every page-visible summary and next step must come from a closed set. Dynamic error text,
//! paths, refs, ids and hashes belong only in `details`.

use intcad_project::work_items::check::CheckError;
use intcad_project::work_items::panel::DeliverySnapshotError;
use intcad_project::work_items::{
    ActionError, ContributionError, GitError, PageError, RefusalReason, Situation,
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

fn assert_closed(error: &PageError, label: &str) {
    let dynamic = dynamic();
    for zh in [false, true] {
        let (summary, next) = error.localized(zh);
        for marker in markers() {
            assert!(!summary.contains(marker), "{label}: summary leaked {marker:?}: {summary}");
            assert!(!next.contains(marker), "{label}: next leaked {marker:?}: {next}");
        }
        assert!(!summary.contains(&dynamic), "{label}: summary leaked the error value: {summary}");
    }
    assert!(error.details.contains("git -c"), "{label}: details lost the original text: {}", error.details);
    assert!(error.details.contains("fatal:"), "{label}: details lost stderr: {}", error.details);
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
        ("with_refusal", PageError::new(Situation::ProjectUnusable, text.clone()).with_refusal(RefusalReason::LineEndings)),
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
    assert_eq!(busy_next, "Wait a moment, then use Retry to record it.");
    let conversion = PageError::of_action(&ActionError::UnsupportedCheckout(text.clone()));
    assert_eq!(conversion.situation, Situation::ProjectUnusable);
    let (summary, _) = conversion.localized(false);
    assert!(summary.contains(".gitattributes"), "the line-ending refusal names the setting: {summary}");

    for reason in [
        RefusalReason::SaveOrDiscardChanges,
        RefusalReason::FinishEditing,
        RefusalReason::WaitForSave,
        RefusalReason::SignIn,
        RefusalReason::AlreadyDone,
        RefusalReason::Folder,
        RefusalReason::FileChanged,
        RefusalReason::LineEndings,
        RefusalReason::PersonOnly,
        RefusalReason::CloseComparison,
        RefusalReason::SelectItem,
        RefusalReason::ProjectUnavailable,
        RefusalReason::CheckoutChanged,
        RefusalReason::WaitForOperation,
        RefusalReason::ItemUnavailable,
        RefusalReason::RecoveryManual,
        RefusalReason::RecoveryNotDelivery,
        RefusalReason::DeliveryMoved,
        RefusalReason::CheckoutMoved,
        RefusalReason::SavedNotRecordedBusy,
        RefusalReason::Unspecified,
    ] {
        assert_closed(&PageError::refused(reason, text.clone()), reason.code());
    }
}

fn assert_disjoint(summary: &str, next: &str, label: &str) {
    assert!(!summary.contains(next), "{label}: summary contains the whole next step: {summary}");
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
    let situations = [
        Situation::Busy, Situation::ForeignChanges, Situation::GitMissing, Situation::NotRecorded,
        Situation::Changed, Situation::ProjectUnusable, Situation::Identity, Situation::Slow,
        Situation::Interrupted, Situation::Incomplete, Situation::Refused, Situation::Unknown,
    ];
    for situation in situations {
        for zh in [false, true] {
            let error = PageError::new(situation, "details");
            let (summary, next) = error.localized(zh);
            assert_disjoint(&summary, &next, &format!("{}/{}", situation.code(), if zh { "zh" } else { "en" }));
        }
    }
    for reason in [
        RefusalReason::SaveOrDiscardChanges, RefusalReason::FinishEditing, RefusalReason::WaitForSave,
        RefusalReason::SignIn, RefusalReason::AlreadyDone, RefusalReason::Folder, RefusalReason::FileChanged,
        RefusalReason::LineEndings, RefusalReason::PersonOnly, RefusalReason::CloseComparison,
        RefusalReason::SelectItem, RefusalReason::ProjectUnavailable, RefusalReason::CheckoutChanged,
        RefusalReason::WaitForOperation, RefusalReason::ItemUnavailable, RefusalReason::RecoveryManual,
        RefusalReason::RecoveryNotDelivery, RefusalReason::DeliveryMoved, RefusalReason::CheckoutMoved,
        RefusalReason::SavedNotRecordedBusy, RefusalReason::Unspecified,
    ] {
        for zh in [false, true] {
            let (summary, next) = PageError::refused_file(reason, "Box.sc", "details").localized(zh);
            assert_disjoint(&summary, &next, &format!("{}/{}", reason.code(), if zh { "zh" } else { "en" }));
        }
    }
}

#[test]
fn incomplete_and_unknown_words_state_the_right_write_position() {
    let incomplete = PageError::incomplete("the write may have landed");
    assert_eq!(incomplete.situation, Situation::Incomplete);
    let (summary, next) = incomplete.localized(false);
    assert_eq!(summary, "This may have been only partly done.");
    assert_eq!(next, "Use Recover to check before trying again.");

    let read_only = PageError::unknown("the preview failed");
    assert_eq!(read_only.situation, Situation::Unknown);
    let (summary, _) = read_only.localized(false);
    assert_eq!(summary, "Something went wrong and this was not completed. Nothing was changed.");

    for error in [
        ActionError::Io("io".into()),
        ActionError::Verification("verification".into()),
        ActionError::Path("path".into()),
    ] {
        assert_eq!(PageError::of_action(&error).situation, Situation::Incomplete);
    }
    assert_eq!(PageError::of_store(&StoreError::Io("io".into())).situation, Situation::Incomplete);
    assert_eq!(PageError::of_git(&GitError::Failed {
        command: "add".into(),
        status: None,
        stderr: "failed".into(),
    }).situation, Situation::Incomplete);
}
