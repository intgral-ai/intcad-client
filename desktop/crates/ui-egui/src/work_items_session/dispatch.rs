//! Native execution of one Work Items operation in its admitting window.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use intcad_project::{
    command::{self, RecordAccess},
    project::tickets::{Host, Person},
    work_items::{self, ContributionStarted, Delivery, Git, Item, WorkItems},
};
use serde_json::{Map, Value, json};
use solidcraft_engine::Session;

use super::{WorkLease, check_save_lease, rebind_opened_contribution};
use crate::{ControlRequest, SolveApp, control, execution_guard};

#[derive(Debug)]
pub struct WorkFields(Map<String, Value>);

// Keep the request parser and the native result discriminants on the same list. Read/write
// authority comes from the project's command table, independently of the allowed fields here.
macro_rules! work_actions {
    ($($kind:ident => $id:literal [$($required:literal),*] [$($optional:literal),*]),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Kind { $($kind),+ }

        /// Operations admitted by the native window. Field construction is checked at intake.
        #[derive(Debug)]
        pub enum WorkAction { $($kind(WorkFields)),+ }

        impl Kind {
            const ALL: &'static [Self] = &[$(Self::$kind),+];

            fn from_command(command: &str) -> Option<Self> {
                match command.trim().to_ascii_lowercase().as_str() {
                    $(concat!("work_item.", $id) => Some(Self::$kind),)+
                    _ => None,
                }
            }

            fn command(self) -> &'static str {
                match self {
                    $(Self::$kind => concat!("work_item.", $id),)+
                }
            }

            fn parse(self, input: &Value) -> Result<WorkAction, WorkFailure> {
                let fields = self.decode(input)?;
                Ok(match self { $(Self::$kind => WorkAction::$kind(fields),)+ })
            }

            fn fields(self) -> (&'static [&'static str], &'static [&'static str]) {
                match self { $(Self::$kind => (&[$($required),*], &[$($optional),*]),)+ }
            }
        }

        impl WorkAction {
            fn kind(&self) -> Kind {
                match self {
                    $(Self::$kind(_) => Kind::$kind,)+
                }
            }

            fn into_fields(self) -> Map<String, Value> {
                match self {
                    $(Self::$kind(WorkFields(fields)) => fields,)+
                }
            }
        }
    }
}

work_actions! {
    List => "list" [] [],
    Inspect => "inspect" ["id"] [],
    History => "history" [] ["item"],
    Gate => "gate" [] [],
    OpenDecisions => "open_decisions" [] [],
    Create => "create" ["kind", "title"] ["key", "description", "links", "requirement", "decision"],
    Comment => "comment" ["id", "text"] ["action"],
    Edit => "edit" ["id", "seen"] ["title", "description", "links", "requirement", "decision", "why"],
    LinkRequirement => "link_requirement" ["requirement", "seen"] [],
    OpenDecision => "open_decision" ["title", "resolves", "alternatives"] ["description"],
    Check => "check" ["item", "result"] ["inputs", "paths", "requirements", "measured", "uncovered", "action"],
    Integrate => "integrate" [] ["item"],
    IntegratePublish => "integrate_publish" [] [],
    IntegrateCancel => "integrate_cancel" [] [],
    CloseGoal => "close_goal" [] [],
    DeliverGoal => "deliver_goal" [] [],
    Save => "save" [] [],
    StartContribution => "start_contribution" [] ["item"],
}

#[derive(PartialEq, Eq)]
enum ToolEffect {
    Read,
    ProjectWrite,
    Save,
    StartCopy,
}

impl Kind {
    fn effect(self) -> ToolEffect {
        match self {
            Self::Save => ToolEffect::Save,
            Self::StartContribution => ToolEffect::StartCopy,
            _ if command::record_access(self.command())
                .is_some_and(|(_, access)| access == RecordAccess::Read) =>
            {
                ToolEffect::Read
            }
            _ => ToolEffect::ProjectWrite,
        }
    }

    fn label(self) -> &'static str {
        match self.effect() {
            ToolEffect::Save => "Save the active design to the project",
            ToolEffect::StartCopy => "Open a contribution copy in the window",
            _ => {
                command::find(self.command())
                    .expect("the named tool is a registered project command")
                    .label
            }
        }
    }

    fn description(self) -> String {
        match self {
            Self::OpenDecision => "Open a Decision for a person to choose. `resolves` takes item ids from \
                `list` or `inspect` (`work_item.list` / `work_item.inspect`: the goal, a ticket or a \
                requirement), not the keys a person sees. `resolves` must list the goal and each \
                requirement the person may waive. Every option in `alternatives` must carry `review`, \
                the id `work_item.integrate` returned when it was called for the goal (not for a \
                ticket): call `work_item.integrate` for the goal first, then pass the id it returned. \
                `candidate` is filled by the app. An option without a `review` cannot be chosen by the \
                person, and `open_decision` refuses it. Each option is one reviewed design the person \
                can accept; choosing it excuses what that design misses among `resolves`. Do not add \
                an option that means no or keep the requirement, and do not give two options the \
                same `review`: the person can answer None of these, which answers the Decision with \
                nothing excused, and you are then told to continue."
                .into(),
            Self::Create => "Create a Work Item. `requirement` is for kind `requirement` only; `decision` \
                is for kind `decision` only; do not combine the typed members a kind does not take."
                .into(),
            Self::Edit => "Edit a Work Item. `requirement` or `decision` must match the item's kind."
                .into(),
            Self::Check => "A check takes either reported `inputs` or the project `paths` and \
                `requirements`, not both."
                .into(),
            _ => self.label().into(),
        }
    }

    fn property(self, field: &str) -> Value {
        match field {
            "kind" => json!({"type":"string", "enum":["goal","ticket","requirement","decision"]}),
            "result" => json!({"type":"string", "enum":["pass","miss","not_checked","manual"]}),
            "links" => links_schema(),
            "alternatives" => alternatives_schema(),
            "paths" => {
                let mut schema = string_array_schema();
                schema["minItems"] = json!(1);
                schema["description"] = json!(
                    "Project files to pin. Use with optional `requirements`, not together with `inputs`."
                );
                schema
            }
            "requirements" => {
                let mut schema = string_array_schema();
                if self == Self::Check {
                    schema["description"] = json!(
                        "Requirement ids to pin with `paths`, not together with `inputs`."
                    );
                }
                schema
            }
            "uncovered" => string_array_schema(),
            "resolves" => {
                let mut schema = string_array_schema();
                schema["minItems"] = json!(1);
                schema["description"] = json!(
                    "Item ids the decision resolves: the goal and each requirement the person may waive. Use ids from `list` or `inspect`, not the keys a person sees."
                );
                schema
            }
            "requirement" if self != Self::LinkRequirement => {
                let mut schema = requirement_schema();
                if self == Self::Create {
                    schema["description"] = json!(
                        "Typed requirement members. Use only when `kind` is `requirement`, never with a decision."
                    );
                }
                schema
            }
            "decision" => {
                let mut schema = decision_schema();
                if self == Self::Create {
                    schema["description"] = json!(
                        "Typed decision members. Use only when `kind` is `decision`, never with a requirement."
                    );
                }
                schema
            }
            "inputs" => {
                let mut schema = inputs_schema();
                schema["description"] = json!(
                    "Reported check inputs. Use either `inputs` or project `paths` with optional `requirements`, not both."
                );
                schema
            }
            "measured" => json!({"type":"number"}),
            _ => json!({"type":"string"}),
        }
    }

    fn schema(self) -> Value {
        let (required, optional) = self.fields();
        let properties: Map<String, Value> = required.iter().chain(optional).map(|field|
            ((*field).into(), self.property(field))).collect();
        json!({
            "type":"object",
            "properties":properties,
            "required":required,
            "additionalProperties":false,
        })
    }

    /// The shape the window intake checks before a call starts. Edit keeps its nested members
    /// shallow: only the project can tell which typed members an item kind takes, and its policy
    /// refusal must come before a shape refusal for a member the person must decide.
    fn intake_property(self, field: &str) -> Value {
        if self == Self::Edit {
            return match field {
                "links" | "alternatives" => json!({"type":"array","items":{"type":"object"}}),
                "requirement" | "decision" => json!({"type":"object"}),
                "measured" => json!({"type":"number"}),
                _ => json!({"type":"string"}),
            };
        }
        self.property(field)
    }

    fn decode(self, input: &Value) -> Result<WorkFields, WorkFailure> {
        let invalid = |field: &str| WorkFailure::new(Reason::Invalid).with_field(field);
        let (required, optional) = self.fields();
        if input.is_null() && required.is_empty() {
            return Ok(WorkFields(Map::new()));
        }
        let params = input
            .as_object()
            .ok_or_else(|| WorkFailure::new(Reason::Invalid))?;
        if let Some(field) = required.iter().find(|field| !params.contains_key(**field)) {
            return Err(invalid(field));
        }
        for (name, value) in params {
            if !(required.contains(&name.as_str()) || optional.contains(&name.as_str())) {
                return Err(invalid(name));
            }
            if !schema_accepts(&self.intake_property(name), value) {
                return Err(invalid(name));
            }
        }
        Ok(WorkFields(params.clone()))
    }
}

fn string_array_schema() -> Value {
    json!({"type":"array","items":{"type":"string"}})
}

fn links_schema() -> Value {
    json!({
        "type":"array",
        "items":{
            "type":"object",
            "properties":{"rel":{"type":"string"},"id":{"type":"string"}},
            "required":["rel","id"],
            "additionalProperties":false,
        },
    })
}

fn alternatives_schema() -> Value {
    json!({
        "type":"array",
        "description":"Options the person can choose, one for each reviewed design. Every option must carry `review`, the id `work_item.integrate` returned when called for the goal; an option without a review cannot be chosen by the person, and two options cannot share a review. Do not add an option for saying no: the person has None of these.",
        "items":{
            "type":"object",
            "properties":{
                "id":{"type":"string"},
                "title":{"type":"string"},
                "note":{"type":"string"},
                "candidate":{"type":"string","description":"The reviewed candidate commit, filled by the app from the goal's review. Leave it out; the app sets it when `review` is given."},
                "review":{"type":"string","description":"The id `work_item.integrate` returned in `review` when it was called for the goal (not for a ticket). Call `work_item.integrate` for the goal first, then pass the id it returned. An option without a review cannot be chosen by the person."},
            },
            "required":["id","title","note"],
            "additionalProperties":false,
        },
        "minItems":1,
        "maxItems":16,
    })
}

