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

#[test]
fn review_reads_the_requested_run_without_falling_back_to_latest() {
    let root = std::env::temp_dir().join(format!("intcad-review-read-{}", validation::uuid_v4()));
    std::fs::create_dir(&root).unwrap();
    let scratch = Scratch(root);
    let made = intcad_project::project::create(&scratch.0, "Review read", "part").unwrap();
    let project = &made.project;
    let store = RunStore::new(project.root());
    let run = "run-saved";
    let project_id = &project.manifest().id;
    let time = "2026-01-01T00:00:00Z";
    let meta = RunMeta::new(run, project_id, "candidate", "config", "model", time, time, RunOutcome::Current, None);
    let profile = validation::native_basic_profile();
    let report = ValidationReport {
        schema_version: "1.0".into(),
        run_id: run.into(),
        candidate_id: "candidate-id".into(),
        candidate_digest: "candidate".into(),
        manifest_digest: "manifest".into(),
        profile: validation::profile_ref(&profile).unwrap(),
        runner: validation::local_runner_identity(),
        state: ValidationState::Passed,
        started_at: Some(time.into()),
        finished_at: time.into(),
        checks: Vec::new(),
        error: None,
    };
    let findings = RunFindings {
        schema_version: SCHEMA_VERSION,
        run_id: run.into(),
        candidate_digest: "candidate".into(),
        profile_digest: report.profile.digest.clone(),
        config_digest: "config".into(),
        model_version: "model".into(),
        project_id: project_id.clone(),
        source: SourceRef::Native,
        findings: Vec::new(),
        rules: Vec::new(),
        not_checked: "Synthetic report readback".into(),
    };
    store.mark_submitted(&meta).unwrap();
    assert_eq!(store.write_complete(&meta, &RunFiles { profile, report, findings, sheets: Vec::new() }).unwrap(), RunOutcome::Current);

    let mut app = SolveApp::new(Session::default(), Default::default());
    app.session.path = Some(made.design.to_string_lossy().into_owned());
    let found = dfm_chat::refresh_run(&mut app, Some("run-saved"));
    assert_eq!(found.run_id, "run-saved", "{:?}", found.error);
    assert!(found.report_produced);
    let missing = dfm_chat::refresh_run(&mut app, Some("run-missing"));
    assert!(!missing.available && !missing.report_produced && missing.outcome.is_none(), "{missing:?}");
    assert!(missing.run_id.is_empty());
}
