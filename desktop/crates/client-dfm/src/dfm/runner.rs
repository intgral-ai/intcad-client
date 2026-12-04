//! The Client-owned validation runner for private DFM work.
//!
//! The generic Platform runner knows only `input.integrity`, `native.rebuild`,
//! `parameters.required` and `geometry.exact`; it deliberately has no DFM classifier. This
//! runner is opened by the Client service on its own store, so the generic Platform worker can
//! never claim a DFM run.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use solidcraft_engine::Session;
use solidcraft_engine::schema::snapshot::CandidateRef;
use solidcraft_engine::validation::{CheckOutcome, CheckState, EvidenceBytes, RunControl, RunJob, Runner, RunnerIdentity, RunnerOutcome};

use crate::dfm::worker::{dfm_flat_overlap_check, dfm_input_identity_check, dfm_sheet_check};

/// The private Client runner identity. `engine_version` must match the captured candidate
/// manifest, which the Platform writes from its own package version.
pub const DFM_RUNNER_ID: &str = "intcad-client-dfm";
pub const DFM_RUNNER_VERSION: &str = "1.0.0";

pub struct DfmRunner {
    work_root: PathBuf,
}

impl DfmRunner {
    pub fn new(work_root: PathBuf) -> Self {
        Self { work_root }
    }
}

impl Runner for DfmRunner {
    fn identity(&self) -> RunnerIdentity {
        RunnerIdentity { runner_id: DFM_RUNNER_ID.into(), version: DFM_RUNNER_VERSION.into(), engine_version: env!("CARGO_PKG_VERSION").into() }
    }

    fn run(&self, job: &RunJob, control: &RunControl) -> RunnerOutcome {
        let started = job.started_at_ms;
        let finish = |checks: Vec<CheckOutcome>| RunnerOutcome::Finished { started_at_ms: started, finished_at_ms: solidcraft_engine::validation::now_ms(), checks };
        if control.cancelled() {
            return RunnerOutcome::Cancelled { started_at_ms: Some(started), finished_at_ms: solidcraft_engine::validation::now_ms(), checks: Vec::new() };
        }
        if control.timed_out() {
            return RunnerOutcome::TimedOut {
                started_at_ms: Some(started),
                finished_at_ms: solidcraft_engine::validation::now_ms(),
                message: "the validation deadline passed before the worker started".into(),
            };
        }
        crate::dfm::test_sync::pass("runner.before_checks");
        let verified = match verify_candidate(&job.candidate_root, &job.candidate) {
            Ok(verified) => verified,
            Err(message) => {
                return RunnerOutcome::Infrastructure {
                    started_at_ms: Some(started),
                    finished_at_ms: solidcraft_engine::validation::now_ms(),
                    message,
                };
            }
        };
        let workspace = match Workspace::extract(&self.work_root, &job.run_id, &verified.files) {
            Ok(workspace) => workspace,
            Err(message) => {
                return RunnerOutcome::Infrastructure { started_at_ms: Some(started), finished_at_ms: solidcraft_engine::validation::now_ms(), message };
            }
        };
        let mut checks = Vec::with_capacity(job.profile.checks.len());
        checks.push(integrity_check(&verified));
        if let Some(outcome) = interrupted(control, started, &checks) {
            workspace.remove();
            return outcome;
        }
        let mut session = None;
        if job.profile.checks.iter().any(|check| check.kind == "native.rebuild") {
            let (check, opened) = rebuild_check(&workspace, &verified, session);
            session = opened;
            checks.push(check);
            if let Some(outcome) = interrupted(control, started, &checks) {
                workspace.remove();
                return outcome;
            }
        }
        for requirement in &job.profile.checks {
            if requirement.kind == "input.integrity" || requirement.kind == "native.rebuild" {
                continue;
            }
            if let Some(outcome) = interrupted(control, started, &checks) {
                workspace.remove();
                return outcome;
            }
            let outcome = match requirement.kind.as_str() {
                "dfm.input_identity" => dfm_input_identity_check(session.as_ref(), requirement),
                "dfm.sheet" => dfm_sheet_check(session.as_ref(), requirement),
                "dfm.sheet.flat_overlap" => dfm_flat_overlap_check(session.as_ref(), requirement),
                other => CheckOutcome {
                    check_id: requirement.check_id.clone(),
                    state: CheckState::Unsupported,
                    expected: json!({"kind": other}),
                    actual: json!({"unsupported": other}),
                    evidence: vec![evidence_json(&json!({"unsupported": other}))],
                },
            };
            checks.push(outcome);
            if let Some(outcome) = interrupted(control, started, &checks) {
                workspace.remove();
                return outcome;
            }
        }
        workspace.remove();
        finish(checks)
    }
}