fn requirement_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "constraint":{
                "type":"object",
                "description":"Use at most one of `volume_limit` or `envelope`, never both.",
                "properties":{
                    "volume_limit":{
                        "type":"object",
                        "properties":{"path":{"type":"string"},"max_mm3":{"type":"number"}},
                        "required":["path","max_mm3"],
                        "additionalProperties":false,
                    },
                    "envelope":{
                        "type":"object",
                        "properties":{
                            "path":{"type":"string"},
                            "max_mm":{
                                "type":"array",
                                "items":{"type":"number"},
                                "minItems":3,
                                "maxItems":3,
                            },
                        },
                        "required":["path","max_mm"],
                        "additionalProperties":false,
                    },
                },
                "additionalProperties":false,
            },
            "source":{
                "type":"object",
                "properties":{
                    "kind":{"type":"string","enum":["person","project_file"]},
                    "path":{"type":"string"},
                    "locator":{"type":"string"},
                    "quote":{"type":"string"},
                },
                "required":["kind"],
                "additionalProperties":false,
            },
        },
        "additionalProperties":false,
    })
}

fn decision_schema() -> Value {
    json!({
        "type":"object",
        "properties":{"alternatives":alternatives_schema()},
        "required":["alternatives"],
        "additionalProperties":false,
    })
}

fn inputs_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "paths":{
                "type":"array",
                "items":{
                    "type":"object",
                    "properties":{"path":{"type":"string"},"blob":{"type":"string"}},
                    "required":["path","blob"],
                    "additionalProperties":false,
                },
            },
            "requirements":{
                "type":"array",
                "items":{
                    "type":"object",
                    "properties":{"id":{"type":"string"},"blob":{"type":"string"}},
                    "required":["id","blob"],
                    "additionalProperties":false,
                },
            },
            "selection":{"description":"Any JSON value recorded as the check selection."},
            "method":{"type":"string"},
            "version":{"type":"string"},
            "units":{"type":"string"},
        },
        "additionalProperties":false,
    })
}

pub(crate) fn tool_catalog() -> impl Iterator<Item = Value> {
    Kind::ALL.iter().copied().map(|kind| {
        json!({"name":kind.command(), "description":kind.description(),
            "inputSchema":kind.schema(),
            "annotations":{"readOnlyHint":kind.effect() == ToolEffect::Read}})
    })
}

