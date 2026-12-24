//! What an agent may change in Work Items.
//!
//! This is the single place that decides what an agent may not do: confirm a requirement, choose
//! in a decision, set a delivery target, weaken a confirmed requirement, or close a goal without
//! evidence. It reads item bytes and has no side effects, so the store can authorize a write
//! before recording it.

use std::collections::BTreeSet;
use std::fmt;

use super::actor::Actor;
use super::format::{Link, parse_item};
use super::kinds::{self, DecisionSpec, GoalSpec, KindError, RequirementSpec, RequirementState};

/// The refusal for an action only a signed-in person may take.
const PERSON_ONLY: &str = "only a person can do this";
/// The refusal for an agent confirming a requirement by creating or editing it.
const PROPOSE_REQUIREMENT: &str = "an agent can only propose a requirement; a person confirms it";
/// The refusal for an agent changing a goal's delivery target.
const SET_DELIVERY_TARGET: &str = "only a person sets a goal's delivery target";
/// The refusal for an agent changing a requirement that already limits the work.
const CONFIRMED_REQUIREMENT: &str =
    "an agent cannot change a confirmed requirement; open a decision";
/// The refusal for any actor turning a confirmed requirement back into a proposal.
const CONFIRMED_TO_PENDING: &str =
    "a confirmed requirement cannot become pending; remove it from the goal instead";
/// The refusal for an agent removing a requirement from a goal.
const REMOVE_GOAL_REQUIREMENT: &str = "only a person can remove a goal's requirement";
/// The refusal for an agent adding back a requirement a person removed from a goal.
pub const REMOVED_GOAL_REQUIREMENT: &str =
    "a person removed this requirement from the goal; only a person can add it back";
/// The refusal for an agent changing which requirements a person removed from a goal.
const CHANGE_REMOVED_GOAL_REQUIREMENTS: &str =
    "only a person can change a goal's removed requirements";
/// The refusal for an agent detaching a ticket from its goal.
const DETACH_TICKET: &str = "only a person can detach a ticket from its goal";
/// The refusal for editing a decision that already has a choice.
const DECISION_RESOLVED: &str = "this decision is resolved; open a new one";
/// The refusal for an agent adding a choice to a decision.
const CHOOSE_DECISION: &str = "only a person chooses in a decision";
/// The refusal for an agent closing or delivering without enough evidence.
const GATE_UNSATISFIED: &str = "the evidence gate is not satisfied; open a decision";
/// The refusal for an agent using the legacy delivery path instead of `deliver_goal`.
const AGENT_DELIVERS_THROUGH_GOAL: &str =
    "an agent delivers a goal through deliver_goal";
/// The refusal for an agent committing anything under `.intcad/`.
const AGENT_PROJECT_FILES: &str =
    "project settings and Work Items records change only through the app";
/// The refusal for an agent starting a contribution under someone else's name.
const AGENT_CONTRIBUTION_LABEL: &str =
    "an agent starts a contribution under its own name";
/// The refusal for changing what kind of Work Item a branch holds.
pub(crate) const KIND_CHANGE: &str = "a Work Item's kind cannot change";
/// A Work Item never changes parents: a ticket belongs to the goal that created it.
pub(crate) const PARENT_FIXED: &str = "a Work Item's parent links are fixed at creation";