fn interrupted(control: &RunControl, started: u64, checks: &[CheckOutcome]) -> Option<RunnerOutcome> {
    if control.cancelled() {
        Some(RunnerOutcome::Cancelled { started_at_ms: Some(started), finished_at_ms: solidcraft_engine::validation::now_ms(), checks: checks.to_vec() })
    } else if control.timed_out() {
        Some(RunnerOutcome::TimedOut {
            started_at_ms: Some(started),
            finished_at_ms: solidcraft_engine::validation::now_ms(),
            message: "the validation execution deadline passed".into(),
        })
    } else {
        None
    }
}

fn evidence_json(value: &Value) -> EvidenceBytes {
    EvidenceBytes { media_type: "application/json".into(), bytes: serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec()) }
}


/// Verify a supplied `CandidateRef` against the host store without reading the live design.
fn verify_candidate(candidate_root: &Path, expected: &CandidateRef) -> Result<solidcraft_io::candidate::VerifiedCandidate, String> {
    let verified = solidcraft_io::candidate::lookup(candidate_root, &expected.candidate_id)
        .map_err(|error| format!("the captured candidate cannot be read: {error}"))?;
    if verified.candidate.candidate_digest != expected.candidate_digest
        || verified.candidate.manifest_digest != expected.manifest_digest
        || verified.candidate.artifact.artifact_id != expected.artifact.artifact_id
        || verified.candidate.artifact.digest != expected.artifact.digest
        || verified.candidate.artifact.size_bytes != expected.artifact.size_bytes
        || verified.candidate.artifact.media_type != expected.artifact.media_type
    {
        return Err("the supplied CandidateRef does not match the persisted candidate".into());
    }
    if verified.manifest.get("candidateId").and_then(Value::as_str) != Some(expected.candidate_id.as_str()) {
        return Err("the manifest names another candidate".into());
    }
    if verified.manifest.get("source") != Some(&serde_json::to_value(&expected.source).unwrap_or(Value::Null)) {
        return Err("the candidate source stamp does not match its manifest".into());
    }
    Ok(verified)
}

fn integrity_check(verified: &solidcraft_io::candidate::VerifiedCandidate) -> CheckOutcome {
    let manifest_inputs = verified.manifest.get("inputs").and_then(Value::as_array).cloned().unwrap_or_default();
    let inputs: Vec<Value> = verified
        .files
        .iter()
        .map(|file| {
            let manifest = manifest_inputs.iter().find(|input| input.get("path").and_then(Value::as_str) == Some(file.path.as_str()));
            json!({
                "path": file.path,
                "kind": manifest.and_then(|input| input.get("kind")).cloned().unwrap_or(Value::Null),
                "dependencyId": manifest.and_then(|input| input.get("dependencyId")).cloned().unwrap_or(Value::Null),
                "dependencyVersion": manifest.and_then(|input| input.get("dependencyVersion")).cloned().unwrap_or(Value::Null),
                "digest": solidcraft_io::candidate::digest(&file.bytes),
                "sizeBytes": file.bytes.len(),
            })
        })
        .collect();
    let actual = json!({
        "candidateDigest": verified.candidate.candidate_digest,
        "manifestDigest": verified.candidate.manifest_digest,
        "artifactDigest": verified.candidate.artifact.digest,
        "inputs": inputs,
        "verified": true,
    });
    CheckOutcome {
        check_id: "input.integrity".into(),
        state: CheckState::Passed,
        expected: json!({"manifestDigest": verified.candidate.manifest_digest, "inputs": verified.files.len()}),
        actual: actual.clone(),
        evidence: vec![evidence_json(&actual)],
    }
}