/// A small JSON Schema evaluator for the subset the tool catalog uses: types, enums, object
/// properties/required/additionalProperties and array items/minItems/maxItems. It keeps the
/// advertised schema and the window's intake check on the same rules without provider-specific
/// combinators.
fn schema_accepts(schema: &Value, value: &Value) -> bool {
    let Some(object) = schema.as_object() else {
        return schema.as_bool().unwrap_or(true);
    };
    let matches_type = |name: &str| match name {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    };
    match object.get("type") {
        Some(Value::String(name)) if !matches_type(name) => return false,
        Some(Value::Array(names)) if !names.iter().filter_map(Value::as_str).any(matches_type) => {
            return false;
        }
        Some(Value::String(_)) | Some(Value::Array(_)) | None => {}
        Some(_) => return false,
    }
    if let Some(choices) = object.get("enum").and_then(Value::as_array)
        && !choices.contains(value)
    {
        return false;
    }
    if let Some(fields) = value.as_object() {
        if let Some(required) = object.get("required").and_then(Value::as_array) {
            for field in required {
                let Some(field) = field.as_str() else { return false };
                if !fields.contains_key(field) {
                    return false;
                }
            }
        }
        let properties = object.get("properties").and_then(Value::as_object);
        if let Some(properties) = properties {
            for (name, subschema) in properties {
                if let Some(field) = fields.get(name)
                    && !schema_accepts(subschema, field)
                {
                    return false;
                }
            }
        }
        match object.get("additionalProperties") {
            Some(Value::Bool(false)) => {
                if fields
                    .keys()
                    .any(|name| properties.is_none_or(|properties| !properties.contains_key(name)))
                {
                    return false;
                }
            }
            Some(extra) if extra.is_object() => {
                for (name, field) in fields {
                    if properties.is_none_or(|properties| !properties.contains_key(name))
                        && !schema_accepts(extra, field)
                    {
                        return false;
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(schema) = object.get("items")
            && !items.iter().all(|item| schema_accepts(schema, item))
        {
            return false;
        }
        if let Some(minimum) = object.get("minItems").and_then(Value::as_u64)
            && (items.len() as u64) < minimum
        {
            return false;
        }
        if let Some(maximum) = object.get("maxItems").and_then(Value::as_u64)
            && (items.len() as u64) > maximum
        {
            return false;
        }
    }
    true
}

pub(crate) fn tool_label(command: &str) -> Option<&'static str> {
    Kind::from_command(command)
        .filter(|kind| kind.command() == command)
        .map(Kind::label)
}

/// The packaged Assistant's own spelling of a Work Items tool: its names allow only
/// `^[a-z][a-z0-9_]{0,63}$`, so `work_item.list` loses its dot (`work_item_list`). `None` for
/// anything that is not exactly one of these commands.
pub(crate) fn agent_tool_name(command: &str) -> Option<String> {
    Kind::from_command(command)
        .filter(|kind| kind.command() == command)
        .map(|kind| kind.command().replace('.', "_"))
}

/// The exact command a mapped name names ([`agent_tool_name`]); any other name is none of these.
pub(crate) fn command_of_agent_tool(name: &str) -> Option<&'static str> {
    Kind::ALL.iter().copied().find(|kind| kind.command().replace('.', "_") == name).map(Kind::command)
}

/// [`tool_catalog`] under the names the packaged agent accepts ([`agent_tool_name`]).
pub(crate) fn agent_tool_catalog() -> impl Iterator<Item = Value> {
    tool_catalog().filter_map(|mut tool| {
        let name = agent_tool_name(tool["name"].as_str()?)?;
        tool["name"] = json!(name);
        Some(tool)
    })
}

/// The plain refusal for a Work Items action the window cannot take now: [`Reason::Unavailable`]
/// in the app's own language.
pub(crate) fn unavailable(app: &SolveApp) -> Value {
    WorkFailure::new(Reason::Unavailable).response(app)
}

/// The same refusal where no window is at hand (the bridge, before it captures or submits
/// anything), in the window's own language.
pub(crate) fn unavailable_in(locale: crate::i18n::Locale) -> Value {
    WorkFailure::new(Reason::Unavailable).response_in(locale)
}

pub(crate) fn approval_title(app: &SolveApp, command: &str) -> String {
    approval_title_in(crate::i18n::Locale::for_language(&app.preferences.language), command)
}

/// The same plain sentence where the window itself is not at hand (a tool progress card built
/// off the window's thread), in the language that window shows.
pub(crate) fn approval_title_in(locale: crate::i18n::Locale, command: &str) -> String {
    let key = Kind::from_command(command)
        .map(|kind| kind.command().trim_start_matches("work_item."))
        .unwrap_or_default();
    let id = format!("ui.window_work_approve_{key}");
    let title = locale.format(&id, &[]);
    // A tool with no question of its own (a read) still says in plain words what it is, never
    // its raw command or message id.
    if title == id { locale.format("ui.window_work_action_approval", &[]) } else { title }
}

#[cfg(feature = "test-support")]
pub fn test_tool_catalog() -> Vec<Value> {
    tool_catalog().collect()
}

#[cfg(feature = "test-support")]
pub fn test_tool_schema_accepts(command: &str, input: &Value) -> bool {
    Kind::from_command(command)
        .filter(|kind| kind.command() == command)
        .is_some_and(|kind| schema_accepts(&kind.schema(), input))
}

impl WorkAction {
    fn parse(command: &str, input: &Value) -> Result<Self, WorkFailure> {
        Kind::from_command(command)
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
            .parse(input)
    }

    fn writes(&self) -> bool {
        self.kind().effect() != ToolEffect::Read
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Unavailable,
    OwnedByAnotherConversation,
    Invalid,
    Changed,
    Busy,
    Incomplete,
    NoReview,
    NeedsDecision,
    PersonMustDecide,
    WaitForDecision,
    IntegrationRequired,
    GateBlocked,
    RequirementConfirmationRequired,
    Dirty,
    Unverified,
    CloseRequired,
}

#[derive(Debug)]
pub struct WorkFailure {
    pub reason: Reason,
    pub requests: Vec<String>,
    pub unintegrated_tickets: Vec<String>,
    /// A plainer sentence than the reason's own, where the window knows exactly what was wrong.
    /// The reason, and so the code and the settlement, stay as they are.
    pub words: Option<&'static str>,
    /// The parameter field the project or the schema refused, under `errorDetails.details.field`.
    pub field: Option<String>,
}

impl WorkFailure {
    fn new(reason: Reason) -> Self {
        Self {
            reason,
            requests: Vec::new(),
            unintegrated_tickets: Vec::new(),
            words: None,
            field: None,
        }
    }

    fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    /// A create whose own parameters the project cannot use. It is refused before the project
    /// is opened, so nothing was attempted: an invalid request, never an unverified result.
    fn create_refused(refusal: command::WindowCreateRefusal) -> Self {
        let (words, field) = match refusal {
            command::WindowCreateRefusal::ParentNotBoundGoal { field } => {
                (Some("ui.window_work_action_parent_not_goal"), field)
            }
            command::WindowCreateRefusal::Invalid { field } => (None, field),
        };
        Self { words, ..Self::new(Reason::Invalid) }.with_field(field)
    }

    /// Any other write whose own parameters the project cannot use. Like a create, it is
    /// refused from the parameters alone, before the project is opened and before a billing
    /// operation exists: an invalid request that was not performed.
    fn write_refused(refusal: command::WindowWriteRefusal) -> Self {
        let (words, field) = match refusal {
            command::WindowWriteRefusal::CheckInputsAndFiles { field } => {
                (Some("ui.window_work_action_check_inputs_or_files"), field)
            }
            command::WindowWriteRefusal::DecisionOptionWithoutReview { field } => {
                (Some("ui.window_work_action_decision_option_without_review"), field)
            }
            command::WindowWriteRefusal::DecisionOptionsShareReview { field } => {
                (Some("ui.window_work_action_decision_options_share_review"), field)
            }
            command::WindowWriteRefusal::Invalid { field } => (None, field),
        };
        Self { words, ..Self::new(Reason::Invalid) }.with_field(field)
    }

    fn response(self, app: &SolveApp) -> Value {
        self.response_in(crate::i18n::Locale::for_language(&app.preferences.language))
    }

    fn response_in(self, locale: crate::i18n::Locale) -> Value {
        let (code, message) = match self.reason {
            Reason::Unavailable => ("WORK_NOT_AVAILABLE", "ui.window_work_action_unavailable"),
            Reason::OwnedByAnotherConversation => (
                "WORK_CONVERSATION_ACTIVE",
                "ui.window_work_conversation_active",
            ),
            Reason::Invalid => ("INVALID_REQUEST", "ui.window_work_action_invalid"),
            Reason::Changed => ("WORK_CHANGED", "ui.window_work_action_changed"),
            Reason::Busy => ("WORK_BUSY", "ui.window_work_action_busy"),
            Reason::Incomplete => ("INCOMPLETE_PROJECT", "ui.window_work_action_incomplete"),
            Reason::NoReview => ("REVIEW_REQUIRED", "ui.window_work_action_review_required"),
            Reason::NeedsDecision => (
                "DECISION_REQUIRED",
                "ui.window_work_action_decision_required",
            ),
            Reason::PersonMustDecide => (
                "PERSON_MUST_DECIDE",
                "ui.window_work_action_person_must_decide",
            ),
            Reason::WaitForDecision => (
                "WAIT_FOR_DECISION",
                "ui.window_work_action_wait_for_decision",
            ),
            Reason::IntegrationRequired => (
                "INTEGRATION_REQUIRED",
                "ui.window_work_action_integrate_ticket",
            ),
            Reason::GateBlocked => ("GATE_BLOCKED", "ui.window_work_action_gate_blocked"),
            Reason::RequirementConfirmationRequired => (
                "REQUIREMENT_CONFIRMATION_REQUIRED",
                "ui.window_work_action_requirement_confirmation_required",
            ),
            Reason::Dirty => ("SAVE_OR_DISCARD", "ui.window_work_action_save_or_discard"),
            Reason::Unverified => ("RESULT_UNVERIFIED", "ui.window_work_action_unverified"),
            Reason::CloseRequired => ("CLOSE_REQUIRED", "ui.window_work_action_close_required"),
        };
        let mut message = locale.format(self.words.unwrap_or(message), &[]);
        if self.reason == Reason::WaitForDecision && !self.unintegrated_tickets.is_empty() {
            message.push(' ');
            message.push_str(&locale.format("ui.window_work_action_integrate_ticket", &[]));
        }
        let mut error_details = json!({"code":code,"message":message});
        if let Some(field) = self.field {
            error_details["details"] = json!({"field":field});
        }
        json!({"ok":false, "error":message, "errorDetails":error_details,
            "requests":self.requests, "unintegratedTickets":self.unintegrated_tickets})
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Review {
    item: String,
    id: String,
    target: String,
    expected: String,
}

/// One verified copy transition, shared between the window and the packaged backend: recorded
/// only when the Assistant's own contribution-copy open and its rebinding both succeeded.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(crate) struct CopyTransition {
    /// The conversation turn that opened its own copy.
    pub(crate) turn: u64,
    /// The binding after the copy was rebound (the contribution copy's own binding).
    pub(crate) binding: crate::work_items_session::Binding,
    /// The signed-in account epoch the turn was admitted under.
    pub(crate) account: u64,
    /// The destination copy's exact design identity (document id and revision at open).
    pub(crate) document: solidcraft_engine::DocumentStamp,
    /// The page activation before the copy switch, so the copy's own re-key is recognised.
    pub(crate) activation_before: u64,
    /// The admission the turn pinned before the copy switch.
    pub(crate) expected_before: u64,
    /// The backend adopted this destination document as the running turn's design.
    pub(crate) adopted: bool,
    /// The window re-pinned the turn's admission to the copy's ready window.
    pub(crate) repinned: bool,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) type CopySlot = std::sync::Arc<std::sync::Mutex<Option<CopyTransition>>>;

/// Clear a pending copy transition: a revocation, a failed open or another binding invalidates it.
pub(crate) fn invalidate_copy_transition(app: &mut SolveApp) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(mut slot) = app.work_items_session.dispatch.copy_transition.lock() {
        *slot = None;
    }
    #[cfg(target_arch = "wasm32")]
    let _ = app;
}

/// Record the Assistant's own copy transition after the open and the rebinding both succeeded.
/// It holds the original turn, binding, account epoch and destination document; only a window
/// whose admission is still the turn's can start one, so a revoked turn is never revived.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn record_copy_transition(app: &mut SolveApp, document: &solidcraft_engine::DocumentStamp, activation_before: u64) -> bool {
    let Some(turn) = crate::agent_chat::active_turn_id(app) else { return false };
    let Some(binding) = app.work_items_session.active_binding().cloned() else { return false };
    let expected = app.work_items_expected.load(std::sync::atomic::Ordering::Acquire);
    let ready = crate::tickets::readiness_generation(app);
    if expected == 0 || ready != expected {
        return false;
    }
    let transition = CopyTransition {
        turn,
        binding,
        account: crate::tickets::work_items_account_epoch(app).value(),
        document: document.clone(),
        activation_before,
        expected_before: expected,
        adopted: false,
        repinned: false,
    };
    match app.work_items_session.dispatch.copy_transition.lock() {
        Ok(mut slot) => {
            *slot = Some(transition);
            true
        }
        Err(_) => false,
    }
}

/// Apply a pending copy transition each frame: validate it against the live turn, binding,
/// account and destination document; re-pin the turn's admission once the copy's own window is
/// ready; consume it when both the backend adopted the copy and the admission was re-pinned.
/// Anything else clears it, so the turn ends as it did before a copy transition existed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn apply_copy_transition(app: &mut SolveApp) {
    let current = match app.work_items_session.dispatch.copy_transition.lock() {
        Ok(slot) => slot.clone(),
        Err(_) => return,
    };
    let Some(t) = current else { return };
    let running = crate::agent_chat::turn_active(app, t.turn);
    let same = app.work_items_session.active_binding() == Some(&t.binding)
        && crate::tickets::work_items_account_epoch(app).value() == t.account
        && app.session.document_stamp().document_id == t.document.document_id
        && crate::tickets::panel_signed_in(app);
    // The original turn ended without adopting the copy: this transition legitimately
    // needs a continuation, in the same live window and account.
    let continuation = !running && !t.adopted && same;
    if !running || !same {
        invalidate_copy_transition(app);
        if continuation {
            crate::agent_chat::queue_goal_continuation(app);
        }
        return;
    }
    let ready = crate::tickets::readiness_generation(app);
    let activation = crate::tickets::page_activation(app);
    let mut next = t.clone();
    if !next.repinned
        && ready != 0
        && (ready != next.expected_before || activation != next.activation_before)
    {
        app.work_items_expected.store(ready, std::sync::atomic::Ordering::Release);
        app.work_items_expected_account.store(crate::tickets::account_pin(app), std::sync::atomic::Ordering::Release);
        next.repinned = true;
    }
    if let Ok(mut slot) = app.work_items_session.dispatch.copy_transition.lock() {
        if slot.as_ref().is_some_and(|held| held.turn == t.turn && held.document.document_id == t.document.document_id) {
            *slot = if next.adopted && next.repinned { None } else { Some(next) };
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    /// The Assistant's own verified contribution-copy transition, shared with the packaged
    /// backend: the running turn follows only the exact destination document recorded here, and
    /// any revocation, failed open or different document invalidates it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) copy_transition: CopySlot,
    #[cfg(feature = "test-support")]
    pub(super) last_spawns: usize,
    #[cfg(feature = "test-support")]
    ready: bool,
    worker: Option<Worker>,
    review: Option<(WorkLease, Review)>,
    integration: Option<(WorkLease, String)>,
}

struct Worker {
    lease: WorkLease,
    checkout: crate::tickets::WorkItemsRootKey,
    copy: crate::tickets::WorkItemsRootKey,
    account: crate::tickets::AccountEpoch,
    document: solidcraft_engine::DocumentStamp,
    turn: Option<Arc<AtomicBool>>,
    writes: bool,
    kind: Kind,
    delivery: Option<crate::tickets::WindowDeliveryNotice>,
    contribution_origin: Option<(crate::tickets::WorkItemsRootKey, String)>,
    result: mpsc::Receiver<Result<Outcome, WorkFailure>>,
    reply: Option<control::WindowWorkCompletion>,
    #[cfg(feature = "test-support")]
    spawns: Arc<std::sync::atomic::AtomicUsize>,
}

enum Outcome {
    Command(Value),
    Reviewed(Value, Review),
    Integration(Value, String),
    Contribution(ContributionStarted, Option<Session>),
    Delivered(Delivery),
}

#[cfg(feature = "test-support")]
static AFTER_WINDOW_WRITE: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> =
    std::sync::Mutex::new(None);

/// Host tests: hold the next window-work worker for one checkout before its first durable write.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
static PAUSE_NEXT_WORKER: std::sync::Mutex<
    std::collections::BTreeMap<std::path::PathBuf, (mpsc::Sender<()>, mpsc::Receiver<()>)>,
> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Host tests: arm a pause for the next worker on `root`; `reached` fires once it is held.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_pause_next_worker(root: &std::path::Path, reached: mpsc::Sender<()>, release: mpsc::Receiver<()>) {
    let key = root.to_path_buf();
    assert!(
        PAUSE_NEXT_WORKER.lock().unwrap().insert(key, (reached, release)).is_none(),
        "a worker pause is already armed for this checkout",
    );
}

/// Host tests: drop a pause that no worker reached, so later fixtures are not held.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_disarm_worker_pause(root: &std::path::Path) {
    PAUSE_NEXT_WORKER.lock().unwrap().remove(root);
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
fn pause_worker(root: &std::path::Path) {
    let gate = PAUSE_NEXT_WORKER.lock().unwrap().remove(root);
    if let Some((reached, release)) = gate {
        let _ = reached.send(());
        let _ = release.recv();
    }
}

/// Host tests: run once on the worker thread after its write returns and before it reports the
/// result, so a test can change the account across that gap.
#[cfg(feature = "test-support")]
pub(crate) fn test_after_window_write(callback: impl FnOnce() + Send + 'static) {
    assert!(AFTER_WINDOW_WRITE.lock().unwrap().replace(Box::new(callback)).is_none());
}

#[cfg(feature = "test-support")]
fn after_window_write() {
    let hook = AFTER_WINDOW_WRITE.lock().unwrap().take();
    if let Some(hook) = hook {
        hook();
    }
}

/// The live readiness the admission reads: a real, usable human panel for this window.
pub(crate) fn live_ready(app: &SolveApp) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::tickets::work_items_ready(app)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        false
    }
}

pub(crate) fn ready(app: &SolveApp) -> bool {
    #[cfg(feature = "test-support")]
    {
        // Fixtures may stage a ready window explicitly; production always reads the live state.
        app.work_items_session.dispatch.ready || live_ready(app)
    }
    #[cfg(not(feature = "test-support"))]
    {
        live_ready(app)
    }
}

#[cfg(feature = "test-support")]
pub fn test_ready(app: &mut SolveApp) {
    app.work_items_session.dispatch.ready = true;
    #[cfg(not(target_arch = "wasm32"))]
    app.work_items_ready.store(1, std::sync::atomic::Ordering::Release);
}

/// Whether the admitted checkout is the bound goal's own copy (its task branch, a child's
/// branch, or a contribution from one), never the destination or an unrelated branch.
pub(crate) fn lease_is_goal_copy(lease: &WorkLease) -> bool {
    checkout_is_goal_copy(lease.copy(), lease.branch(), lease.goal())
}

/// Whether a live checkout (`root` and checked-out `branch`) is the goal's own copy: its task
/// branch, a child's branch, or a contribution from one, never the destination or an unrelated
/// branch. A detached or unreadable checkout is never the goal's copy.
pub(crate) fn checkout_is_goal_copy(root: &std::path::Path, branch: Option<&str>, goal: &str) -> bool {
    let Some(branch) = branch else { return false };
    // The bound goal's own task branch is always its copy.
    if branch == format!("task/{goal}") {
        return true;
    }
    let reference = format!("refs/heads/{branch}");
    let Ok(git) = work_items::Git::open_bounded(
        root,
        Instant::now() + Duration::from_secs(60),
        2048,
    ) else {
        return false;
    };
    let Ok(Some(tip)) = git.ref_target(&reference) else { return false };
    work_items::goal_copy(&git, &reference, &tip)
        .is_ok_and(|copy| copy.as_deref() == Some(goal))
}

/// Whether the panel can offer the assistant for a bound conversation, without consulting the
/// inbox snapshot the panel itself produces.
pub(crate) fn panel_available(app: &SolveApp) -> bool {
    #[cfg(feature = "test-support")]
    if app.work_items_session.dispatch.ready {
        return true;
    }
    crate::tickets::panel_signed_in(app) && app.work_items_session.session_active()
}

/// Whether a pinned admission id is still the live one (fixtures may stage a ready window).
pub(crate) fn admission_current(app: &SolveApp, id: u64) -> bool {
    fixture_ready(app) || (id != 0 && current_readiness(app) == id)
}

pub(crate) fn recognized(command: &str) -> Option<bool> {
    Kind::from_command(command).map(|kind| kind.effect() != ToolEffect::Read)
}

/// The live admission id, or 0 off the native window.
fn current_readiness(app: &SolveApp) -> u64 {
    #[cfg(feature = "test-support")]
    if app.work_items_session.dispatch.ready {
        // A fixture models an already usable window without a painted page.
        return 1;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::tickets::readiness_generation(app)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        0
    }
}

pub(crate) fn fixture_ready(app: &SolveApp) -> bool {
    #[cfg(feature = "test-support")]
    {
        app.work_items_session.dispatch.ready
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = app;
        false
    }
}

/// Capture the lease before an approval can outlive the context that displayed it.
pub(crate) struct Pending {
    action: WorkAction,
    lease: WorkLease,
    document: solidcraft_engine::DocumentStamp,
    /// The admission id this request was captured under; a change revokes the approval.
    readiness: u64,
    pin: SelectionPin,
    phase_destination: Option<String>,
    origin: Option<(crate::tickets::WorkItemsRootKey, String)>,
}

impl Pending {
    pub(crate) fn confirmed_checkouts(&self) -> Option<[crate::tickets::WorkItemsRootKey; 2]> {
        self.action.writes().then(|| lease_checkouts(&self.lease))
    }

    fn check(&self, app: &mut SolveApp, resuming: bool) -> Result<(), WorkFailure> {
        // The live readiness is recomputed here, not taken from the id the last frame cached: a
        // person's inbox response can clear `loaded` after this call was captured and before it
        // is approved. The approval must then refuse in plain words, without starting a billing
        // intent for a window that can no longer take the call.
        #[cfg(not(target_arch = "wasm32"))]
        crate::tickets::refresh_readiness(app);
        check_conversation(app)?;
        if app.quit_requested || (!resuming && app.docs.quitting.is_some()) {
            return Err(WorkFailure::new(Reason::Busy));
        }
        if self.document != app.session.document_stamp()
            || self.pin != selection_pin(app, &self.lease, self.action.kind())
        {
            return Err(WorkFailure::new(Reason::Changed));
        }
        if self.readiness == 0 || current_readiness(app) != self.readiness {
            return Err(WorkFailure::new(Reason::Unavailable));
        }
        check_save_lease(app, &self.lease).map_err(|_| WorkFailure::new(Reason::Changed))
    }

    pub(crate) fn cancellation_at(
        &self,
        design: Option<&str>,
    ) -> Option<(crate::tickets::WorkItemsRootKey, String, String)> {
        let (checkout, origin) = self.origin.as_ref()?;
        (Some(origin.as_str()) == design).then(|| {
            (
                checkout.clone(),
                origin.clone(),
                self.lease.actor().account.clone(),
            )
        })
    }
}

#[derive(PartialEq, Eq)]
enum SelectionPin {
    None,
    Review(Option<Review>),
    Integration(Option<String>),
}

fn selection_pin(app: &SolveApp, lease: &WorkLease, kind: Kind) -> SelectionPin {
    let state = &app.work_items_session.dispatch;
    match kind {
        Kind::CloseGoal | Kind::DeliverGoal | Kind::IntegratePublish => SelectionPin::Review(
            state
                .review
                .as_ref()
                .filter(|(owner, _)| owner == lease)
                .map(|(_, review)| review.clone()),
        ),
        Kind::IntegrateCancel => SelectionPin::Integration(
            state
                .integration
                .as_ref()
                .filter(|(owner, _)| owner == lease)
                .map(|(_, id)| id.clone()),
        ),
        _ => SelectionPin::None,
    }
}

fn check_conversation(app: &SolveApp) -> Result<(), WorkFailure> {
    if app
        .work_items_session
        .owner
        .as_ref()
        .is_some_and(|owner| !Arc::ptr_eq(owner, &app.agent_chat.conversation))
    {
        return Err(WorkFailure::new(Reason::OwnedByAnotherConversation));
    }
    Ok(())
}

pub(crate) fn capture(
    app: &mut SolveApp,
    params: &Value,
    admission: Option<u64>,
    document: Option<solidcraft_engine::DocumentStamp>,
) -> Result<Pending, WorkFailure> {
    check_conversation(app)?;
    // The Work Items route belongs to the Assistant this package ships; another chat (a Mastra
    // connection, an agent found on the computer) never gets its lease. With no chat at all the
    // app's own control path is the caller, as tests and the page's own steps use it.
    if !crate::agent_chat::work_items_lane_allowed(app) {
        return Err(WorkFailure::new(Reason::Unavailable));
    }
    let binding = app
        .work_items_session
        .active
        .clone()
        .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?;
    // Every call here is the Assistant's: its lease names the agent label pinned on the binding
    // at binding time, acting for the signed-in account, never the person.
    let lease = super::admit(app, &binding).map_err(|_| WorkFailure::new(Reason::Changed))?;
    let action = WorkAction::parse(
        control::execute_command(params).unwrap_or_default(),
        params.get("params").unwrap_or(&Value::Null),
    )?;
    let kind = action.kind();
    // The project decides what a create's parameters may say (a `parent` link may name only the
    // bound goal). Ask it here, from the parameters alone: a create it cannot use becomes an
    // invalid request at capture, so `submit` answers it before a billing operation is opened
    // and before any writer starts, instead of it failing inside the worker where a failure
    // has to be read as a write that may have happened. Where the chat asks before a write, the
    // person is still shown the approval card first: the captured refusal travels with the held
    // request and is the answer once they approve.
    if kind == Kind::Create
        && let Some(refusal) = command::window_create_refusal(
            &work_host(&lease),
            params.get("params").unwrap_or(&Value::Null),
            lease.goal(),
        )
    {
        return Err(WorkFailure::create_refused(refusal));
    }
    // The same for the other writes whose parameters the project checks before it opens
    // anything (a reported check, a new decision): their shape is decided here, by the
    // project's own check, so a call it rejects never reaches the worker.
    if kind != Kind::Create
        && action.writes()
        && let Some(refusal) = command::window_write_refusal(
            &work_host(&lease),
            kind.command(),
            params.get("params").unwrap_or(&Value::Null),
        )
    {
        return Err(WorkFailure::write_refused(refusal));
    }
    let phase_destination = if kind == Kind::Create && params["params"]["kind"] == "goal" {
        Some(WorkItems::phase_destination(lease.project(), lease.goal()).map_err(read_failure)?)
    } else {
        None
    };
    Ok(Pending {
        origin: app
            .session
            .path
            .clone()
            .map(|design| (crate::tickets::WorkItemsRootKey::new(lease.copy()), design)),
        phase_destination,
        pin: selection_pin(app, &lease, kind),
        action,
        lease,
        // The packaged Assistant's call is pinned to the design it was made on, so the pump
        // cannot take it on another revision; the host bridge lane pins at capture.
        document: document.unwrap_or_else(|| app.session.document_stamp()),
        readiness: admission.unwrap_or(0),
    })
}

pub(crate) fn submit(app: &mut SolveApp, mut req: ControlRequest) {
    if !req.bridge_admitted()
        && let Some(Ok(pending)) = &req.window_work
        && let Some((checkout, design)) = &pending.origin
        && app.session.path.as_deref() != Some(design.as_str())
    {
        crate::tickets::record_design_notice(
            app,
            checkout.clone(),
            design.clone(),
            pending.lease.actor().account.clone(),
            crate::tickets::DesignNotice::UnapprovedRequest,
        );
    }
    if let Err(error) = execution_guard::admit(app, &mut req) {
        refuse_guard(app, &mut req, error);
        return;
    }
    if let Some(Ok(pending)) = req.window_work.as_ref() {
        if let Err(error) = pending.check(app, req.bridge_admitted()) {
            req.window_work = Some(Err(error));
        } else if pending.action.kind() != Kind::Save && control::window_work_needs_bridge(&req) {
            // The bridge returns this same request. Its parsed action and pins stay together.
            control::queue_bridge_admission(app, req);
            return;
        }
    }
    let Some(pending) = req.window_work.take() else {
        return;
    };
    let Pending {
        action,
        lease,
        phase_destination,
        readiness,
        ..
    } = match pending {
        Ok(pending) => pending,
        Err(error) => {
            control::release_unstarted(app, &mut req);
            let _ = req.reply.send(error.response(app));
            return;
        }
    };
    if action.kind() == Kind::Save {
        req.params = json!({"command":"file.save","params":{}});
        control::start_work_save_admitted(app, req, lease, readiness);
        return;
    }
    // The worker runs within the folders the request names (`allow_paths`), as the control
    // channel runs a request; this route does not pass through that dispatcher.
    let scope = match control::request_scope(app, &req.params) {
        Ok(scope) => scope,
        Err(_) => {
            control::release_unstarted(app, &mut req);
            let _ = req.reply.send(WorkFailure::new(Reason::Invalid).response(app));
            return;
        }
    };
    let turn = req.chat_turn.clone();
    let Some(reply) = control::admit_window_work(app, req) else {
        return;
    };
    match start_with_effect(app, lease, action, phase_destination, readiness, turn.clone(), reply.started_flag(), scope) {
        Ok(()) => {
            let worker = app
                .work_items_session
                .dispatch
                .worker
                .as_mut()
                .expect("project worker just started");
            worker.turn = turn;
            worker.reply = Some(reply);
        }
        Err(error) => reply.finish(app, error.response(app), false, None),
    }
}

pub(crate) fn refuse_guard(
    app: &mut SolveApp,
    req: &mut ControlRequest,
    error: execution_guard::GuardRefusal,
) {
    control::release_unstarted_with(app, req, error.release_code());
    if matches!(error, execution_guard::GuardRefusal::SignInRequired { .. }) {
        crate::agent_chat::record_sign_in_notice(app);
    }
    let _ = req.reply.send(execution_guard::refusal_json(&error));
}

fn start_with_effect(
    app: &mut SolveApp,
    lease: WorkLease,
    action: WorkAction,
    phase_destination: Option<String>,
    readiness: u64,
    turn: Option<Arc<AtomicBool>>,
    started: Arc<AtomicBool>,
    scope: Option<solidcraft_engine::io::vfs::PathScope>,
) -> Result<(), WorkFailure> {
    let fixture_ready = fixture_ready(app);
    if !ready(app) || (readiness == 0 && !fixture_ready)
        || (!fixture_ready && current_readiness(app) != readiness)
    {
        return Err(WorkFailure::new(Reason::Unavailable));
    }
    check_save_lease(app, &lease).map_err(|_| WorkFailure::new(Reason::Changed))?;
    if !lease.actor().is_agent() {
        return Err(WorkFailure::new(Reason::Unavailable));
    }
    if app.work_items_session.dispatch.worker.is_some()
        || (action.writes() && crate::tickets::window_work_wait(app))
    {
        return Err(WorkFailure::new(Reason::Busy));
    }
    let review = app
        .work_items_session
        .dispatch
        .review
        .as_ref()
        .filter(|(owner, _)| owner == &lease)
        .map(|(_, review)| review.clone());
    let integration = app
        .work_items_session
        .dispatch
        .integration
        .as_ref()
        .filter(|(owner, _)| owner == &lease)
        .map(|(_, integration)| integration.clone());
    let delivery = if action.kind() == Kind::DeliverGoal {
        let review = review
            .as_ref()
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))?;
        if let Some(error) =
            crate::tickets::session_update_blocker_error(app, lease.project(), &review.target)
        {
            use work_items::RefusalReason;
            let reason = match error.refusal() {
                Some(RefusalReason::SaveOrDiscardChanges | RefusalReason::FinishEditing) => {
                    Reason::Dirty
                }
                Some(RefusalReason::WaitForSave) => Reason::Busy,
                _ => Reason::Incomplete,
            };
            return Err(WorkFailure::new(reason));
        }
        Some(crate::tickets::WindowDeliveryNotice::new(
            app,
            lease.goal(),
            &review.target,
            lease.actor().label(),
        ))
    } else {
        None
    };
    let writer = if action.writes() {
        Some(
            app.account
                .record_writer()
                .ok_or_else(|| WorkFailure::new(Reason::Changed))?,
        )
    } else {
        None
    };
    let owner = lease.clone();
    let [checkout, copy] = lease_checkouts(&lease);
    if !checkout.verifies_opened(lease.project()) || !copy.verifies_opened(lease.copy()) {
        return Err(WorkFailure::new(Reason::Incomplete));
    }
    let worker_checkout = checkout.clone();
    let worker_copy = copy.clone();
    let account = crate::tickets::work_items_account_epoch(app);
    let document = app.session.document_stamp();
    let (send, result) = mpsc::channel();
    #[cfg(feature = "test-support")]
    let spawns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    #[cfg(feature = "test-support")]
    let measured = spawns.clone();
    let (writes, kind) = (action.writes(), action.kind());
    let live_readiness = {
        #[cfg(not(target_arch = "wasm32"))]
        { app.work_items_ready.clone() }
        #[cfg(target_arch = "wasm32")]
        { Arc::new(std::sync::atomic::AtomicU64::new(0)) }
    };
    let contribution_origin = if kind == Kind::StartContribution {
        app.session
            .path
            .clone()
            .map(|design| (copy.clone(), design))
    } else {
        None
    };
    // The worker runs within the folders of the request that started it (`scope`, from its
    // `allow_paths`), as the request itself would.
    std::thread::Builder::new()
        .name("window-work".into())
        .spawn(move || {
            #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
            pause_worker(&owner.project());
            let answer = solidcraft_engine::io::vfs::scoped(scope, || execute(
                owner,
                action,
                phase_destination,
                review,
                integration,
                writer,
                worker_checkout,
                worker_copy,
                live_readiness,
                readiness,
                turn,
                started,
            ));
            #[cfg(feature = "test-support")]
            measured.store(work_items::git::test_spawn_count(), Ordering::Relaxed);
            #[cfg(feature = "test-support")]
            after_window_write();
            let _ = send.send(answer);
        })
        .map_err(|_| WorkFailure::new(Reason::Unavailable))?;
    let state = &mut app.work_items_session.dispatch;
    if kind == Kind::Integrate {
        state.review = None;
    }
    state.worker = Some(Worker {
        lease,
        checkout,
        copy,
        account,
        document,
        turn: None,
        writes,
        kind,
        delivery,
        contribution_origin,
        result,
        reply: None,
        #[cfg(feature = "test-support")]
        spawns,
    });
    Ok(())
}

