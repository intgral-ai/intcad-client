#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;

use intcad_client_dfm::dfm::findings::{RunFindings, SCHEMA_VERSION, SourceRef};
use intcad_client_dfm::dfm::run::{RunFiles, RunMeta, RunOutcome, RunStore};
use solidcraft_engine::Session;
use solidcraft_engine::validation::{self, ValidationReport, ValidationState};
use solidcraft_ui_egui::{SolveApp, dfm_chat};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project() -> (Scratch, RunStore, String, SolveApp) {
    let root = std::env::temp_dir().join(format!("intcad-review-read-{}", validation::uuid_v4()));
    std::fs::create_dir(&root).unwrap();
    let scratch = Scratch(root);
    let made = intcad_project::project::create(&scratch.0, "Review read", "part").unwrap();
    let store = RunStore::new(made.project.root());
    let project_id = made.project.manifest().id.clone();
    let mut app = SolveApp::new(Session::default(), Default::default());
    app.session.path = Some(made.design.to_string_lossy().into_owned());
    (scratch, store, project_id, app)
}

fn record(run: &str, project_id: &str, outcome: RunOutcome) -> RunMeta {
    let time = "2026-01-01T00:00:00Z";
    RunMeta::new(run, project_id, "candidate", "config", "model", time, time, outcome, None)
}

fn report(meta: &RunMeta) -> RunFiles {
    let profile = validation::native_basic_profile();
    let report = ValidationReport {
        schema_version: "1.0".into(),
        run_id: meta.run_id.clone(),
        candidate_id: "candidate-id".into(),
        candidate_digest: meta.candidate_digest.clone(),
        manifest_digest: "manifest".into(),
        profile: validation::profile_ref(&profile).unwrap(),
        runner: validation::local_runner_identity(),
        state: ValidationState::Passed,
        started_at: Some(meta.started_at.clone()),
        finished_at: meta.ended_at.clone(),
        checks: Vec::new(),
        error: None,
    };
    let findings = RunFindings {
        schema_version: SCHEMA_VERSION,
        run_id: meta.run_id.clone(),
        candidate_digest: meta.candidate_digest.clone(),
        profile_digest: report.profile.digest.clone(),
        config_digest: meta.config_digest.clone(),
        model_version: meta.model_version.clone(),
        project_id: meta.project_id.clone(),
        source: SourceRef::Native,
        findings: Vec::new(),
        rules: Vec::new(),
        not_checked: "Synthetic report readback".into(),
    };
    RunFiles { profile, report, findings, sheets: Vec::new() }
}

fn publish(store: &RunStore, meta: &RunMeta, files: &RunFiles) {
    store.mark_submitted(meta).unwrap();
    assert_eq!(store.write_complete(meta, files).unwrap(), RunOutcome::Current);
}

fn assert_no_evidence(card: dfm_chat::Card) {
    assert!(!card.available && !card.report_produced && card.outcome.is_none(), "{card:?}");
    assert!(card.run_id.is_empty());
}

#[test]
fn review_reads_the_requested_run_without_falling_back_to_latest() {
    let (_scratch, store, project, mut app) = project();
    for run in ["run-saved", "run-newer"] {
        let meta = record(run, &project, RunOutcome::Current);
        publish(&store, &meta, &report(&meta));
    }
    assert_eq!(dfm_chat::refresh_run(&mut app, None).run_id, "run-newer");
    let found = dfm_chat::refresh_run(&mut app, Some("run-saved"));
    assert_eq!(found.run_id, "run-saved", "{:?}", found.error);
    assert!(found.report_produced);
    assert_no_evidence(dfm_chat::refresh_run(&mut app, Some("run-missing")));
}

#[test]
fn review_can_read_an_exact_report_when_latest_pointer_is_damaged() {
    let (_scratch, store, project, mut app) = project();
    let meta = record("run-saved", &project, RunOutcome::Current);
    publish(&store, &meta, &report(&meta));
    std::fs::write(store.checks_dir().join("latest.json"), b"incomplete backup").unwrap();
    assert_no_evidence(dfm_chat::refresh_run(&mut app, None));
    let found = dfm_chat::refresh_run(&mut app, Some("run-saved"));
    assert_eq!(found.run_id, "run-saved", "{:?}", found.error);
    assert!(found.report_produced);
}

#[test]
fn review_does_not_accept_findings_from_a_different_run() {
    let (_scratch, store, project, mut app) = project();
    let meta = record("run-saved", &project, RunOutcome::Current);
    let mut files = report(&meta);
    files.findings.run_id = "run-from-another-backup".into();
    publish(&store, &meta, &files);
    assert_no_evidence(dfm_chat::refresh_run(&mut app, Some("run-saved")));
}

#[test]
fn review_requires_a_stopped_record_to_belong_to_the_open_project() {
    let (_scratch, store, project, mut app) = project();
    store.write_stopped(&record("run-mismatched", "different-project", RunOutcome::Failed)).unwrap();
    store.write_stopped(&record("run-stopped", &project, RunOutcome::Cancelled)).unwrap();
    assert_no_evidence(dfm_chat::refresh_run(&mut app, Some("run-mismatched")));
    let stopped = dfm_chat::refresh_run(&mut app, Some("run-stopped"));
    assert_eq!(stopped.run_id, "run-stopped");
    assert_eq!(stopped.outcome.as_deref(), Some("cancelled"));
    assert!(!stopped.report_produced);
}

#[test]
fn review_does_not_accept_partial_report_after_a_failed_publication() {
    let (_scratch, store, project, mut app) = project();
    let run = "run-partial";
    let meta = record(run, &project, RunOutcome::Current);
    let dir = store.run_dir(run).unwrap();
    std::fs::create_dir_all(dir.join("summary.md")).unwrap();
    store.mark_submitted(&meta).unwrap();
    assert!(store.write_complete(&meta, &report(&meta)).is_err());
    assert!(dir.join("findings.json").is_file());
    store.write_stopped(&record(run, &project, RunOutcome::Failed)).unwrap();
    assert_no_evidence(dfm_chat::refresh_run(&mut app, Some(run)));
}