fn rebuild_check(
    workspace: &Workspace,
    verified: &solidcraft_io::candidate::VerifiedCandidate,
    existing: Option<Session>,
) -> (CheckOutcome, Option<Session>) {
    let expected = json!({"errors": 0, "unresolvedDependencies": 0});
    let design = match workspace.design_bytes(verified) {
        Ok(bytes) => bytes,
        Err(message) => return (failed_rebuild(expected, message), existing),
    };
    let document = match solidcraft_io::read_design(&design) {
        Ok(document) => document,
        Err(error) => return (failed_rebuild(expected, format!("the captured design does not open: {error}")), existing),
    };
    let mut unresolved = Vec::new();
    for (component, link) in &document.links {
        let path = Path::new(&link.path);
        if path.is_absolute() || path.components().any(|part| matches!(part, Component::ParentDir)) {
            unresolved.push(json!({"component": component, "path": link.path, "error": "not a relative captured input"}));
            continue;
        }
        let resolved = workspace.root.join(path);
        if !resolved.starts_with(&workspace.root) || !resolved.is_file() {
            unresolved.push(json!({"component": component, "path": link.path, "error": "unresolved dependency"}));
        }
    }
    if !unresolved.is_empty() {
        let actual = json!({"errors": unresolved.len(), "unresolvedDependencies": unresolved.len(), "unresolved": unresolved});
        return (
            CheckOutcome {
                check_id: "native.rebuild".into(),
                state: CheckState::Failed,
                expected,
                actual: actual.clone(),
                evidence: vec![evidence_json(&actual)],
            },
            existing,
        );
    }
    let design_path = workspace.root.join("design.sc");
    let design_path = design_path.to_string_lossy().into_owned();
    let session = Session::opened_at(document, None, Some(&design_path));
    let param_errors: Vec<Value> = session.model.param_errors.iter().map(|(name, error)| json!({"name": name, "error": error})).collect();
    let feature_errors: Vec<Value> = session
        .model
        .results
        .iter()
        .filter_map(|result| result.error.as_ref().map(|error| json!({"feature": result.name, "error": error})))
        .collect();
    let warnings: Vec<Value> = session
        .model
        .results
        .iter()
        .filter_map(|result| result.warning.as_ref().map(|warning| json!({"feature": result.name, "warning": warning})))
        .collect();
    let world_error = session.world_state().err().map(|error| error.to_string());
    let errors = param_errors.len() + feature_errors.len() + usize::from(world_error.is_some());
    let actual = json!({
        "engineVersion": verified.manifest.get("engineVersion").cloned().unwrap_or(Value::Null),
        "formatVersion": verified.manifest.get("formatVersion").cloned().unwrap_or(Value::Null),
        "features": session.model.results.len(),
        "errors": errors,
        "unresolvedDependencies": 0,
        "paramErrors": param_errors,
        "featureErrors": feature_errors,
        "warnings": warnings,
        "worldError": world_error,
    });
    let state = if errors == 0 { CheckState::Passed } else { CheckState::Failed };
    (CheckOutcome { check_id: "native.rebuild".into(), state, expected, actual: actual.clone(), evidence: vec![evidence_json(&actual)] }, Some(session))
}

fn failed_rebuild(expected: Value, message: String) -> CheckOutcome {
    let actual = json!({"errors": 1, "unresolvedDependencies": 0, "error": message});
    CheckOutcome {
        check_id: "native.rebuild".into(),
        state: CheckState::Failed,
        expected,
        actual: actual.clone(),
        evidence: vec![evidence_json(&actual)],
    }
}

/// The candidate's exact files written to a private scratch directory so relative links resolve
/// without the live filesystem or the original container.
struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn extract(base: &Path, run_id: &str, files: &[solidcraft_io::candidate::CandidateFile]) -> Result<Self, String> {
        let root = base.join(format!("dfm-validation-{run_id}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).map_err(|error| format!("DFM validation workspace: {error}"))?;
        for file in files {
            let path = relative_path(&root, &file.path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| format!("DFM validation workspace: {error}"))?;
            }
            fs::write(&path, &file.bytes).map_err(|error| format!("DFM validation workspace: {error}"))?;
        }
        Ok(Workspace { root })
    }

    fn design_bytes(&self, verified: &solidcraft_io::candidate::VerifiedCandidate) -> Result<Vec<u8>, String> {
        verified
            .files
            .iter()
            .find(|file| file.path == "design.sc")
            .map(|file| file.bytes.clone())
            .ok_or_else(|| "the candidate has no design.sc input".to_string())
    }

    fn remove(&self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn relative_path(root: &Path, path: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', '\0']) {
            return Err(format!("unsafe candidate input path {path:?}"));
        }
        out.push(part);
    }
    if !out.starts_with(root) {
        return Err(format!("unsafe candidate input path {path:?}"));
    }
    Ok(out)
}