pub(crate) fn writing_checkout(app: &SolveApp) -> Option<&crate::tickets::WorkItemsRootKey> {
    let worker = app.work_items_session.dispatch.worker.as_ref()?;
    worker.writes.then_some(&worker.checkout)
}

pub(crate) fn confirmed_checkouts(
    app: &SolveApp,
) -> impl Iterator<Item = &crate::tickets::WorkItemsRootKey> {
    app.work_items_session
        .dispatch
        .worker
        .iter()
        .filter(|worker| worker.writes)
        .flat_map(|worker| [&worker.checkout, &worker.copy])
}

pub(crate) fn lease_checkouts(lease: &WorkLease) -> [crate::tickets::WorkItemsRootKey; 2] {
    [
        crate::tickets::WorkItemsRootKey::new(lease.project()),
        crate::tickets::WorkItemsRootKey::new(lease.copy()),
    ]
}

/// The project host every command of this lease runs under: its actor, with Work Items on.
fn work_host(lease: &WorkLease) -> Host {
    Host {
        enabled: true,
        account: Some(Person {
            account: lease.actor().account.clone(),
            name: String::new(),
        }),
        agent: lease.actor().agent.clone(),
        limit: Default::default(),
    }
}

fn read_failure<T>(_: T) -> WorkFailure {
    WorkFailure::new(Reason::Incomplete)
}