/// One Work Item change whose write the policy must allow or refuse.
#[derive(Clone, Copy, Debug)]
pub enum Change<'a> {
    /// Create an item of `kind` from its definition bytes.
    Create { kind: &'a str, after: &'a [u8] },
    /// Replace an item's definition, given the bytes before and after the edit.
    Edit { before: &'a [u8], after: &'a [u8] },
    /// Mark a requirement as confirmed.
    ConfirmRequirement { before: &'a [u8] },
    /// Record a person's choice in a decision.
    ChooseDecision { before: &'a [u8] },
    /// Set or change a goal's delivery target.
    SetDeliveryTarget,
    /// Close a goal with the evidence the gate found.
    CloseGoal { gate: &'a GateSummary },
    /// Deliver a goal with the evidence the gate found.
    Deliver { gate: &'a GateSummary },
    /// Undo a delivery.
    UndoDelivery,
    /// Import the legacy ticket store.
    Migrate,
    /// Push named branches to a remote.
    Publish,
    /// Deliver through the legacy confirmation tuple instead of `deliver_goal`.
    LegacyDeliver,
    /// Record a caller's project commit with these paths.
    Commit { paths: &'a [String] },
    /// Start a contribution copy under this label.
    StartContribution { label: &'a str },
    /// Integrate a contribution into a candidate.
    Integrate,
    /// Publish a frozen contribution onto its task.
    PublishTask,
    /// Comment on an item.
    Comment,
    /// Close a legacy goal through the native panel path.
    NativeGoalClosure,
    /// Confirm a legacy delivery through the native panel path.
    NativeDeliveryConfirm,
    /// Restore a file from the recovery area.
    RestoreFile,
    /// Resolve an interrupted recovery.
    ResolveRecovery,
}

/// What the evidence gate found, in the terms the policy needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateSummary {
    /// Whether every requirement passed or was waived for the exact candidate.
    pub satisfied: bool,
    /// How many confirmed requirements the candidate carries.
    pub confirmed_requirements: usize,
}

impl GateSummary {
    pub fn assistant_can_close(self) -> bool {
        self.satisfied && self.confirmed_requirements > 0
    }
}

/// Why a change was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Refusal {}

/// Allow or refuse one change by one actor.
///
/// A person keeps today's powers, including creating a confirmed requirement or choosing in a
/// decision. An agent may propose and edit within the rules; anything a person must decide is
/// refused with the reason. Malformed typed members are never written by an agent: a person must
/// repair them first.
pub fn authorize(actor: &Actor, change: &Change<'_>) -> Result<(), Refusal> {
    match change {
        Change::Create { kind, after } => authorize_create(actor, kind, after),
        Change::Edit { before, after } => authorize_edit(actor, before, after),
        Change::ConfirmRequirement { .. } => require_person(actor),
        Change::ChooseDecision { before } => authorize_choose(actor, before),
        Change::SetDeliveryTarget => {
            if actor.is_agent() {
                Err(refusal(SET_DELIVERY_TARGET))
            } else {
                Ok(())
            }
        }
        Change::Migrate | Change::Publish => require_person(actor),
        Change::LegacyDeliver => {
            if actor.is_agent() {
                Err(refusal(AGENT_DELIVERS_THROUGH_GOAL))
            } else {
                Ok(())
            }
        }
        Change::Commit { paths } => authorize_commit(actor, paths),
        Change::StartContribution { label } => authorize_start_contribution(actor, label),
        Change::Integrate | Change::PublishTask | Change::Comment => Ok(()),
        Change::UndoDelivery
        | Change::RestoreFile
        | Change::ResolveRecovery
        | Change::NativeGoalClosure
        | Change::NativeDeliveryConfirm => require_person(actor),
        Change::CloseGoal { gate } | Change::Deliver { gate } => authorize_gate(actor, gate),
    }
}

/// An agent starts a contribution under its own name; a person may choose any label.
fn authorize_start_contribution(actor: &Actor, label: &str) -> Result<(), Refusal> {
    if actor.is_agent() && actor.agent.as_deref() != Some(label) {
        return Err(refusal(AGENT_CONTRIBUTION_LABEL));
    }
    Ok(())
}

/// An agent may record project files outside `.intcad/`; project settings and Work Items records
/// change only through the app. A person keeps the behavior it had before this rule.
fn authorize_commit(actor: &Actor, paths: &[String]) -> Result<(), Refusal> {
    if actor.is_agent()
        && paths.iter().any(|path| {
            let path = path.to_ascii_lowercase();
            path == ".intcad" || path.starts_with(".intcad/")
        })
    {
        return Err(refusal(AGENT_PROJECT_FILES));
    }
    Ok(())
}

/// A kind's typed members, or none when the kind has no typed membership.
enum Members {
    Requirement(RequirementSpec),
    Decision(DecisionSpec),
    Goal(GoalSpec),
    None,
}

fn authorize_create(actor: &Actor, kind: &str, after: &[u8]) -> Result<(), Refusal> {
    let item = parse_item(after).map_err(|_| malformed(actor, "item"))?;
    if item.kind != kind {
        return Err(refusal(KIND_CHANGE));
    }
    let members = read_members(&item.kind, after).map_err(|member| malformed(actor, member))?;
    if !actor.is_agent() {
        return Ok(());
    }
    match members {
        Members::Requirement(spec) => {
            if spec.state != RequirementState::Pending || spec.confirmed_by.is_some() {
                return Err(refusal(PROPOSE_REQUIREMENT));
            }
        }
        Members::Decision(spec) => {
            if spec.choice.is_some() {
                return Err(refusal(CHOOSE_DECISION));
            }
        }
        Members::Goal(spec) => {
            if spec.delivery_target.is_some() {
                return Err(refusal(SET_DELIVERY_TARGET));
            }
        }
        Members::None => {}
    }
    Ok(())
}

fn authorize_edit(actor: &Actor, before: &[u8], after: &[u8]) -> Result<(), Refusal> {
    refuse_confirmed_to_pending(before, after)?;
    if actor.is_agent() {
        authorize_agent_edit(before, after)
    } else {
        authorize_human_edit(before, after)
    }
}

/// A confirmed requirement is a standard, not a proposal. Turning it back into a pending one
/// would silently remove its constraint for every goal that links it; a person must confirm it
/// again instead.
fn refuse_confirmed_to_pending(before: &[u8], after: &[u8]) -> Result<(), Refusal> {
    let Ok(before_item) = parse_item(before) else {
        return Ok(());
    };
    let Ok(after_item) = parse_item(after) else {
        return Ok(());
    };
    if before_item.kind != "requirement" || after_item.kind != "requirement" {
        return Ok(());
    }
    let Ok(before_spec) = kinds::requirement(before) else {
        return Ok(());
    };
    let Ok(after_spec) = kinds::requirement(after) else {
        return Ok(());
    };
    if before_spec.state == RequirementState::Confirmed
        && after_spec.state == RequirementState::Pending
    {
        return Err(refusal(CONFIRMED_TO_PENDING));
    }
    Ok(())
}

/// An agent may edit a pending requirement, add goal links, and refine an open decision, but it
/// may not confirm, choose, set a target, weaken, or repair a malformed item.
fn authorize_agent_edit(before: &[u8], after: &[u8]) -> Result<(), Refusal> {
    let before_item = parse_item(before).map_err(|_| repair("item"))?;
    let after_item = parse_item(after).map_err(|_| repair("item"))?;
    if before_item.kind != after_item.kind {
        return Err(refusal(KIND_CHANGE));
    }
    let before_parents: BTreeSet<&str> = before_item
        .links
        .iter()
        .filter(|link| link.rel == "parent")
        .map(|link| link.id.as_str())
        .collect();
    let after_parents: BTreeSet<&str> = after_item
        .links
        .iter()
        .filter(|link| link.rel == "parent")
        .map(|link| link.id.as_str())
        .collect();
    if before_parents.difference(&after_parents).next().is_some() {
        return Err(refusal(DETACH_TICKET));
    }
    let before_members = read_members(&before_item.kind, before).map_err(repair)?;
    let after_members = read_members(&before_item.kind, after).map_err(repair)?;
    match (before_members, after_members) {
        (Members::Requirement(before_spec), Members::Requirement(after_spec)) => {
            if before_spec.state == RequirementState::Confirmed {
                return Err(refusal(CONFIRMED_REQUIREMENT));
            }
            if after_spec.state == RequirementState::Confirmed || after_spec.confirmed_by.is_some() {
                return Err(refusal(PROPOSE_REQUIREMENT));
            }
        }
        (Members::Decision(before_spec), Members::Decision(after_spec)) => {
            if before_spec.choice.is_some() {
                return Err(refusal(DECISION_RESOLVED));
            }
            if after_spec.choice.is_some() {
                return Err(refusal(CHOOSE_DECISION));
            }
        }
        (Members::Goal(before_spec), Members::Goal(after_spec)) => {
            if before_spec.delivery_target != after_spec.delivery_target {
                return Err(refusal(SET_DELIVERY_TARGET));
            }
            let before_requires = requires(&before_item.links);
            let after_requires = requires(&after_item.links);
            if before_requires.difference(&after_requires).next().is_some() {
                return Err(refusal(REMOVE_GOAL_REQUIREMENT));
            }
            if after_requires
                .difference(&before_requires)
                .any(|id| before_spec.removed_requirements.iter().any(|removed| removed == id))
            {
                return Err(refusal(REMOVED_GOAL_REQUIREMENT));
            }
            if before_spec.removed_requirements != after_spec.removed_requirements {
                return Err(refusal(CHANGE_REMOVED_GOAL_REQUIREMENTS));
            }
        }
        _ => {}
    }
    Ok(())
}

/// A person may make any edit today, including repairing a malformed item, but no edit may leave
/// a malformed typed member behind or change an item's kind or a resolved decision.
fn authorize_human_edit(before: &[u8], after: &[u8]) -> Result<(), Refusal> {
    let after_item = parse_item(after).map_err(|_| leave_malformed("item"))?;
    let before_item = parse_item(before);
    let kind = match &before_item {
        Ok(item) if item.kind == after_item.kind => item.kind.as_str(),
        Ok(_) => return Err(refusal(KIND_CHANGE)),
        Err(_) => after_item.kind.as_str(),
    };
    let after_members = read_members(kind, after).map_err(leave_malformed)?;
    let Ok(before_item) = &before_item else {
        return Ok(());
    };
    if let (Ok(Members::Decision(before_spec)), Members::Decision(_)) =
        (read_members(&before_item.kind, before), after_members)
        && before_spec.choice.is_some()
    {
        return Err(refusal(DECISION_RESOLVED));
    }
    Ok(())
}

fn authorize_choose(actor: &Actor, before: &[u8]) -> Result<(), Refusal> {
    require_person(actor)?;
    let item = parse_item(before)
        .map_err(|_| refusal("this decision has a malformed item member; repair it first"))?;
    if item.kind != "decision" {
        return Err(refusal(
            "this decision has a malformed kind member; repair it first",
        ));
    }
    match kinds::decision(before) {
        Ok(spec) if spec.choice.is_some() => Err(refusal(DECISION_RESOLVED)),
        Ok(_) => Ok(()),
        Err(KindError::Malformed { member, .. }) => Err(refusal(format!(
            "this decision has a malformed {member} member; repair it first"
        ))),
        Err(KindError::WrongKind) => Err(refusal(
            "this decision has a malformed kind member; repair it first",
        )),
    }
}

fn authorize_gate(actor: &Actor, gate: &GateSummary) -> Result<(), Refusal> {
    if actor.is_agent() && !gate.assistant_can_close() {
        return Err(refusal(GATE_UNSATISFIED));
    }
    Ok(())
}

fn require_person(actor: &Actor) -> Result<(), Refusal> {
    if actor.is_agent() {
        Err(refusal(PERSON_ONLY))
    } else {
        Ok(())
    }
}

/// The typed members a kind defines; `None` for a ticket or a kind this build does not interpret.
fn read_members(kind: &str, bytes: &[u8]) -> Result<Members, &'static str> {
    match kind {
        "requirement" => kinds::requirement(bytes).map(Members::Requirement).map_err(member_of),
        "decision" => kinds::decision(bytes).map(Members::Decision).map_err(member_of),
        "goal" => kinds::goal(bytes).map(Members::Goal).map_err(member_of),
        "ticket" => Ok(Members::None),
        _ => Ok(Members::None),
    }
}

fn member_of(error: KindError) -> &'static str {
    match error {
        KindError::Malformed { member, .. } => member,
        KindError::WrongKind => "kind",
    }
}

/// The ids a goal requires, as a set: removing any one of them needs a person.
fn requires(links: &[Link]) -> BTreeSet<&str> {
    links
        .iter()
        .filter(|link| link.rel == "requires")
        .map(|link| link.id.as_str())
        .collect()
}

fn malformed(actor: &Actor, member: &str) -> Refusal {
    if actor.is_agent() {
        repair(member)
    } else {
        leave_malformed(member)
    }
}

fn repair(member: &str) -> Refusal {
    refusal(format!(
        "this item has a malformed {member} member; a person must repair it"
    ))
}

fn leave_malformed(member: &str) -> Refusal {
    refusal(format!("the edit would leave a malformed {member} member"))
}

fn refusal(text: impl Into<String>) -> Refusal {
    Refusal(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::actor::Actor;
    use crate::work_items::format::{self, Item, Link};
    use crate::work_items::kinds::{
        self, Alternative, Choice, Constraint, DecisionSpec, GoalSpec, RequirementSpec,
        RequirementState,
    };
    use serde_json::{Map, json};

    const ID: &str = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    const OTHER_ID: &str = "reqa";
    const THIRD_ID: &str = "reqb";

    fn human() -> Actor {
        Actor::human("alice").unwrap()
    }

    fn agent() -> Actor {
        Actor::agent("alice", "claude").unwrap()
    }

    fn item_bytes(kind: &str, configure: impl FnOnce(&mut Item)) -> Vec<u8> {
        let mut item = Item::new(ID.into(), kind, "Policy".into());
        configure(&mut item);
        format::item_bytes(&item).unwrap()
    }

    fn with_title(bytes: &[u8], title: &str) -> Vec<u8> {
        let mut item = format::parse_item(bytes).unwrap();
        item.title = title.into();
        format::item_bytes(&item).unwrap()
    }

    fn requirement(state: RequirementState, confirmed_by: Option<&str>) -> Vec<u8> {
        item_bytes("requirement", |item| {
            kinds::set_requirement(
                item,
                &RequirementSpec {
                    state,
                    constraint: Constraint::Manual,
                    source: None,
                    proposed_by: None,
                    confirmed_by: confirmed_by.map(str::to_owned),
                },
            );
        })
    }

    fn choice() -> Choice {
        Choice {
            alternative: Some("a1".into()),
            by: "alice".into(),
            reason: "it is enough".into(),
            waiver: None,
        }
    }

    fn decision(choice: Option<Choice>) -> Vec<u8> {
        item_bytes("decision", |item| {
            kinds::set_decision(
                item,
                &DecisionSpec {
                    alternatives: vec![Alternative {
                        id: "a1".into(),
                        title: "Thin bracket".into(),
                        candidate: None,
                        review: None,
                        note: String::new(),
                    }],
                    choice,
                },
            );
        })
    }

    fn goal(target: Option<&str>, requires: &[&str]) -> Vec<u8> {
        item_bytes("goal", |item| {
            kinds::set_goal(
                item,
                &GoalSpec {
                    delivery_target: target.map(str::to_owned),
                    design_path: None,
                    removed_requirements: Vec::new(),
                },
            );
            item.links = requires
                .iter()
                .map(|id| Link {
                    rel: "requires".into(),
                    id: (*id).into(),
                    extra: Map::new(),
                })
                .collect();
        })
    }

    fn goal_removing(target: Option<&str>, requires: &[&str], removed: &[&str]) -> Vec<u8> {
        let bytes = goal(target, requires);
        let mut item = format::parse_item(&bytes).unwrap();
        let mut spec = kinds::goal(&bytes).unwrap();
        spec.removed_requirements = removed.iter().map(|id| (*id).into()).collect();
        kinds::set_goal(&mut item, &spec);
        format::item_bytes(&item).unwrap()
    }

    fn malformed_requirement() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "v": 1,
            "id": ID,
            "kind": "requirement",
            "title": "Bad state",
            "state": 3
        }))
        .unwrap()
    }

    fn refused(result: Result<(), Refusal>) -> String {
        match result {
            Err(Refusal(text)) => text,
            Ok(()) => panic!("expected a refusal"),
        }
    }

    fn allowed(result: Result<(), Refusal>) {
        if let Err(Refusal(text)) = result {
            panic!("expected permission, refused with `{text}`");
        }
    }

    #[test]
    fn an_agent_can_only_propose_a_requirement() {
        let text = "an agent can only propose a requirement; a person confirms it";
        let confirmed = requirement(RequirementState::Confirmed, None);
        let confirmed_by_someone = requirement(RequirementState::Pending, Some("alice"));
        let pending = requirement(RequirementState::Pending, None);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "requirement",
                    after: &confirmed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "requirement",
                    after: &confirmed_by_someone
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "requirement",
                after: &pending,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Create {
                kind: "requirement",
                after: &confirmed,
            },
        ));
    }

    #[test]
    fn an_agent_cannot_confirm_a_pending_requirement_by_editing_it() {
        let text = "an agent can only propose a requirement; a person confirms it";
        let pending = requirement(RequirementState::Pending, None);
        let confirmed = requirement(RequirementState::Confirmed, None);
        let confirmed_by_someone = requirement(RequirementState::Pending, Some("alice"));

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &pending,
                    after: &confirmed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &pending,
                    after: &confirmed_by_someone
                }
            )),
            text
        );
    }

    #[test]
    fn only_a_person_sets_a_goals_delivery_target() {
        let text = "only a person sets a goal's delivery target";
        let untargeted = goal(None, &[]);
        let targeted = goal(Some("refs/heads/main"), &[]);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "goal",
                    after: &targeted
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "goal",
                after: &untargeted,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Create {
                kind: "goal",
                after: &targeted,
            },
        ));
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &untargeted,
                    after: &targeted
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &targeted,
                    after: &untargeted
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &untargeted,
                after: &untargeted,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &untargeted,
                after: &targeted,
            },
        ));
        assert_eq!(
            refused(authorize(&agent(), &Change::SetDeliveryTarget)),
            text
        );
        allowed(authorize(&human(), &Change::SetDeliveryTarget));
    }

    #[test]
    fn only_a_person_chooses_in_a_decision() {
        let text = "only a person chooses in a decision";
        let open = decision(None);
        let resolved = decision(Some(choice()));

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "decision",
                    after: &resolved
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "decision",
                after: &open,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Create {
                kind: "decision",
                after: &resolved,
            },
        ));
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &open,
                    after: &resolved
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &open,
                after: &open,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &open,
                after: &resolved,
            },
        ));
    }

    #[test]
    fn an_agent_cannot_change_a_confirmed_requirement() {
        let text = "an agent cannot change a confirmed requirement; open a decision";
        let confirmed = requirement(RequirementState::Confirmed, None);
        let changed = with_title(&confirmed, "Changed");
        let pending = requirement(RequirementState::Pending, None);
        let refined = with_title(&pending, "Refined");

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &confirmed,
                    after: &changed
                }
            )),
            text
        );
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &confirmed,
                after: &changed,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &pending,
                after: &refined,
            },
        ));
    }

    #[test]
    fn only_a_person_can_remove_a_goals_requirement() {
        let text = "only a person can remove a goal's requirement";
        let none = goal(None, &[]);
        let one = goal(None, &[OTHER_ID]);
        let two = goal(None, &[OTHER_ID, THIRD_ID]);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &one,
                    after: &none
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &two,
                    after: &one
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &none,
                after: &one,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &one,
                after: &two,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &one,
                after: &none,
            },
        ));
    }

    #[test]
    fn an_agent_cannot_add_back_a_requirement_a_person_removed() {
        let text = "a person removed this requirement from the goal; only a person can add it back";
        let removed = goal_removing(None, &[THIRD_ID], &[OTHER_ID]);
        let readded = goal_removing(None, &[THIRD_ID, OTHER_ID], &[OTHER_ID]);
        let readded_while_clearing = goal_removing(None, &[THIRD_ID, OTHER_ID], &[]);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &removed,
                    after: &readded
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &removed,
                    after: &readded_while_clearing
                }
            )),
            text,
            "the removed list is read before the edit"
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &goal_removing(None, &[THIRD_ID], &[]),
                    after: &readded
                }
            )),
            "only a person can change a goal's removed requirements",
            "an agent cannot change the removed list to add a link"
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &removed,
                after: &goal_removing(None, &[THIRD_ID, "reqc"], &[OTHER_ID]),
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &removed,
                after: &goal_removing(None, &[THIRD_ID, OTHER_ID], &[]),
            },
        ));
    }

    #[test]
    fn an_agent_cannot_change_a_goals_removed_requirements() {
        let text = "only a person can change a goal's removed requirements";
        let none = goal(None, &[]);
        let one = goal_removing(None, &[], &[OTHER_ID]);
        let two = goal_removing(None, &[], &[OTHER_ID, THIRD_ID]);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &none,
                    after: &one
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &one,
                    after: &none
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &one,
                    after: &two
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &two,
                after: &two,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &one,
                after: &none,
            },
        ));
    }

    #[test]
    fn a_resolved_decision_is_refused() {
        let text = "this decision is resolved; open a new one";
        let resolved = decision(Some(choice()));

        for actor in [human(), agent()] {
            assert_eq!(
                refused(authorize(
                    &actor,
                    &Change::Edit {
                        before: &resolved,
                        after: &resolved
                    }
                )),
                text
            );
        }
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::ChooseDecision { before: &resolved }
            )),
            text
        );
    }

    #[test]
    fn only_a_person_can_do_this() {
        let text = "only a person can do this";
        let requirement = requirement(RequirementState::Pending, None);
        let decision = decision(None);
        let changes = [
            Change::ConfirmRequirement {
                before: &requirement,
            },
            Change::ChooseDecision { before: &decision },
            Change::UndoDelivery,
            Change::RestoreFile,
            Change::ResolveRecovery,
        ];

        for change in &changes {
            assert_eq!(refused(authorize(&agent(), change)), text);
        }
        for change in &changes {
            allowed(authorize(&human(), change));
        }
    }

    #[test]
    fn an_agent_cannot_migrate_publish_or_use_legacy_delivery() {
        let text = "only a person can do this";
        for change in [Change::Migrate, Change::Publish] {
            assert_eq!(refused(authorize(&agent(), &change)), text);
            allowed(authorize(&human(), &change));
        }
        assert_eq!(
            refused(authorize(&agent(), &Change::LegacyDeliver)),
            "an agent delivers a goal through deliver_goal"
        );
        allowed(authorize(&human(), &Change::LegacyDeliver));
    }

    #[test]
    fn an_agent_cannot_commit_under_dot_intcad() {
        let text = "project settings and Work Items records change only through the app";
        let record = [".intcad/work-items/a/item.json".to_string()];
        let settings = [".intcad/project.toml".to_string()];
        let model = ["notes.txt".to_string()];
        for paths in [&record, &settings] {
            assert_eq!(
                refused(authorize(&agent(), &Change::Commit { paths })),
                text
            );
            allowed(authorize(&human(), &Change::Commit { paths }));
        }
        allowed(authorize(&agent(), &Change::Commit { paths: &model }));
        allowed(authorize(&human(), &Change::Commit { paths: &model }));
    }

    #[test]
    fn an_agent_starts_a_contribution_under_its_own_name() {
        let text = "an agent starts a contribution under its own name";
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::StartContribution { label: "alice" }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::StartContribution { label: "claude" },
        ));
        allowed(authorize(
            &human(),
            &Change::StartContribution { label: "any label" },
        ));
        for actor in [human(), agent()] {
            for change in [
                Change::Integrate,
                Change::PublishTask,
                Change::Comment,
            ] {
                allowed(authorize(&actor, &change));
            }
        }
    }

    #[test]
    fn an_agent_cannot_close_or_deliver_without_evidence() {
        let text = "the evidence gate is not satisfied; open a decision";
        let unsatisfied = GateSummary {
            satisfied: false,
            confirmed_requirements: 1,
        };
        let unconfirmed = GateSummary {
            satisfied: true,
            confirmed_requirements: 0,
        };
        let ready = GateSummary {
            satisfied: true,
            confirmed_requirements: 1,
        };

        for gate in [&unsatisfied, &unconfirmed] {
            assert_eq!(
                refused(authorize(&agent(), &Change::CloseGoal { gate })),
                text
            );
            assert_eq!(refused(authorize(&agent(), &Change::Deliver { gate })), text);
        }
        allowed(authorize(&agent(), &Change::CloseGoal { gate: &ready }));
        allowed(authorize(&agent(), &Change::Deliver { gate: &ready }));
        allowed(authorize(
            &human(),
            &Change::CloseGoal {
                gate: &unsatisfied,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Deliver {
                gate: &unsatisfied,
            },
        ));
    }

    #[test]
    fn an_agent_must_not_touch_a_malformed_item() {
        let text = "this item has a malformed state member; a person must repair it";
        let malformed = malformed_requirement();
        let valid = requirement(RequirementState::Pending, None);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "requirement",
                    after: &malformed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &malformed,
                    after: &valid
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &valid,
                    after: &malformed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: b"{",
                    after: &valid
                }
            )),
            "this item has a malformed item member; a person must repair it"
        );
    }

    #[test]
    fn an_edit_must_not_leave_a_malformed_member() {
        let malformed = malformed_requirement();
        let valid = requirement(RequirementState::Pending, None);

        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &malformed,
                after: &valid,
            },
        ));
        let text = "the edit would leave a malformed state member";
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::Edit {
                    before: &valid,
                    after: &malformed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::Create {
                    kind: "requirement",
                    after: &malformed
                }
            )),
            text
        );
    }

    #[test]
    fn a_create_whose_kind_differs_from_its_bytes_is_refused_for_both_actors() {
        let text = "a Work Item's kind cannot change";
        let ticket = item_bytes("ticket", |_| {});

        for actor in [human(), agent()] {
            assert_eq!(
                refused(authorize(
                    &actor,
                    &Change::Create {
                        kind: "requirement",
                        after: &ticket
                    }
                )),
                text
            );
        }
    }

    #[test]
    fn a_kind_change_is_refused_for_both_actors() {
        let text = "a Work Item's kind cannot change";
        let requirement = requirement(RequirementState::Pending, None);
        let goal = goal(None, &[]);

        for actor in [human(), agent()] {
            assert_eq!(
                refused(authorize(
                    &actor,
                    &Change::Edit {
                        before: &requirement,
                        after: &goal
                    }
                )),
                text
            );
        }
    }

    #[test]
    fn choosing_in_a_malformed_decision_is_refused_for_a_person() {
        let malformed = serde_json::to_vec(&json!({
            "v": 1,
            "id": ID,
            "kind": "decision",
            "title": "Bad choice",
            "choice": {}
        }))
        .unwrap();
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::ChooseDecision { before: &malformed }
            )),
            "this decision has a malformed choice member; repair it first"
        );
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::ChooseDecision { before: b"{" }
            )),
            "this decision has a malformed item member; repair it first"
        );
    }

    #[test]
    fn a_ticket_has_no_typed_restrictions() {
        let ticket = item_bytes("ticket", |_| {});
        let linked = item_bytes("ticket", |item| {
            item.links.push(Link {
                rel: "parent".into(),
                id: OTHER_ID.into(),
                extra: Map::new(),
            });
        });

        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "ticket",
                after: &ticket,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &ticket,
                after: &linked,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &linked,
                after: &ticket,
            },
        ));
    }

    #[test]
    fn a_confirmed_requirement_cannot_become_pending() {
        let text = "a confirmed requirement cannot become pending; remove it from the goal instead";
        let confirmed = requirement(RequirementState::Confirmed, None);
        let pending = requirement(RequirementState::Pending, None);

        for actor in [human(), agent()] {
            assert_eq!(
                refused(authorize(
                    &actor,
                    &Change::Edit {
                        before: &confirmed,
                        after: &pending
                    }
                )),
                text
            );
        }
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &confirmed,
                after: &with_title(&confirmed, "Tighter but still confirmed"),
            },
        ));
    }

    #[test]
    fn an_agent_cannot_detach_a_ticket_from_its_goal() {
        let text = "only a person can detach a ticket from its goal";
        let linked = item_bytes("ticket", |item| {
            item.links.push(Link {
                rel: "parent".into(),
                id: OTHER_ID.into(),
                extra: Map::new(),
            });
        });
        let detached = item_bytes("ticket", |_| {});
        let two_parents = item_bytes("ticket", |item| {
            for id in [OTHER_ID, THIRD_ID] {
                item.links.push(Link {
                    rel: "parent".into(),
                    id: id.into(),
                    extra: Map::new(),
                });
            }
        });

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &linked,
                    after: &detached
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &two_parents,
                    after: &linked
                }
            )),
            text,
            "an agent cannot hide a ticket by removing one of its parents"
        );
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &linked,
                after: &detached,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &linked,
                after: &with_title(&linked, "Retitled while still attached"),
            },
        ));
    }
}
