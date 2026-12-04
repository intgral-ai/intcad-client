//! `intcad-cli validate`: drive the engine's local `ValidationPort` from a scriptable CLI.
//!
//! The request is the contract's `submit` payload (`candidate`, `profile`, `requestId`); the
//! actual `CheckProfile` for a task profile comes from `--profile FILE`. `submit` runs the local
//! headless worker to a terminal state and prints `status`.

use std::path::{Path, PathBuf};

use serde_json::Value;

use intcad_client_dfm::dfm::service::{PRIVATE_QUEUE_DIR, ensure_disjoint_queues, queue_roots_for, validation_store_root};
use intcad_entitlement::RefusalCode;
use solidcraft_engine::schema::snapshot::CandidateRef;
use solidcraft_engine::validation::{
    CheckProfile, LiveDocument, ProfileRef, SkillValidationRequest, ValidationPort, native_basic_profile, profile_ref, text_to_cad_profile_ref,
    validate_skill_snapshot,
};

/// `validate`'s lines in the top-level usage.
pub const USAGE: &str = "  intcad-cli validate submit <request.json> [--profile FILE] [--candidate-dir DIR] [--validation-dir DIR] [--json-out FILE]\n  intcad-cli validate skill <request.json> --profile FILE [--candidate-dir DIR] [--validation-dir DIR] [--json-out FILE]\n  intcad-cli validate status <runId> [--candidate-dir DIR] [--validation-dir DIR] [--json-out FILE]\n  intcad-cli validate report <runId> [--candidate-dir DIR] [--validation-dir DIR] [--out FILE]\n  intcad-cli validate cancel <runId> [--candidate-dir DIR] [--validation-dir DIR] [--json-out FILE]\n      (submit admits the candidate/profile job, runs the local headless worker and prints its status;\n       skill uses the same port through the UI-free skill path, requires live {documentId, revision}\n       and prints the bound SkillValidationReport. A quality failure is a terminal report, not a CLI\n       error. --profile is the complete task profile; native-basic needs none. The request is\n       {candidate, profile, requestId[, live]} and requestId is '<unix-ms>:<uuid-v4>'. --json-out/--out\n       write the same JSON to a file. A resolved profile containing a dfm.* check is a controlled\n       check. It is refused whole in this build and the DFM part is never silently skipped. Plain\n       validation stays free and offline. Nothing retries automatically.)\n";

struct SubmitRequest {
    candidate: CandidateRef,
    profile: ProfileRequest,
    request_id: String,
    owner: Option<String>,
    live: Option<LiveDocument>,
}

struct ProfileRequest {
    profile_id: String,
    version: String,
    digest: Option<String>,
}

fn parse_submit_request(value: &Value) -> Result<SubmitRequest, String> {
    let object = value.as_object().ok_or_else(|| "the request must be a JSON object".to_string())?;
    let candidate: CandidateRef = serde_json::from_value(object.get("candidate").cloned().ok_or_else(|| "the request needs candidate".to_string())?)
        .map_err(|error| format!("candidate: {error}"))?;
    let profile = object.get("profile").and_then(Value::as_object).ok_or_else(|| "the request needs profile".to_string())?;
    let text = |key: &str| profile.get(key).and_then(Value::as_str).map(str::to_string);
    let profile_id = text("profileId").ok_or_else(|| "the request needs profile.profileId".to_string())?;
    let version = text("version").ok_or_else(|| "the request needs profile.version".to_string())?;
    let digest = text("digest").filter(|digest| !digest.is_empty());
    let request_id = object.get("requestId").and_then(Value::as_str).ok_or_else(|| "the request needs requestId".to_string())?.to_string();
    let owner = object.get("owner").and_then(Value::as_str).map(str::to_string);
    let live = object.get("live").map(|value| serde_json::from_value(value.clone()).map_err(|error| format!("live: {error}"))).transpose()?;
    Ok(SubmitRequest { candidate, profile: ProfileRequest { profile_id, version, digest }, request_id, owner, live })
}

fn read_request(path: &str) -> Result<SubmitRequest, String> {
    let value: Value = serde_json::from_str(
        &solidcraft_engine::io::vfs::read_to_string(path, solidcraft_engine::io::limits::max_design_bytes())
            .map_err(|error| format!("{path}: {error}"))?,
    )
    .map_err(|error| format!("{path}: {error}"))?;
    parse_submit_request(&value).map_err(|error| format!("{path}: {error}"))
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == name).and_then(|index| args.get(index + 1)).map(String::as_str)
}

fn positional(args: &[String]) -> Vec<&String> {
    let mut out = Vec::new();
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        if arg.starts_with("--") {
            index += if matches!(arg.as_str(), "--json-out" | "--out" | "--profile" | "--candidate-dir" | "--validation-dir") { 2 } else { 1 };
            continue;
        }
        out.push(arg);
        index += 1;
    }
    out
}