fn gate_failure(report: work_items::gate::GateReport) -> WorkFailure {
    use work_items::gate::RequirementVerdict;
    let reason = if !report.current {
        Reason::Changed
    } else if !report.unreadable_items.is_empty()
        || report
            .requirements
            .iter()
            .any(|(_, verdict, _)| matches!(verdict, RequirementVerdict::Malformed(_)))
    {
        Reason::Incomplete
    } else if !report.open_decisions.is_empty() {
        Reason::WaitForDecision
    } else if !report.unintegrated_tickets.is_empty() {
        Reason::IntegrationRequired
    } else if report.requirements.iter().any(|(_, verdict, _)| {
        matches!(
            verdict,
            RequirementVerdict::Miss | RequirementVerdict::Uncovered(_)
        )
    }) {
        Reason::NeedsDecision
    } else if report.satisfied && report.confirmed_requirements == 0 {
        Reason::RequirementConfirmationRequired
    } else {
        Reason::GateBlocked
    };
    WorkFailure {
        reason,
        requests: report.open_decisions,
        unintegrated_tickets: report.unintegrated_tickets,
        words: None,
        field: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn execute(
    lease: WorkLease,
    action: WorkAction,
    phase_destination: Option<String>,
    review: Option<Review>,
    integration: Option<String>,
    writer: Option<crate::account::RecordWriter>,
    checkout: crate::tickets::WorkItemsRootKey,
    copy: crate::tickets::WorkItemsRootKey,
    live_readiness: Arc<std::sync::atomic::AtomicU64>,
    expected_readiness: u64,
    turn: Option<Arc<AtomicBool>>,
    started: Arc<AtomicBool>,
) -> Result<Outcome, WorkFailure> {
    let root = lease.project();
    if intcad_project::project::Project::locate(root).as_deref() != Some(root) {
        return Err(WorkFailure::new(Reason::Changed));
    }
    let goal = lease.goal();
    let writes = action.writes();
    // The writer predicate the project's shared record boundary rechecks. It owns its copies so
    // it can travel with the command; `check_writer` also records that this worker started a
    // write.
    let readiness_ok = {
        let live_readiness = live_readiness.clone();
        let turn = turn.clone();
        move || {
            expected_readiness != 0
                && live_readiness.load(Ordering::Acquire) == expected_readiness
                && turn.as_ref().is_none_or(|turn| turn.load(Ordering::Relaxed))
        }
    };
    let admission: work_items::action::WriteAdmission = {
        let checkout = checkout.clone();
        let copy = copy.clone();
        let lease = lease.clone();
        let writer = writer.clone();
        let readiness_ok = readiness_ok.clone();
        std::sync::Arc::new(move || {
            readiness_ok()
                && checkout.verifies_opened(lease.project())
                && copy.verifies_opened(lease.copy())
                && lease
                    .branch()
                    .is_some_and(|branch| super::save_branch_matches(lease.copy(), branch))
                && writer.as_ref().is_none_or(|writer| writer.may_start())
        })
    };
    // The marker sits on the admission boundary itself: every durable step that passes the
    // admission has started, so a later Git error reads Recorded/Uncertain, never "no effect".
    let admitted: work_items::action::WriteAdmission = {
        let admission = admission.clone();
        let started = started.clone();
        std::sync::Arc::new(move || {
            let ok = admission();
            if ok && writes {
                started.store(true, Ordering::Release);
            }
            ok
        })
    };
    let check_writer = || {
        if !readiness_ok() {
            Err(WorkFailure::new(Reason::Unavailable))
        } else if !admitted() {
            Err(WorkFailure::new(Reason::Changed))
        } else {
            Ok(())
        }
    };
    let kind = action.kind();
    if matches!(kind, Kind::CloseGoal | Kind::DeliverGoal) {
        let review = review
            .as_ref()
            .filter(|review| review.item == goal)
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))?;
        let authorized = || check_writer().is_ok();
        let git_failure = || {
            WorkFailure::new(if started.load(Ordering::Acquire) {
                Reason::Unverified
            } else {
                Reason::Incomplete
            })
        };
        if kind == Kind::CloseGoal {
            use work_items::{StoreError, WorkItemsError};
            // The closure opens its own Git; running it inside this scope makes that handle
            // carry the token, so the shared commit rechecks the admission before commit and ref.
            return work_items::action::with_write_admission(&admitted, || {
                work_items::close_goal_checked(
                    root,
                    lease.actor(),
                    goal,
                    &review.id,
                    authorized,
                )
            })
            .map(|_| Outcome::Command(json!({})))
            .map_err(|error| match error {
                WorkItemsError::GateBlocked(report, _) => gate_failure(*report),
                WorkItemsError::WriterRevoked | WorkItemsError::Store(StoreError::Refused(_)) => {
                    WorkFailure::new(Reason::Changed)
                }
                WorkItemsError::Git(_) => git_failure(),
                _ => WorkFailure::new(Reason::Unverified),
            });
        }
        use work_items::{DeliveryError, ReconciledDelivery};
        let proposal: Arc<std::sync::Mutex<Option<work_items::DeliveryAttempt>>> =
            Arc::new(std::sync::Mutex::new(None));
        let recorded = {
            let proposal = proposal.clone();
            move |attempt: work_items::DeliveryAttempt| {
                if let Ok(mut slot) = proposal.lock() {
                    *slot = Some(attempt);
                }
            }
        };
        let result = work_items::action::with_write_admission(&admitted, || {
            work_items::deliver::deliver_goal_checked_with(
                root,
                lease.actor(),
                goal,
                &review.id,
                &review.expected,
                recorded,
            )
        });
        let attempt = proposal.lock().ok().and_then(|mut slot| slot.take());
        return match result {
            Ok(delivery) => Ok(Outcome::Delivered(delivery)),
            Err(error) => {
                // Once the publication began, the exact read-back decides: recorded, no effect,
                // or uncertain. It never turns a started publication into "no effect" by guess.
                if let Some(attempt) = attempt {
                    return match work_items::deliver::reconcile_delivery(root, goal, &attempt) {
                        ReconciledDelivery::Recorded(delivery) => Ok(Outcome::Delivered(delivery)),
                        ReconciledDelivery::NoEffect => Err(WorkFailure::new(Reason::Changed)),
                        ReconciledDelivery::Uncertain => Err(WorkFailure::new(Reason::Unverified)),
                    };
                }
                Err(match error {
                    DeliveryError::GateBlocked(report, _) => gate_failure(*report),
                    // INT-1679: the Assistant must close the goal for this reviewed version
                    // before it delivers; "the goal changed" would only make it review again.
                    DeliveryError::Invalid(message)
                        if message == work_items::deliver::CLOSE_BEFORE_DELIVERY =>
                    {
                        WorkFailure::new(Reason::CloseRequired)
                    }
                    DeliveryError::WriterRevoked
                    | DeliveryError::Stale { .. }
                    | DeliveryError::Invalid(_)
                    | DeliveryError::TargetOpenElsewhere { .. } => WorkFailure::new(Reason::Changed),
                    DeliveryError::Git(_) => git_failure(),
                    _ => WorkFailure::new(Reason::Unverified),
                })
            }
        };
    }
    command::require_local_record_objects(root).map_err(read_failure)?;
    let git = Git::open_bounded(root, Instant::now() + Duration::from_secs(60), 2048)
        .map_err(read_failure)?;
    let store = WorkItems::open_evidence_read(root).map_err(read_failure)?;
    let load_item = |id: &str| -> Result<Item, WorkFailure> {
        work_items::format::safe_id(id).map_err(|_| WorkFailure::new(Reason::Invalid))?;
        store
            .load_at(id, &WorkItems::task_ref_for(id))
            .map_err(read_failure)
    };
    let goal_item = load_item(goal)?;
    if goal_item.kind != "goal" {
        return Err(WorkFailure::new(Reason::Changed));
    }
    let goal_destination = || {
        work_items::kinds::goal(&work_items::format::item_bytes(&goal_item).map_err(read_failure)?)
            .map_err(read_failure)?
            .delivery_target
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))
    };
    let scoped_item = |id: &str| -> Result<Item, WorkFailure> {
        let item = load_item(id)?;
        if id == goal
            || item
                .links
                .iter()
                .any(|link| link.rel == "parent" && link.id == goal)
        {
            Ok(item)
        } else {
            Err(WorkFailure::new(Reason::Invalid))
        }
    };
    let host = work_host(&lease);
    let mut session = Session::default();
    session.path = Some(
        root.to_str()
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
            .to_owned(),
    );
    let command = kind.command();
    let mut params = action.into_fields();
    if kind == Kind::Inspect {
        let id = params["id"]
            .as_str()
            .ok_or_else(|| WorkFailure::new(Reason::Invalid))?;
        let found = store.load(id).map_err(read_failure)?;
        // Pin the definition to the version read and refuse a typed member that does not parse:
        // a partial item would state a version whose kind cannot be interpreted.
        let item = found
            .item
            .ok_or_else(|| WorkFailure::new(Reason::Incomplete))?;
        let bytes = git
            .blob(&found.tip, &work_items::Item::path(id))
            .map_err(read_failure)?
            .ok_or_else(|| WorkFailure::new(Reason::Incomplete))?;
        if command::typed_view(&item, &bytes).1.is_some() {
            return Err(WorkFailure::new(Reason::Incomplete));
        }
        return Ok(Outcome::Command(
            json!({"item": item, "version": found.tip}),
        ));
    }
    if matches!(
        kind,
        Kind::Comment | Kind::Edit | Kind::Check | Kind::OpenDecision | Kind::OpenDecisions
    ) {
        use work_items::gate;
        let refs = git.refs(&["refs/heads/task"]).map_err(read_failure)?;
        let (tasks, limited) = gate::inbox_tasks(&git, &refs).map_err(read_failure)?;
        if limited {
            return Err(WorkFailure::new(Reason::Incomplete));
        }
        let (_, mut subjects) = gate::goal_scope(&tasks, &goal_item);
        if kind == Kind::OpenDecisions {
            // Answer from this inventory: the command would discover every task ref again.
            let mut decisions = Vec::new();
            for id in gate::open_decisions(&tasks, &subjects) {
                let task = tasks
                    .iter()
                    .find(|task| task.id == id)
                    .ok_or_else(|| WorkFailure::new(Reason::Incomplete))?;
                let item = task
                    .item
                    .as_ref()
                    .filter(|item| item.kind == "decision")
                    .ok_or_else(|| WorkFailure::new(Reason::Incomplete))?;
                // A decision whose typed members do not parse is not an open choice to show:
                // the former command path reported it as incomplete, never as a row.
                let bytes = task
                    .bytes
                    .as_deref()
                    .ok_or_else(|| WorkFailure::new(Reason::Incomplete))?;
                if work_items::kinds::decision(bytes).is_err() {
                    return Err(WorkFailure::new(Reason::Incomplete));
                }
                decisions.push(json!({ "item": item }));
            }
            return Ok(Outcome::Command(json!({ "decisions": decisions })));
        }
        subjects.extend(gate::open_decisions(&tasks, &subjects));
        let allowed = |value: &Value| value.as_str().is_some_and(|id| subjects.contains(id));
        let permitted = match kind {
            Kind::Check => allowed(&params["item"]),
            Kind::OpenDecision => params["resolves"]
                .as_array()
                .is_some_and(|items| !items.is_empty() && items.iter().all(allowed)),
            _ => allowed(&params["id"]),
        };
        if !permitted {
            return Err(WorkFailure::new(Reason::Invalid));
        }
    }
    let mut reviewed_item = None;
    let need_review = || {
        review
            .as_ref()
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))
    };
    match kind {
        Kind::Gate => {
            params.insert("goal".into(), json!(goal));
            if let Some(review) = review.as_ref().filter(|review| review.item == goal) {
                params.insert("review".into(), json!(review.id));
            }
        }
        Kind::History => {
            params.entry("item").or_insert_with(|| json!(goal));
            params.insert("ref".into(), json!(goal_destination()?));
        }
        Kind::LinkRequirement => {
            params.insert("goal".into(), json!(goal));
        }
        Kind::Check if params.contains_key("paths") => {
            let branch = lease
                .branch()
                .ok_or_else(|| WorkFailure::new(Reason::Changed))?;
            params.insert("revision".into(), json!(format!("refs/heads/{branch}")));
        }
        Kind::Create if params.get("kind").and_then(Value::as_str) == Some("goal") => {
            if phase_destination.as_deref() != Some(goal_destination()?.as_str()) {
                return Err(WorkFailure::new(Reason::Changed));
            }
        }
        Kind::Integrate | Kind::StartContribution => {
            let id = match params.get("item") {
                None => goal,
                Some(item) => item
                    .as_str()
                    .ok_or_else(|| WorkFailure::new(Reason::Invalid))?,
            };
            let item = scoped_item(id)?;
            if kind == Kind::StartContribution {
                let label = lease
                    .actor()
                    .agent
                    .as_deref()
                    .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?;
                // The goal's recorded design is what this copy opens. Plan against it, so a
                // manifest whose first design is missing does not reject a valid selection.
                let goal_design = work_items::kinds::goal(&work_items::format::item_bytes(&goal_item).map_err(read_failure)?)
                    .ok()
                    .and_then(|goal| goal.design_path);
                let plan = work_items::contribution::plan_contribution_with_design(
                    &git, id, label, None, goal_design.as_deref(),
                )
                .map_err(read_failure)?;
                check_writer()?;
                let started = work_items::action::with_write_admission(&admitted, || {
                    // Open the handle inside the scope so it carries the write token.
                    let scoped = work_items::Git::open_bounded(
                        root, Instant::now() + Duration::from_secs(60), 2048,
                    )
                    .map_err(work_items::contribution::ContributionError::Git)?;
                    work_items::contribution::start_contribution_checked_at(
                        &scoped,
                        lease.actor(),
                        &plan,
                        goal_design.as_deref(),
                        || check_writer().is_ok(),
                    )
                })
                .map_err(|error| {
                    WorkFailure::new(match error {
                        work_items::ContributionError::Refused {
                            reason: work_items::RefusalReason::CheckoutChanged,
                            ..
                        } => Reason::Changed,
                        _ => Reason::Unverified,
                    })
                })?;
                let session = contribution_session(&started);
                return Ok(Outcome::Contribution(started, session));
            }
            let task_ref = WorkItems::task_ref_for(id);
            let branch = lease.branch().map(|name| format!("refs/heads/{name}"));
            let contribution = branch
                .as_deref()
                .filter(|name| name.starts_with(&format!("refs/heads/work/{id}/")));
            let (source, target, review_item) = if let Some(branch) = contribution {
                let work = git.resolve(branch).map_err(read_failure)?;
                let task = git.resolve(&task_ref).map_err(read_failure)?;
                if git
                    .text(&["merge-base", &work, &task])
                    .map_err(read_failure)?
                    != work
                {
                    (branch.to_owned(), task_ref, id)
                } else if item.kind == "goal" {
                    (task_ref, goal_destination()?, id)
                } else {
                    (task_ref, WorkItems::task_ref_for(goal), goal)
                }
            } else if item.kind == "goal" {
                (task_ref, goal_destination()?, id)
            } else {
                (task_ref, WorkItems::task_ref_for(goal), goal)
            };
            reviewed_item = Some(review_item.to_string());
            params = Map::from_iter([
                ("source".into(), json!(source)),
                ("target".into(), json!(target)),
                ("item".into(), json!(review_item)),
            ]);
        }
        Kind::IntegrateCancel => {
            params.insert(
                "integrationId".into(),
                json!(integration.ok_or_else(|| WorkFailure::new(Reason::NoReview))?),
            );
        }
        Kind::IntegratePublish => {
            let review = need_review()?;
            if review.target != WorkItems::task_ref_for(&review.item) {
                return Err(WorkFailure::new(Reason::NoReview));
            }
            return work_items::action::with_write_admission(&admitted, || {
                work_items::integrate::publish_task_checked(
                    root,
                    lease.actor(),
                    &review.item,
                    &review.id,
                    &review.expected,
                    || check_writer().is_ok(),
                )
            })
            .map(|_| Outcome::Command(json!({"recorded":true})))
            .map_err(|error| {
                WorkFailure::new(match error {
                    work_items::IntegrationError::Invalid(_) => Reason::Changed,
                    _ => Reason::Unverified,
                })
            });
        }
        Kind::Save => return Err(WorkFailure::new(Reason::Unavailable)),
        _ => {}
    }
    check_writer()?;
    let params = Value::Object(params);
    let value = if kind == Kind::Create {
        command::execute_window_create(
            &session, &host, &params, goal, phase_destination.as_deref(), &admitted,
        )
    } else if kind == Kind::Edit {
        command::execute_window_edit(&session, &host, &params, &admitted)
    } else if writes {
        match command::execute_window_write(&session, &host, command, &params, &admitted) {
            Some(result) => result,
            // A window write must carry its admission to the shared boundary. An id that does
            // not have a window writer is refused rather than run without one.
            None => return Err(WorkFailure::new(Reason::Changed)),
        }
    } else {
        command::execute_window_record_read(&mut session, &host, command, &params)
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
    }
    .map_err(|error| {
        // The store refuses a review alternative that is not this decision's or is not a delivery
        // review. The window names the option field and says how to get a review that works, the
        // same as a missing review, instead of reading the valid refusal as an unverified write.
        if let (Kind::OpenDecision, solidcraft_engine::EngineError::BadParams { msg, .. }) = (&kind, &error)
            && (msg.starts_with("a frozen review alternative")
                || msg.starts_with("the alternative's candidate"))
        {
            return WorkFailure {
                words: Some("ui.window_work_action_decision_option_without_review"),
                ..WorkFailure::new(Reason::Invalid).with_field("alternatives")
            };
        }
        // The store's own refusal of two options on one review, should a caller reach it past
        // the parameter check: the same plain sentence, and nothing was recorded.
        if let (Kind::OpenDecision, solidcraft_engine::EngineError::BadParams { msg, .. }) = (&kind, &error)
            && msg.starts_with("two alternatives name the same frozen review")
        {
            return WorkFailure {
                words: Some("ui.window_work_action_decision_options_share_review"),
                ..WorkFailure::new(Reason::Invalid).with_field("alternatives")
            };
        }
        // INT-1680: the project refused the Assistant's attempt to link back a requirement the
        // person removed. Nothing was recorded; say why, so the Assistant tells the person
        // instead of retrying an "unverified" write.
        if writes
            && admitted()
            && let solidcraft_engine::EngineError::Refused { reason, .. } = &error
            && reason == work_items::policy::REMOVED_GOAL_REQUIREMENT
        {
            return WorkFailure {
                words: Some("ui.window_work_action_removed_requirement"),
                ..WorkFailure::new(Reason::PersonMustDecide)
            };
        }
        WorkFailure::new(match (kind, error) {
            // The project's write boundary rechecks this writer; a refusal while it is revoked
            // means the write never recorded, not that its outcome is unknown.
            _ if writes && !admitted() => Reason::Changed,
            (Kind::Edit, solidcraft_engine::EngineError::Refused { .. }) => {
                Reason::PersonMustDecide
            }
            (Kind::Create, solidcraft_engine::EngineError::Refused { .. }) => Reason::Changed,
            // Any other write the project refused by its rules recorded nothing: a person must
            // do it, never an unverified result (INT-1680).
            (_, solidcraft_engine::EngineError::Refused { .. }) if writes => Reason::PersonMustDecide,
            _ if writes => Reason::Unverified,
            _ => Reason::Incomplete,
        })
    })?;
    check_complete(kind, &value)?;
    if let Some(item) = reviewed_item {
        if let Some(id) = value["integrationId"].as_str() {
            return Ok(Outcome::Integration(
                json!({"needsDecision":true}),
                id.to_owned(),
            ));
        }
        let pin = |key: &str| {
            value[key]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| WorkFailure::new(Reason::Incomplete))
        };
        let review = Review {
            item,
            id: pin("review")?,
            target: pin("target")?,
            expected: pin("expectedTarget")?,
        };
        return Ok(Outcome::Reviewed(json!({"review":review.id}), review));
    }
    Ok(Outcome::Command(value))
}

