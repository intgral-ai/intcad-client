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
pub use work_items::typed_view;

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

/// How one of the project's ticket, goal or Work Items commands treats its records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordAccess {
    Read,
    Write,
}

/// The one read/write classification of the project's `ticket.*`, `goal.*` and `work_item.*`
/// commands. The in-app Assistant's sign-in guard and the MCP ticket-write hold both consult it,
/// so a command cannot be a write on one route and a read on the other. An id in those areas that
/// is missing here is still a write at runtime (deny by default); [`tests::every_record_command_is_classified`]
/// fails until a new registry command is classified here.
///
/// The window-only `work_item.save` and `work_item.start_contribution` names are also classified
/// here so the generic command doors hold them.
pub const RECORD_COMMANDS: &[(&str, RecordAccess)] = &[
    ("ticket.inspect", RecordAccess::Read),
    ("ticket.list", RecordAccess::Read),
    ("work_item.gate", RecordAccess::Read),
    ("work_item.history", RecordAccess::Read),
    ("work_item.init_preview", RecordAccess::Read),
    ("work_item.inspect", RecordAccess::Read),
    ("work_item.list", RecordAccess::Read),
    ("work_item.migrate_preview", RecordAccess::Read),
    ("work_item.open_decisions", RecordAccess::Read),
    ("work_item.verify_volume", RecordAccess::Read),
    ("goal.create", RecordAccess::Write),
    ("goal.update", RecordAccess::Write),
    ("ticket.create", RecordAccess::Write),
    ("ticket.draft", RecordAccess::Write),
    ("ticket.edit", RecordAccess::Write),
    ("ticket.update", RecordAccess::Write),
    ("work_item.check", RecordAccess::Write),
    ("work_item.comment", RecordAccess::Write),
    ("work_item.commit", RecordAccess::Write),
    ("work_item.confirm_requirement", RecordAccess::Write),
    ("work_item.carry_requirement", RecordAccess::Write),
    ("work_item.choose_decision", RecordAccess::Write),
    ("work_item.close_goal", RecordAccess::Write),
    ("work_item.create", RecordAccess::Write),
    ("work_item.deliver", RecordAccess::Write),
    ("work_item.deliver_goal", RecordAccess::Write),
    ("work_item.edit", RecordAccess::Write),
    // Fetching named branches moves remote-tracking refs: a write, though it changes no file.
    ("work_item.fetch", RecordAccess::Write),
    ("work_item.init", RecordAccess::Write),
    ("work_item.integrate", RecordAccess::Write),
    ("work_item.integrate_cancel", RecordAccess::Write),
    ("work_item.integrate_publish", RecordAccess::Write),
    ("work_item.link_requirement", RecordAccess::Write),
    ("work_item.measure_volume", RecordAccess::Write),
    ("work_item.migrate", RecordAccess::Write),
    ("work_item.open_decision", RecordAccess::Write),
    ("work_item.publish", RecordAccess::Write),
    ("work_item.recover", RecordAccess::Write),
    ("work_item.restore", RecordAccess::Write),
    ("work_item.revert", RecordAccess::Write),
    ("work_item.save", RecordAccess::Write),
    ("work_item.set_delivery_target", RecordAccess::Write),
    ("work_item.start_contribution", RecordAccess::Write),
];

/// The canonical id (or, for an id not in the registry, the trimmed ASCII-case-folded spelling
/// dispatch would carry) and its access, for a command in the ticket, goal or Work Items area.
/// `None` outside it.
pub fn record_access(raw: &str) -> Option<(String, RecordAccess)> {
    let id = match resolve_id(raw) {
        Some(id) => id.to_string(),
        // Dispatch normalises a registered id with `find` (trim + ASCII case fold); an unknown id
        // keeps that same normalisation so a prefix cannot be hidden behind whitespace or case.
        None => raw.trim().to_ascii_lowercase(),
    };
    if !matches!(id.split('.').next().unwrap_or_default(), "ticket" | "goal" | "work_item") {
        return None;
    }
    let access = RECORD_COMMANDS
        .iter()
        .find(|(known, _)| *known == id)
        .map_or(RecordAccess::Write, |(_, access)| *access);
    Some((id, access))
}