fn candidate_dir(args: &[String]) -> PathBuf {
    if let Some(dir) = flag(args, "--candidate-dir") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("SOLIDCRAFT_CANDIDATE_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    solidcraft_engine::recovery::data_dir().map(|dir| dir.join("validation-candidates")).unwrap_or_else(|| PathBuf::from("validation-candidates"))
}

fn validation_dir(args: &[String]) -> PathBuf {
    if let Some(dir) = flag(args, "--validation-dir") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = std::env::var_os("SOLIDCRAFT_VALIDATION_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    solidcraft_engine::recovery::data_dir().map(|dir| dir.join("validation")).unwrap_or_else(|| PathBuf::from("validation"))
}

fn output(args: &[String]) -> Option<&str> {
    flag(args, "--json-out").or_else(|| flag(args, "--out"))
}

fn requested_profile(request: &ProfileRequest) -> ProfileRef {
    ProfileRef { profile_id: request.profile_id.clone(), version: request.version.clone(), digest: request.digest.clone().unwrap_or_default() }
}

/// What a resolved profile contains. The class comes from the resolved profile, never from the
/// request's profile name, profile id or request id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileScope {
    /// No DFM check: ordinary validation stays free, offline and anonymous.
    Free,
    /// At least one DFM check: the whole mixed request is one controlled check.
    Dfm,
}

/// Classify a resolved profile conservatively.
///
/// A check whose kind or id starts with `dfm.` is a DFM check. Unknown profile text is not trusted
/// to hide a DFM requirement: a host profile that names one is classified controlled even when
/// the runner would later mark that kind unsupported.
pub fn profile_scope(profile: &CheckProfile) -> ProfileScope {
    if profile.checks.iter().any(|check| check.kind.starts_with("dfm.") || check.check_id.starts_with("dfm.")) {
        ProfileScope::Dfm
    } else {
        ProfileScope::Free
    }
}

fn coded_refusal(code: RefusalCode, message: impl std::fmt::Display) -> String {
    format!("{}: {message}", code.as_str())
}

/// A CLI store override cannot make the generic worker or observer open a private queue.
fn check_store(store: &Path) -> Result<(), String> {
    let private_component = |path: &Path| path.components().any(|part| part.as_os_str() == PRIVATE_QUEUE_DIR);
    let runs = store.join("runs");
    if private_component(store) || runs.ancestors().filter_map(|path| path.canonicalize().ok()).any(|path| private_component(&path)) {
        return Err(coded_refusal(RefusalCode::CapabilityDenied, "the CLI cannot use a private DFM validation queue"));
    }
    if let Some(private_base) = validation_store_root() {
        ensure_disjoint_queues(&queue_roots_for(&private_base, store)).map_err(|error| coded_refusal(RefusalCode::CapabilityDenied, error))?;
    }
    // A legacy CLI store may contain the pinned Platform port's durable controlled-run marker.
    // Do not reconcile, cancel, or read through such a store under the free validation entry.
    let entries = match std::fs::read_dir(&runs) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", runs.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|error| format!("{}: {error}", runs.display()))?;
        if entry.file_name().as_encoded_bytes().ends_with(b".controlled.json") {
            return Err(coded_refusal(RefusalCode::CapabilityDenied, "the CLI cannot use a validation store containing controlled runs"));
        }
    }
    Ok(())
}