/// The session a started contribution opens with, for the host's integration tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_contribution_session(started: &ContributionStarted) -> Option<Session> {
    contribution_session(started)
}

// A decode, open or evaluation failure cannot erase the receipt for the created copy. The design
// is opened as a file is: its feature history evaluated and its component links resolved from its
// path, so the view and model inspection have its geometry from the start. Within an agent's
// folders the copy's own folder is added, as an opened design's folder is; anything else the
// design names (a font) stays outside.
fn contribution_session(started: &ContributionStarted) -> Option<Session> {
    use solidcraft_engine::io::vfs;
    let path = started.design.to_str()?.to_owned();
    let design = std::fs::read(&started.design).ok()?;
    let doc = solidcraft_engine::io::read_design(&design).ok()?;
    let scope = vfs::current_scope().map(|scope| scope.with_design_file(&path));
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        vfs::scoped(scope, || Session::opened_at(doc, None, Some(&path)))
    }))
    .ok()
}

fn check_complete(kind: Kind, value: &Value) -> Result<(), WorkFailure> {
    let rows = |key: &str| {
        value[key]
            .as_array()
            .ok_or_else(|| WorkFailure::new(Reason::Incomplete))
    };
    let incomplete = match kind {
        Kind::List => rows("items")?
            .iter()
            .any(|row| !row["errors"].as_array().is_some_and(Vec::is_empty)),
        Kind::Inspect => {
            !value["malformed"].is_null() || rows("tips")?.iter().any(|row| !row["error"].is_null())
        }
        Kind::History => {
            rows("receipts")?;
            false
        }
        Kind::OpenDecisions => rows("decisions")?.iter().any(|row| !row["error"].is_null()),
        Kind::Gate => {
            for field in ["openDecisions", "unintegratedTickets"] {
                if value[field]
                    .as_array()
                    .is_none_or(|ids| ids.iter().any(|id| !id.is_string()))
                {
                    return Err(WorkFailure::new(Reason::Incomplete));
                }
            }
            !value["current"].is_boolean()
                || !value["satisfied"].is_boolean()
                || value["confirmedRequirements"].as_u64().is_none()
                || !rows("unreadableItems")?.is_empty()
                || rows("requirements")?
                    .iter()
                    .any(|row| row["verdict"] == "malformed")
        }
        _ => false,
    };
    if incomplete {
        Err(WorkFailure::new(Reason::Incomplete))
    } else {
        Ok(())
    }
}