/// The id to name when `raw` writes the project's tickets, goals or Work Items, or `None` when it
/// reads them or is outside those areas. Unknown ids in the areas count as writes.
pub fn record_write(raw: &str) -> Option<String> {
    let (id, access) = record_access(raw)?;
    (access == RecordAccess::Write).then_some(id)
}

/// Check local evidence before an Assistant command that could otherwise start a lazy fetch.
pub fn require_local_record_objects(root: &std::path::Path) -> std::result::Result<(), crate::work_items::GitError> {
    crate::work_items::Git::open_bounded(root, std::time::Instant::now() + std::time::Duration::from_secs(60), 2048)?
        .require_complete_local_objects()
}

/// Classify at the executor too: this strict read scope must never run a write.
pub fn execute_window_record_read(session: &mut Session, host: &Host, id: &str, params: &Value) -> Option<Result<Value>> {
    let (_, access) = record_access(id)?;
    if access != RecordAccess::Read {
        return None;
    }
    crate::work_items::Git::with_window_evidence(|| execute(session, host, id, params))
}

/// Create a Work Item under the goal supplied by the native window, not the tool. The admitted
/// writer travels with the call; the shared record boundary rechecks it before it writes.
pub fn execute_window_create(
    session: &Session, host: &Host, params: &Value, enclosing: &str, destination: Option<&str>,
    admit: &crate::work_items::action::WriteAdmission,
) -> Result<Value> {
    crate::work_items::action::with_write_admission(admit, || {
        work_items::create_in_scope(session, host, params, Some(enclosing), destination)
    })
}

/// Why the project cannot use the parameters of a bound window's create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowCreateRefusal {
    /// A `parent` link names something other than the goal the window is bound to.
    ParentNotBoundGoal { field: String },
    /// Any other parameter the create rejects before it opens the project.
    Invalid { field: String },
}

impl WindowCreateRefusal {
    /// The parameter field that was refused, for `errorDetails.details.field`.
    pub fn field(&self) -> &str {
        match self {
            Self::ParentNotBoundGoal { field } | Self::Invalid { field } => field,
        }
    }
}

/// Whether [`execute_window_create`] would refuse these parameters before it opens the project,
/// so before any write could start. It reads and writes nothing. `None` does not promise the
/// create succeeds: every check that needs the project still runs in the create itself.
pub fn window_create_refusal(host: &Host, params: &Value, enclosing: &str) -> Option<WindowCreateRefusal> {
    work_items::window_create_refusal(host, params, enclosing)
}

/// Why the project cannot use the parameters of another bound-window write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowWriteRefusal {
    /// A check was given reported `inputs` together with repository `paths` or `requirements`.
    CheckInputsAndFiles { field: String },
    /// A Decision option has no `review`, so a person could never choose it in the window.
    DecisionOptionWithoutReview { field: String },
    /// Two Decision options name the same `review`, so choosing either would do the same thing.
    DecisionOptionsShareReview { field: String },
    /// Any other parameter the write rejects before it opens the project.
    Invalid { field: String },
}

impl WindowWriteRefusal {
    /// The parameter field that was refused, for `errorDetails.details.field`.
    pub fn field(&self) -> &str {
        match self {
            Self::CheckInputsAndFiles { field }
            | Self::DecisionOptionWithoutReview { field }
            | Self::DecisionOptionsShareReview { field }
            | Self::Invalid { field } => field,
        }
    }
}

/// Whether [`execute_window_write`] would refuse these parameters before it opens the project,
/// so before any write could start. It reads and writes nothing, and it runs the very check the
/// command runs first, so it never refuses a call the command would have taken. `None` does not
/// promise the write succeeds, and is also the answer for a command whose parameters cannot be
/// judged without the project: every such check still runs in the command itself.
pub fn window_write_refusal(host: &Host, id: &str, params: &Value) -> Option<WindowWriteRefusal> {
    work_items::window_write_refusal(host, resolve_id(id)?, params)
}

/// Keep the native assistant's edit restrictions out of the ordinary project command.
pub fn execute_window_edit(
    session: &Session, host: &Host, params: &Value, admit: &crate::work_items::action::WriteAdmission,
) -> Result<Value> {
    crate::work_items::action::with_write_admission(admit, || {
        work_items::edit_in_scope(session, host, params, true)
    })
}

