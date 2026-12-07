//! Client-only command contracts and execution. The host authorizes requests before invoking these handlers.
use schemars::Schema;
use serde_json::{Value, json};
use solidcraft_engine::{EngineError, Result, Session, params::bad, schema::{Contract, ParamCheck}};

use crate::project::tickets::Host;

mod project;
mod ticket;
mod ticket_target;
mod work_items;

pub use ticket_target::{TicketTarget, TicketTargetError};

type Run = fn(&mut Session, &Host, &Value) -> Result<Value>;

pub struct CommandSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub params: &'static str,
    pub reads_model: bool,
    pub contract: Option<&'static dyn Contract>,
    pub output: Option<fn() -> Schema>,
    run: Run,
}

impl CommandSpec {
    const fn new(id: &'static str, label: &'static str, run: Run) -> Self {
        Self { id, label, run, icon: "", params: "", reads_model: true, contract: None, output: None }
    }
    const fn icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }
    const fn params(mut self, params: &'static str) -> Self {
        self.params = params;
        self
    }
    const fn doc_only(mut self) -> Self {
        self.reads_model = false;
        self
    }
    const fn contract(mut self, contract: &'static dyn Contract) -> Self {
        self.contract = Some(contract);
        self
    }
    const fn output(mut self, output: fn() -> Schema) -> Self {
        self.output = Some(output);
        self
    }
}

pub fn find(id: &str) -> Option<&'static CommandSpec> {
    let id = id.trim();
    project::COMMANDS.iter().chain(ticket::COMMANDS).chain(work_items::COMMANDS).find(|spec| spec.id.eq_ignore_ascii_case(id))
}

/// Resolve the spelling used by policy before dispatching a private or Platform command.
pub fn resolve_id(id: &str) -> Option<&'static str> {
    find(id).map(|spec| spec.id).or_else(|| solidcraft_engine::resolve_command_id(id))
}

/// Run a recognized private command. `None` leaves dispatch to the caller; a refusal
/// is a matched command and must not retry through a different route.
pub fn execute(session: &mut Session, host: &Host, id: &str, params: &Value) -> Option<Result<Value>> {
    let spec = find(id)?;
    let empty = Value::Object(Default::default());
    let params = if params.is_null() { &empty } else { params };
    if let Some(check) = session.command_check() {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(spec.id, params, session))) {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => return Some(Err(EngineError::Refused { cmd: spec.id.into(), reason })),
            Err(_) => return Some(Err(EngineError::Internal(spec.id.into(), "the host's command check failed".into()))),
        }
    }
    let level = session.param_check;
    let issues = match (level, spec.contract) {
        (ParamCheck::Off, _) | (_, None) => Vec::new(),
        (_, Some(contract)) => contract.check(params),
    };
    if level == ParamCheck::Strict && let Some(first) = issues.first() {
        return Some(Err(bad(spec.id, first.message.clone())));
    }
    let result = (spec.run)(session, host, params);
    Some(match result {
        Ok(Value::Object(mut reply)) if level == ParamCheck::Warn && !issues.is_empty() => {
            reply.insert("param_warnings".into(), json!(issues.iter().map(|i| i.message.as_str()).collect::<Vec<_>>()));
            Ok(Value::Object(reply))
        }
        other => other,
    })
}