pub(crate) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(worker) = app.work_items_session.dispatch.worker.as_ref() else {
        return;
    };
    let result = match worker.result.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        Err(mpsc::TryRecvError::Disconnected) => Err(WorkFailure::new(Reason::Unverified)),
    };
    let worker = app
        .work_items_session
        .dispatch
        .worker
        .take()
        .expect("observed worker");
    #[cfg(feature = "test-support")]
    {
        app.work_items_session.dispatch.last_spawns = worker.spawns.load(Ordering::Relaxed);
    }
    let current = check_save_lease(app, &worker.lease).is_ok()
        && app.session.document_stamp() == worker.document;
    let effect =
        worker.writes && !matches!(&result, Err(error) if error.reason != Reason::Unverified);
    if current
        && worker.writes
        && result.is_ok()
        && let Some(design) = app.session.path.clone()
    {
        crate::tickets::clear_unapproved_notice(
            app,
            crate::tickets::WorkItemsRootKey::new(worker.lease.copy()),
            design,
            worker.lease.actor().account.clone(),
        );
    }
    let delivered = matches!(&result, Ok(Outcome::Delivered(_)));
    #[cfg(not(target_arch = "wasm32"))]
    let mut switched_pin: Option<solidcraft_engine::DocumentStamp> = None;
    let result = match result {
        Ok(Outcome::Delivered(delivery)) => {
            crate::tickets::finish_window_delivery(
                app,
                worker.checkout.clone(),
                worker.account,
                delivery,
                worker.delivery,
            );
            Ok(json!({}))
        }
        Ok(Outcome::Command(value)) => Ok(chat_result(worker.kind, value, app.work_items_session.active_binding().map(|binding| binding.goal()))),
        Ok(Outcome::Reviewed(value, review)) if current => {
            app.work_items_session.dispatch.review = Some((worker.lease.clone(), review));
            app.work_items_session.dispatch.integration = None;
            Ok(value)
        }
        Ok(Outcome::Integration(value, id)) if current => {
            app.work_items_session.dispatch.integration = Some((worker.lease.clone(), id));
            app.work_items_session.dispatch.review = None;
            Ok(value)
        }
        Ok(Outcome::Contribution(started, session)) => {
            #[cfg(not(target_arch = "wasm32"))]
            let activation_before = crate::tickets::page_activation(app);
            let opened = current
                && app.docs.quitting.is_none()
                && !app.quit_requested
                && session.is_some_and(|session| {
                    crate::agent_chat::with_tool_request(app, worker.turn.as_ref(), |app| {
                        crate::documents::open_tab(app, session)
                    })
                    .is_ok()
                });
            if opened {
                if rebind_opened_contribution(app, &worker.lease, &started).is_ok() {
                    // One verified transition: the running turn follows this exact copy, under
                    // this turn, binding and account, and the pin advances only to the stamp it left.
                    // The transition schedules a continuation only if the turn ends without
                    // adopting the copy; a following turn keeps going without a successor turn.
                    let mut follows = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let destination = app.session.document_stamp();
                        if record_copy_transition(app, &destination, activation_before) {
                            switched_pin = Some(destination);
                            follows = true;
                        }
                    }
                    if !follows {
                        crate::agent_chat::queue_goal_continuation(app);
                    }
                    Ok(json!({}))
                } else {
                    let message = crate::i18n::Locale::for_language(&app.preferences.language)
                        .format("ui.window_work_contribution_opened_not_bound", &[]);
                    Ok(json!({"status":"opened_not_bound", "message":message}))
                }
            } else {
                if let Some((checkout, design)) = worker.contribution_origin {
                    crate::tickets::record_design_notice(
                        app,
                        checkout,
                        design,
                        worker.lease.actor().account.clone(),
                        crate::tickets::DesignNotice::ContributionCreated,
                    );
                }
                let message = crate::i18n::Locale::for_language(&app.preferences.language)
                    .format("ui.window_work_contribution_created_not_opened", &[]);
                Ok(json!({"status":"created_not_opened", "message":message}))
            }
        }
        Ok(_) => Err(WorkFailure::new(Reason::Changed)),
        Err(error) => Err(error),
    };
    if worker.kind == Kind::IntegrateCancel && result.is_ok() {
        app.work_items_session.dispatch.integration = None;
    }
    if worker.writes && !delivered {
        crate::tickets::finish_window_write(app, worker.checkout, worker.account, effect);
    }
    if let Some(reply) = worker.reply {
        let value = match result {
            Ok(mut value) => {
                value["ok"] = json!(true);
                value
            }
            Err(error) => error.response(app),
        };
        #[cfg(not(target_arch = "wasm32"))]
        reply.finish(app, value, effect, switched_pin);
        #[cfg(target_arch = "wasm32")]
        reply.finish(app, value, effect, None);
    }
    ctx.request_repaint();
}