/// The window's generic record writes. Each runs under its admitted writer; the shared record
/// boundary rechecks it before it writes. `None` leaves the id to another route.
pub fn execute_window_write(
    session: &Session, host: &Host, id: &str, params: &Value,
    admit: &crate::work_items::action::WriteAdmission,
) -> Option<Result<Value>> {
    let command = resolve_id(id)?;
    let with = |write: &dyn Fn() -> Result<Value>| {
        Some(crate::work_items::action::with_write_admission(admit, write))
    };
    match command {
        "work_item.check" => with(&|| work_items::check_in_scope(session, host, params)),
        "work_item.comment" => with(&|| work_items::comment_in_scope(session, host, params)),
        "work_item.integrate" => with(&|| work_items::integrate_in_scope(session, host, params)),
        "work_item.integrate_cancel" => {
            with(&|| work_items::integrate_cancel_in_scope(session, host, params))
        }
        "work_item.link_requirement" => {
            with(&|| work_items::link_requirement_in_scope(session, host, params))
        }
        "work_item.open_decision" => {
            with(&|| work_items::open_decision_in_scope(session, host, params))
        }
        _ => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> impl Iterator<Item = &'static CommandSpec> {
        project::COMMANDS.iter().chain(ticket::COMMANDS).chain(work_items::COMMANDS)
    }

    /// A newly added ticket, goal or Work Item command fails here until someone classifies it.
    #[test]
    fn every_record_command_is_classified() {
        for spec in registry() {
            if !matches!(spec.id.split('.').next().unwrap_or_default(), "ticket" | "goal" | "work_item") {
                continue;
            }
            let hits: Vec<_> = RECORD_COMMANDS.iter().filter(|(id, _)| *id == spec.id).collect();
            assert_eq!(hits.len(), 1, "{} must be classified exactly once in RECORD_COMMANDS", spec.id);
        }
        for (id, _) in RECORD_COMMANDS {
            assert!(
                registry().any(|spec| spec.id == *id) || matches!(*id, "work_item.save" | "work_item.start_contribution"),
                "RECORD_COMMANDS names an id the registry and the Assistant branch do not: {id}"
            );
        }
        assert_eq!(
            RECORD_COMMANDS.len(),
            RECORD_COMMANDS.iter().map(|(id, _)| *id).collect::<std::collections::BTreeSet<_>>().len(),
            "a command is classified twice"
        );
    }

    #[test]
    fn unknown_record_ids_deny_and_reads_stay_reads() {
        assert_eq!(record_access(" ticket.list "), Some(("ticket.list".into(), RecordAccess::Read)));
        assert_eq!(record_access("TICKET.INSPECT"), Some(("ticket.inspect".into(), RecordAccess::Read)));
        assert_eq!(record_access("work_item.migrate_preview"), Some(("work_item.migrate_preview".into(), RecordAccess::Read)));
        assert_eq!(record_access("work_item.gate"), Some(("work_item.gate".into(), RecordAccess::Read)));
        assert_eq!(record_access("work_item.open_decisions"), Some(("work_item.open_decisions".into(), RecordAccess::Read)));
        assert_eq!(record_access("ticket.archive"), Some(("ticket.archive".into(), RecordAccess::Write)));
        assert_eq!(record_access(" Work_Item.New_Write "), Some(("work_item.new_write".into(), RecordAccess::Write)));
        assert_eq!(record_access("project.inspect"), None);
        assert_eq!(record_access("tickets.archive"), None);
        assert_eq!(record_write("ticket.list"), None);
        assert_eq!(record_write("work_item.fetch"), Some("work_item.fetch".into()));
        assert_eq!(record_write("work_item.commit"), Some("work_item.commit".into()));
        assert_eq!(record_write("ticket.archive"), Some("ticket.archive".into()));
        assert_eq!(record_write("goal.update"), Some("goal.update".into()));
        assert_eq!(record_write("goal.archive"), Some("goal.archive".into()));
        assert_eq!(record_write("project.archive"), None);
    }
}