/// Run one `validate` mode.
pub fn run(args: &[String]) -> Result<(), String> {
    let positionals = positional(args);
    let mode = positionals.first().map(|arg| arg.as_str()).ok_or_else(|| format!("usage:\n{USAGE}"))?;
    let store = validation_dir(args);
    let candidates = candidate_dir(args);
    // Only an admitted worker reconciles. Status/report/cancel are read-only observers:
    // opening them must not turn another process's live job into a restart.
    let open = || {
        check_store(&store)?;
        ValidationPort::open(store.clone(), candidates.clone()).map_err(|error| error.to_string())
    };
    let observer = || {
        check_store(&store)?;
        ValidationPort::open_read_only(store.clone(), candidates.clone()).map_err(|error| error.to_string())
    };
    match mode {
        "submit" => {
            let request_path = positionals.get(1).ok_or_else(|| "validate submit needs <request.json>".to_string())?;
            let request = read_request(request_path)?;
            let profile = resolve_profile(args, &request.profile)?;
            let reference = profile_ref(&profile).map_err(|error| error.to_string())?;
            let supplied = requested_profile(&request.profile);
            if !supplied.digest.is_empty() && supplied.digest != reference.digest {
                return Err(format!(
                    "PROFILE_UNSUPPORTED: request profile digest {} does not match the resolved profile {}",
                    supplied.digest, reference.digest
                ));
            }
            if supplied.profile_id != reference.profile_id || supplied.version != reference.version {
                return Err("PROFILE_UNSUPPORTED: request profile identity does not match --profile".to_string());
            }
            let owner = request.owner.as_deref().unwrap_or("local");
            if profile_scope(&profile) == ProfileScope::Dfm {
                // The Platform port cannot settle a claimed CLI DFM run. Refuse before
                // opening the store or asking for account authority.
                return Err(coded_refusal(RefusalCode::AuthUnavailable, "controlled CLI DFM is unavailable"));
            }
            let port = open()?;
            let reference = port.register_profile(profile).map_err(|error| error.to_string())?;
            let submitted = port.submit_for(&request.candidate, &reference, &request.request_id, owner).map_err(|error| error.to_string())?;
            port.pump_free().map_err(|error| error.to_string())?;
            let status = port.status(&submitted.run_id).map_err(|error| error.to_string())?;
            print_json(&serde_json::to_value(status).map_err(|error| error.to_string())?, output(args))
        }
        "skill" => {
            let request_path = positionals.get(1).ok_or_else(|| "validate skill needs <request.json>".to_string())?;
            let request = read_request(request_path)?;
            let live = request.live.ok_or_else(|| "validate skill needs live: {documentId, revision}".to_string())?;
            let profile = resolve_profile(args, &request.profile)?;
            if profile_scope(&profile) == ProfileScope::Dfm {
                return Err(coded_refusal(RefusalCode::UnsafeToStart, "a mixed skill profile cannot be billed on this path"));
            }
            let reference = text_to_cad_profile_ref(&profile).map_err(|error| error.to_string())?;
            let supplied = requested_profile(&request.profile);
            if !supplied.digest.is_empty() && supplied.digest != reference.digest {
                return Err(format!(
                    "PROFILE_UNSUPPORTED: request profile digest {} does not match the resolved profile {}",
                    supplied.digest, reference.digest
                ));
            }
            if supplied.profile_id != reference.profile_id || supplied.version != reference.version {
                return Err("PROFILE_UNSUPPORTED: request profile identity does not match --profile".to_string());
            }
            let port = open()?;
            let report = validate_skill_snapshot(&port, SkillValidationRequest::new(&request.candidate, profile, request.request_id).with_live(live))
                .map_err(|error| error.to_string())?;
            print_json(&serde_json::to_value(report).map_err(|error| error.to_string())?, output(args))
        }
        "status" => {
            let run_id = positionals.get(1).ok_or_else(|| "validate status needs <runId>".to_string())?;
            let status = observer()?.status(run_id).map_err(|error| error.to_string())?;
            print_json(&serde_json::to_value(status).map_err(|error| error.to_string())?, output(args))
        }
        "report" => {
            let run_id = positionals.get(1).ok_or_else(|| "validate report needs <runId>".to_string())?;
            let report = observer()?.report(run_id).map_err(|error| error.to_string())?;
            print_json(&serde_json::to_value(report).map_err(|error| error.to_string())?, output(args))
        }
        "cancel" => {
            let run_id = positionals.get(1).ok_or_else(|| "validate cancel needs <runId>".to_string())?;
            let cancelled = observer()?.cancel(run_id).map_err(|error| error.to_string())?;
            print_json(&serde_json::to_value(cancelled).map_err(|error| error.to_string())?, output(args))
        }
        other => Err(format!("validate: unknown mode `{other}`\nusage:\n{USAGE}")),
    }
}

fn resolve_profile(args: &[String], requested: &ProfileRequest) -> Result<CheckProfile, String> {
    let file = flag(args, "--profile");
    match file {
        Some(path) => {
            let bytes = solidcraft_engine::io::vfs::read_to_string(path, solidcraft_engine::io::limits::max_design_bytes())
                .map_err(|error| format!("{path}: {error}"))?;
            let profile: CheckProfile = serde_json::from_str(&bytes).map_err(|error| format!("{path}: {error}"))?;
            if profile.profile_id != requested.profile_id || profile.version != requested.version {
                return Err(format!(
                    "PROFILE_UNSUPPORTED: --profile is {} {}, the request asks for {} {}",
                    profile.profile_id, profile.version, requested.profile_id, requested.version
                ));
            }
            Ok(profile)
        }
        None => {
            if requested.profile_id == solidcraft_engine::validation::NATIVE_BASIC_ID
                && requested.version == solidcraft_engine::validation::NATIVE_BASIC_VERSION
            {
                return Ok(native_basic_profile());
            }
            // A task profile must be supplied; the host never invents requirements.
            Err(format!(
                "PROFILE_UNSUPPORTED: {} {} is not native-basic; pass its complete profile with --profile",
                requested.profile_id, requested.version
            ))
        }
    }
}

fn print_json(value: &Value, file: Option<&str>) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    text.push('\n');
    match file {
        Some(path) => std::fs::write(path, text).map_err(|error| format!("{path}: {error}")),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}