/// What `work_item.inspect` tells the assistant about one item: the summary a list gives, plus
/// the item's own words and the typed members its kind defines (`work_items::kinds`), so the
/// assistant can work to a requirement's bounds and source and follow a recorded choice. The
/// project command marks a definition whose typed members do not validate, and window dispatch
/// refuses it before this projection, so only validated members reach here; members of unknown
/// kinds or newer writers are left out.
fn inspected_item(raw: &Value, summary: Value) -> Value {
    let mut item = summary;
    if let Some(description) = raw["description"].as_str().filter(|text| !text.is_empty()) {
        item["description"] = json!(description);
    }
    let members: &[&str] = match raw["kind"].as_str() {
        Some("requirement") => &["state", "volume_limit", "envelope", "source", "proposed_by", "confirmed_by"],
        Some("decision") => &["alternatives", "choice"],
        Some("goal") => &["delivery_target", "design_path"],
        _ => &[],
    };
    for member in members {
        if let Some(value) = raw.get(*member).filter(|value| !value.is_null()) {
            item[*member] = value.clone();
        }
    }
    item
}

/// The project's reason for a requirement that carries no limit at all: a person checks it at
/// acceptance, so the goal can still go to review.
const UNCOVERED_NO_LIMIT: &str = "no measurable constraint";
/// The measurer's own reasons for a limit on a design it does not cover, matched whole: a host
/// test measures a real design that is not a single box, so a change in this wording fails
/// there instead of silently becoming the general sentence.
const UNCOVERED_NOT_A_SINGLE_BOX: [&str; 2] = [
    "the local volume method only covers a self-contained single box",
    "the local envelope method only covers a design with one box feature",
];

/// Why the app could not measure a requirement, in words the Assistant can repeat to a person:
/// no item id, file or path. Only a requirement without a limit is the person's to check at
/// acceptance. A limit the app cannot measure keeps the goal from review until the person
/// changes the requirement (Tickets lets them edit it) or decides about it (a decision can
/// excuse it for one design version), so those sentences promise nothing else.
fn uncovered_reason(reason: Option<&str>) -> &'static str {
    match reason {
        Some(UNCOVERED_NO_LIMIT) =>
            "This requirement has no measurable limit, so the app cannot check it. A person checks it.",
        Some(text) if UNCOVERED_NOT_A_SINGLE_BOX.contains(&text) =>
            "The app measures only a design that is a single box, so it cannot measure this limit on this design. The goal cannot go to review until the person changes this requirement or decides about it.",
        _ => "The app could not measure this limit on this design. The goal cannot go to review until the person changes this requirement or decides about it.",
    }
}

fn chat_result(kind: Kind, value: Value, bound: Option<&str>) -> Value {
    let item = |item: &Value| {
        let links: Vec<_> = item["links"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|link| json!({"rel":link["rel"], "id":link["id"]}))
            .collect();
        json!({"id":item["id"],"title":item["title"],"kind":item["kind"],"links":links})
    };
    let items = |key: &str| {
        value[key].as_array().map(|items| {
            items
                .iter()
                .map(|row| item(row.get("item").unwrap_or(row)))
                .collect::<Vec<_>>()
        })
    };
    match kind {
        Kind::Create | Kind::Edit | Kind::OpenDecision => {
            let mut result = json!({"item":item(&value["item"]), "version": value["commit"]});
            if let Some(actor) = value.get("actor") {
                result["actor"] = actor.clone();
            }
            result
        }
        Kind::Inspect => {
            json!({"item":inspected_item(&value["item"], item(&value["item"])), "version":value["version"]})
        }
        Kind::List => {
            let mut rows = items("items").unwrap_or_default();
            for row in &mut rows {
                row["bound"] = json!(row["id"].as_str().is_some_and(|id| Some(id) == bound));
            }
            json!({"items":rows})
        }
        Kind::OpenDecisions => json!({"decisions":items("decisions")}),
        Kind::Gate => {
            let requirements: Vec<_> = value["requirements"].as_array().into_iter().flatten().map(|row| {
                let mut shown = json!({"id":row["id"], "verdict":row["verdict"], "decision":row["decision"]});
                // An uncovered row says why, so the Assistant does not try to change it with tools.
                if row["verdict"] == "uncovered" {
                    shown["reason"] = json!(uncovered_reason(row["reason"].as_str()));
                }
                shown
            }).collect();
            json!({"current":value["current"], "satisfied":value["satisfied"], "openDecisions":value["openDecisions"],
                "unintegratedTickets":value["unintegratedTickets"], "requirements":requirements,
                "confirmedRequirements":value["confirmedRequirements"]})
        }
        Kind::History => json!({"receipts":value["receipts"].as_array().map(Vec::len)}),
        _ => json!({"recorded":value["recorded"]}),
    }
}
