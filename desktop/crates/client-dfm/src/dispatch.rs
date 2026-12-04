//! Client-owned dispatch: the private DFM commands are handled here, before the generic
//! `Session::execute` entry. They are never registered in the Platform registry.

use serde_json::Value;

use solidcraft_engine::schema::{TypedContract, run_checked};
use solidcraft_engine::{EngineError, Session};

use crate::dfm::service;
use crate::schema::dfm::{
    DfmCancelParams, DfmCancelReply, DfmCheckParams, DfmCheckReply, DfmStatusParams, DfmStatusReply, InspectDfmParams, InspectDfmReply,
};

const CHECK_CONTRACT: TypedContract<DfmCheckParams> = TypedContract::new();
const CANCEL_CONTRACT: TypedContract<DfmCancelParams> = TypedContract::new();
const STATUS_CONTRACT: TypedContract<DfmStatusParams> = TypedContract::new();
const INSPECT_CONTRACT: TypedContract<InspectDfmParams> = TypedContract::new();

fn bad(command: &str, message: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: command.to_string(), msg: message.into() }
}

/// Intercept a private DFM command. `None` means the command is not private and the caller may
/// pass it to the generic Session.
pub fn dispatch(session: &mut Session, command: &str, params: &Value) -> Option<Result<Value, EngineError>> {
    // `Session::execute` reads `null` as `{}`; the private entries keep that frozen behaviour.
    let empty = Value::Object(Default::default());
    let params = if params.is_null() { &empty } else { params };
    match command {
        "dfm.check" => Some(run_checked(session, params, "dfm.check", &CHECK_CONTRACT, check)),
        "dfm.cancel" => Some(run_checked(session, params, "dfm.cancel", &CANCEL_CONTRACT, cancel)),
        "dfm.status" => Some(run_checked(session, params, "dfm.status", &STATUS_CONTRACT, status)),
        "inspect.dfm" => Some(run_checked(session, params, "inspect.dfm", &INSPECT_CONTRACT, inspect)),
        _ => None,
    }
}

/// The Client's command entry: private DFM commands are handled here; every other command is
/// passed to `Session::execute` unchanged.
pub fn execute(session: &mut Session, command: &str, params: &Value) -> Result<Value, EngineError> {
    match dispatch(session, command, params) {
        Some(result) => result,
        None => session.execute(command, params),
    }
}

fn check(session: &mut Session, _: &Value) -> Result<Value, EngineError> {
    let ticket = service::start(session).map_err(|error| bad("dfm.check", error.to_string()))?;
    serde_json::to_value(DfmCheckReply {
        project_id: ticket.project_id,
        project_name: ticket.project_name,
        candidate_digest: ticket.candidate_digest,
        config_digest: ticket.config_digest,
        sheets: ticket.sheets,
        replaces_running: ticket.replaces_running,
    })
    .map_err(|error| bad("dfm.check", format!("the result could not be written: {error}")))
}

fn cancel(_: &mut Session, _: &Value) -> Result<Value, EngineError> {
    serde_json::to_value(DfmCancelReply { cancelled: service::cancel() })
        .map_err(|error| bad("dfm.cancel", format!("the result could not be written: {error}")))
}

fn status(_: &mut Session, _: &Value) -> Result<Value, EngineError> {
    let status = service::status();
    serde_json::to_value(DfmStatusReply {
        running: status.running,
        active_run: status.active_run,
        last_run: status.last_run,
        last_outcome: status.last_outcome,
        last_reason: status.last_reason,
        error: status.error,
    })
    .map_err(|error| bad("dfm.status", format!("the result could not be written: {error}")))
}

fn inspect(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let params: InspectDfmParams = serde_json::from_value(params.clone()).map_err(|error| bad("inspect.dfm", error.to_string()))?;
    let inspection = service::inspect(session, params.run.as_deref(), params.model_digest.as_deref())
        .map_err(|error| bad("inspect.dfm", error.to_string()))?;
    serde_json::to_value(InspectDfmReply {
        available: inspection.available,
        running: inspection.running,
        run_id: inspection.run_id,
        outcome: inspection.outcome,
        reason: inspection.reason,
        model_version: inspection.model_version,
        candidate_digest: inspection.candidate_digest,
        config_digest: inspection.config_digest,
        freshness: inspection.freshness,
        findings: inspection.findings,
        summary: inspection.summary,
        source_revision: inspection.source_revision,
    })
    .map_err(|error| bad("inspect.dfm", format!("the result could not be written: {error}")))
}
