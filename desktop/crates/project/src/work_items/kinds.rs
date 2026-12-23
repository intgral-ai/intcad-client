//! The typed members each Work Item kind may carry.
//!
//! All four kinds share `Item`. A kind's own members live beside it in `item.extra` on disk.
//! These readers validate one kind's members; the setters write them back without disturbing
//! unknown members. A member that is present but cannot be interpreted is malformed, never
//! silently absent.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::{DeserializeOwned, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use super::format::Item;
use super::panel_definition::{MAX_VOLUME_MM3, canonical_project_path};

/// The longest envelope bound on one axis, in millimetres.
const MAX_ENVELOPE_MM: f64 = 1.0e6;
/// The most alternatives one decision may offer.
const MAX_ALTERNATIVES: usize = 16;

const REQUIREMENT_MEMBERS: [&str; 6] = ["state", "volume_limit", "envelope", "source", "proposed_by", "confirmed_by"];
const DECISION_MEMBERS: [&str; 2] = ["alternatives", "choice"];
const GOAL_MEMBERS: [&str; 3] = ["delivery_target", "design_path", "removed_requirements"];

/// Whether a requirement still waits for a person or already limits the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequirementState {
    /// An agent proposed it and a person has not confirmed it.
    Pending,
    /// The requirement limits the work. A file without a `state` member is a legacy confirmed one.
    Confirmed,
}

/// The measured bound a requirement places on a design.
#[derive(Clone, Debug, PartialEq)]
pub enum Constraint {
    /// A whole-design volume bound, stored as the existing `volume_limit` member.
    VolumeLimit { path: String, max_mm3: f64 },
    /// An axis-aligned bounding box, in millimetres, stored as `envelope`.
    Envelope { path: String, max_mm: [f64; 3] },
    /// No typed member: the app cannot measure the requirement.
    Manual,
}

/// Where a requirement came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Who or what stated the requirement.
    pub kind: SourceKind,
    /// The project file that contains it, when it came from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The location inside that file, such as a line or a heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<String>,
    /// The original words, when the source has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

/// The kind of source a requirement came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A person stated it.
    Person,
    /// A project file contains it.
    ProjectFile,
}

/// A requirement's typed membership.
#[derive(Clone, Debug, PartialEq)]
pub struct RequirementSpec {
    /// Whether a person has confirmed it.
    pub state: RequirementState,
    /// The bound it places, or `Manual` when it cannot be measured.
    pub constraint: Constraint,
    /// Where it came from.
    pub source: Option<Source>,
    /// Who proposed it.
    pub proposed_by: Option<String>,
    /// Who confirmed it.
    pub confirmed_by: Option<String>,
}

/// One candidate an unresolved decision offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alternative {
    /// The short id a choice names.
    pub id: String,
    /// The human-readable summary.
    pub title: String,
    /// The exact frozen candidate commit, when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<String>,
    /// The app's frozen review that produced this candidate, when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    /// What the alternative does and what evidence it has.
    pub note: String,
}

/// A person's waiver of named requirements for one exact candidate tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waiver {
    /// The exact tree the waiver covers.
    pub candidate_tree: String,
    /// The requirement ids the waiver covers.
    pub requirements: Vec<String>,
}

/// The answer a person gave in a decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The chosen alternative's id. Absent when the person declined every alternative: the
    /// decision is answered, nothing is excused, and the work goes on without any of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<String>,
    /// Who chose.
    pub by: String,
    /// Why they chose it.
    pub reason: String,
    /// The requirements this exact candidate is excused from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiver: Option<Waiver>,
}

/// A decision's typed membership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionSpec {
    /// The alternatives offered, at most 16.
    pub alternatives: Vec<Alternative>,
    /// The person's choice, absent while the decision is open.
    pub choice: Option<Choice>,
}

/// A goal's typed membership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalSpec {
    /// The branch a person chose for delivery, such as `refs/heads/main`.
    pub delivery_target: Option<String>,
    /// The design selected from the project inventory, relative to the project.
    pub design_path: Option<String>,
    /// Requirement ids a person removed from this goal. Each is a safe id and appears once.
    pub removed_requirements: Vec<String>,
}

/// Why a kind's typed members could not be read.
#[derive(Debug)]
pub enum KindError {
    /// A defined member is present but cannot be interpreted.
    Malformed {
        /// The on-disk member whose value is malformed.
        member: &'static str,
        /// What is wrong with the value.
        reason: String,
    },
    /// The definition names a different kind than the reader.
    WrongKind,
}

impl fmt::Display for KindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { member, reason } => write!(f, "`{member}` is malformed: {reason}"),
            Self::WrongKind => write!(f, "the Work Item has a different kind"),
        }
    }
}

impl std::error::Error for KindError {}

/// Read a requirement's typed members. A file with no `state` is a legacy confirmed requirement.
pub fn requirement(bytes: &[u8]) -> Result<RequirementSpec, KindError> {
    let document = parse_object(bytes)?;
    expect_kind(&document, "requirement")?;
    scan_duplicate_members(bytes, &REQUIREMENT_MEMBERS)?;

    let state = decode::<RequirementState>(&document, "state")?.unwrap_or(RequirementState::Confirmed);
    let volume_limit = decode::<VolumeLimitMember>(&document, "volume_limit")?;
    let envelope = decode::<EnvelopeMember>(&document, "envelope")?;
    let constraint = match (volume_limit, envelope) {
        (Some(limit), None) => Constraint::VolumeLimit { path: limit.path, max_mm3: limit.max_mm3 },
        (None, Some(envelope)) => Constraint::Envelope { path: envelope.path, max_mm: envelope.max_mm },
        (None, None) => Constraint::Manual,
        (Some(_), Some(_)) => {
            return Err(KindError::Malformed {
                member: "volume_limit",
                reason: "a requirement has either `volume_limit` or `envelope`, not both".into(),
            });
        }
    };
    validate_constraint(&constraint)?;

    let source = decode::<Source>(&document, "source")?;
    if let Some(path) = source.as_ref().and_then(|source| source.path.as_ref()) {
        validate_path(path, "source")?;
    }
    Ok(RequirementSpec {
        state,
        constraint,
        source,
        proposed_by: decode::<String>(&document, "proposed_by")?,
        confirmed_by: decode::<String>(&document, "confirmed_by")?,
    })
}

/// Whether a limit can be recorded: a canonical project path and bounds the app can measure
/// (finite, greater than zero, within the largest the Engine handles). It reads nothing, so
/// a caller can refuse an unusable limit before it writes anything.
pub fn validate_constraint(constraint: &Constraint) -> Result<(), KindError> {
    match constraint {
        Constraint::VolumeLimit { path, max_mm3 } => {
            validate_path(path, "volume_limit")?;
            require_bound(*max_mm3, MAX_VOLUME_MM3, "volume_limit", "max_mm3")
        }
        Constraint::Envelope { path, max_mm } => {
            validate_path(path, "envelope")?;
            max_mm.iter().try_for_each(|bound| require_bound(*bound, MAX_ENVELOPE_MM, "envelope", "max_mm"))
        }
        Constraint::Manual => Ok(()),
    }
}

/// Read a decision's typed members. An open decision has alternatives but no choice.
pub fn decision(bytes: &[u8]) -> Result<DecisionSpec, KindError> {
    let document = parse_object(bytes)?;
    expect_kind(&document, "decision")?;
    scan_duplicate_members(bytes, &DECISION_MEMBERS)?;

    let alternatives = decode::<Vec<Alternative>>(&document, "alternatives")?.unwrap_or_default();
    if alternatives.len() > MAX_ALTERNATIVES {
        return Err(KindError::Malformed {
            member: "alternatives",
            reason: format!("a decision offers at most {MAX_ALTERNATIVES} alternatives"),
        });
    }
    for alternative in &alternatives {
        if let Some(candidate) = &alternative.candidate && !is_commit_id(candidate) {
            return Err(KindError::Malformed {
                member: "alternatives",
                reason: format!("`candidate` must be 40 or 64 lowercase hexadecimal characters, not `{candidate}`"),
            });
        }
        if let Some(review) = &alternative.review
            && (review.is_empty() || crate::work_items::format::safe_id(review).is_err())
        {
            return Err(KindError::Malformed {
                member: "alternatives",
                reason: "`review` must be a safe frozen review id".into(),
            });
        }
    }
    let choice = decode::<Choice>(&document, "choice")?;
    if let Some(waiver) = choice.as_ref().and_then(|choice| choice.waiver.as_ref()) && !is_commit_id(&waiver.candidate_tree) {
        return Err(KindError::Malformed {
            member: "choice",
            reason: format!(
                "`candidate_tree` must be 40 or 64 lowercase hexadecimal characters, not `{}`",
                waiver.candidate_tree
            ),
        });
    }
    if choice.as_ref().is_some_and(|choice| choice.alternative.is_none() && choice.waiver.is_some()) {
        return Err(KindError::Malformed {
            member: "choice",
            reason: "an answer that takes no alternative cannot excuse a requirement".into(),
        });
    }
    Ok(DecisionSpec { alternatives, choice })
}

/// Read a goal's typed members. No `delivery_target` means the project's default branch.
pub fn goal(bytes: &[u8]) -> Result<GoalSpec, KindError> {
    let document = parse_object(bytes)?;
    expect_kind(&document, "goal")?;
    scan_duplicate_members(bytes, &GOAL_MEMBERS)?;

    let delivery_target = decode::<String>(&document, "delivery_target")?;
    if let Some(target) = &delivery_target && !valid_delivery_target(target) {
        return Err(KindError::Malformed {
            member: "delivery_target",
            reason: format!("`{target}` must name a branch under `refs/heads/`, outside `task/` and `work/`"),
        });
    }
    let design_path = decode::<String>(&document, "design_path")?;
    if let Some(path) = &design_path {
        validate_path(path, "design_path")?;
    }
    let removed_requirements = decode::<Vec<String>>(&document, "removed_requirements")?.unwrap_or_default();
    let mut removed_seen = BTreeSet::new();
    for id in &removed_requirements {
        if super::format::safe_id(id).is_err() {
            return Err(KindError::Malformed {
                member: "removed_requirements",
                reason: format!("`{id}` must be a safe Work Item id"),
            });
        }
        if !removed_seen.insert(id.as_str()) {
            return Err(KindError::Malformed {
                member: "removed_requirements",
                reason: format!("`{id}` appears more than once"),
            });
        }
    }
    Ok(GoalSpec { delivery_target, design_path, removed_requirements })
}

/// Write a requirement's typed members, removing the ones whose value is the default.
pub fn set_requirement(item: &mut Item, spec: &RequirementSpec) {
    match spec.state {
        RequirementState::Pending => {
            item.extra.insert("state".into(), json!("pending"));
        }
        RequirementState::Confirmed => {
            item.extra.remove("state");
        }
    }
    item.extra.remove("volume_limit");
    item.extra.remove("envelope");
    match &spec.constraint {
        Constraint::VolumeLimit { path, max_mm3 } => {
            item.extra.insert("volume_limit".into(), json!({"path": path, "max_mm3": max_mm3}));
        }
        Constraint::Envelope { path, max_mm } => {
            item.extra.insert("envelope".into(), json!({"path": path, "max_mm": max_mm}));
        }
        Constraint::Manual => {}
    }
    write_member(&mut item.extra, "source", spec.source.as_ref());
    write_string(&mut item.extra, "proposed_by", spec.proposed_by.as_deref());
    write_string(&mut item.extra, "confirmed_by", spec.confirmed_by.as_deref());
}

/// Write a decision's typed members, leaving an open decision without a `choice` member.
pub fn set_decision(item: &mut Item, spec: &DecisionSpec) {
    if spec.alternatives.is_empty() {
        item.extra.remove("alternatives");
    } else {
        item.extra.insert(
            "alternatives".into(),
            serde_json::to_value(&spec.alternatives).expect("an alternative serializes"),
        );
    }
    write_member(&mut item.extra, "choice", spec.choice.as_ref());
}

/// Write a goal's typed members, removing the default delivery target.
pub fn set_goal(item: &mut Item, spec: &GoalSpec) {
    write_string(&mut item.extra, "delivery_target", spec.delivery_target.as_deref());
    write_string(&mut item.extra, "design_path", spec.design_path.as_deref());
    set_goal_removed_requirements(item, &spec.removed_requirements);
}

/// Write only a goal's removed requirements, leaving its other members as they are. An empty
/// list removes the member.
pub fn set_goal_removed_requirements(item: &mut Item, removed: &[String]) {
    if removed.is_empty() {
        item.extra.remove("removed_requirements");
    } else {
        item.extra.insert(
            "removed_requirements".into(),
            serde_json::to_value(removed).expect("a goal's removed requirements serialize"),
        );
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeLimitMember {
    path: String,
    max_mm3: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnvelopeMember {
    path: String,
    max_mm: [f64; 3],
}

/// Parse the definition while keeping each top-level member's raw JSON, so strict typed decoding
/// sees nested members exactly as written and can refuse duplicate keys inside them.
fn parse_object(bytes: &[u8]) -> Result<BTreeMap<String, Box<RawValue>>, KindError> {
    serde_json::from_slice(bytes).map_err(|error| KindError::Malformed {
        member: "item",
        reason: error.to_string(),
    })
}

fn expect_kind(object: &BTreeMap<String, Box<RawValue>>, expected: &str) -> Result<(), KindError> {
    let kind = object
        .get("kind")
        .and_then(|raw| serde_json::from_str::<String>(raw.get()).ok());
    if kind.as_deref() == Some(expected) {
        Ok(())
    } else {
        Err(KindError::WrongKind)
    }
}

/// Refuse a known member that appears more than once in the raw object. `serde_json` keeps the
/// last duplicate silently, so the decoded value alone cannot prove which one was written.
fn scan_duplicate_members(bytes: &[u8], members: &'static [&'static str]) -> Result<(), KindError> {
    struct Scan {
        members: &'static [&'static str],
    }

    impl<'de> Visitor<'de> for Scan {
        type Value = Option<&'static str>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a Work Item definition object")
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut seen: Vec<&'static str> = Vec::new();
            let mut duplicate = None;
            while let Some(key) = map.next_key::<String>()? {
                if let Some(member) = self.members.iter().copied().find(|member| *member == key.as_str()) {
                    if seen.contains(&member) && duplicate.is_none() {
                        duplicate = Some(member);
                    }
                    seen.push(member);
                }
                map.next_value::<IgnoredAny>()?;
            }
            Ok(duplicate)
        }
    }

    let duplicate = serde_json::Deserializer::from_slice(bytes)
        .deserialize_map(Scan { members })
        .map_err(|error| KindError::Malformed {
            member: "item",
            reason: error.to_string(),
        })?;
    match duplicate {
        Some(member) => Err(KindError::Malformed {
            member,
            reason: "the member appears more than once".into(),
        }),
        None => Ok(()),
    }
}

/// Decode one known member from its raw JSON. A present `null` is malformed, not absence, and
/// serde's derive refuses duplicate keys inside the value before serialization can collapse them.
fn decode<T: DeserializeOwned>(object: &BTreeMap<String, Box<RawValue>>, member: &'static str) -> Result<Option<T>, KindError> {
    let Some(raw) = object.get(member) else {
        return Ok(None);
    };
    if matches!(serde_json::from_str::<Value>(raw.get()), Ok(Value::Null)) {
        return Err(KindError::Malformed {
            member,
            reason: "the member is null".into(),
        });
    }
    serde_json::from_str(raw.get())
        .map(Some)
        .map_err(|error| KindError::Malformed { member, reason: error.to_string() })
}

fn write_member<T: Serialize>(extra: &mut Map<String, Value>, member: &'static str, value: Option<&T>) {
    match value {
        Some(value) => {
            let value = serde_json::to_value(value).expect("a typed kind member serializes");
            extra.insert(member.into(), value);
        }
        None => {
            extra.remove(member);
        }
    }
}

fn write_string(extra: &mut Map<String, Value>, member: &'static str, value: Option<&str>) {
    match value {
        Some(value) => {
            extra.insert(member.into(), Value::String(value.into()));
        }
        None => {
            extra.remove(member);
        }
    }
}

fn validate_path(path: &str, member: &'static str) -> Result<(), KindError> {
    if canonical_project_path(path) {
        Ok(())
    } else {
        Err(KindError::Malformed {
            member,
            reason: format!("`{path}` is not a canonical project path"),
        })
    }
}

fn require_bound(value: f64, maximum: f64, member: &'static str, name: &str) -> Result<(), KindError> {
    if value.is_finite() && value > 0.0 && value <= maximum {
        Ok(())
    } else {
        Err(KindError::Malformed {
            member,
            reason: format!("`{name}` must be finite, greater than 0 and at most {maximum}"),
        })
    }
}

fn is_commit_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

pub fn valid_delivery_target(target: &str) -> bool {
    let Some(rest) = target.strip_prefix("refs/heads/") else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let mut components = rest.split('/');
    let first = components.next().unwrap_or_default();
    !matches!(first, "" | "." | ".." | "task" | "work")
        && components.all(|component| !matches!(component, "" | "." | ".."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::format::{self, Item};
    use serde_json::json;

    const ID: &str = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    const CANDIDATE: &str = "b";

    fn definition(kind: &str, extra: Value) -> Vec<u8> {
        let mut item = Item::new(ID.into(), kind, "Typed members".into());
        if let Value::Object(extra) = extra {
            item.extra = extra.into_iter().collect();
        }
        format::item_bytes(&item).unwrap()
    }

    fn raw_definition(kind: &str, members: &str) -> Vec<u8> {
        format!(
            r#"{{"v": 1, "id": "aa9994ea-90ae-44e2-ba69-2189ecab382d", "kind": "{kind}", "title": "Typed members"{members}}}"#
        )
        .into_bytes()
    }

    fn malformed(error: KindError) -> (&'static str, String) {
        match error {
            KindError::Malformed { member, reason } => (member, reason),
            KindError::WrongKind => panic!("expected a malformed member, got the wrong kind"),
        }
    }

    #[test]
    fn a_legacy_volume_requirement_reads_as_confirmed() {
        let bytes = definition(
            "requirement",
            json!({"volume_limit": {"path": "designs/Bracket.sc", "max_mm3": 25.0}}),
        );
        let spec = requirement(&bytes).unwrap();
        assert_eq!(spec.state, RequirementState::Confirmed);
        assert_eq!(
            spec.constraint,
            Constraint::VolumeLimit {
                path: "designs/Bracket.sc".into(),
                max_mm3: 25.0
            }
        );
        assert_eq!(spec.source, None);
        assert_eq!(spec.proposed_by, None);
        assert_eq!(spec.confirmed_by, None);
    }

    #[test]
    fn a_pending_envelope_requirement_round_trips() {
        let spec = RequirementSpec {
            state: RequirementState::Pending,
            constraint: Constraint::Envelope {
                path: "designs/Enclosure.sc".into(),
                max_mm: [120.0, 80.5, 60.0],
            },
            source: Some(Source {
                kind: SourceKind::ProjectFile,
                path: Some("requirements.md".into()),
                locator: Some("line 12".into()),
                quote: Some("fits inside the enclosure".into()),
            }),
            proposed_by: Some("agent claude for alice".into()),
            confirmed_by: None,
        };
        let mut item = Item::new(ID.into(), "requirement", "Fits the enclosure".into());
        set_requirement(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(requirement(&bytes).unwrap(), spec);
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(parsed.extra["state"], json!("pending"));
        assert_eq!(
            parsed.extra["envelope"],
            json!({"path": "designs/Enclosure.sc", "max_mm": [120.0, 80.5, 60.0]})
        );
        assert_eq!(
            parsed.extra["source"],
            json!({
                "kind": "project_file",
                "path": "requirements.md",
                "locator": "line 12",
                "quote": "fits inside the enclosure"
            })
        );
        assert!(parsed.extra.get("volume_limit").is_none());
    }

    #[test]
    fn two_constraints_are_malformed() {
        let bytes = definition(
            "requirement",
            json!({
                "volume_limit": {"path": "designs/Bracket.sc", "max_mm3": 25.0},
                "envelope": {"path": "designs/Bracket.sc", "max_mm": [10.0, 10.0, 10.0]}
            }),
        );
        assert_eq!(malformed(requirement(&bytes).unwrap_err()).0, "volume_limit");
    }

    #[test]
    fn a_duplicate_state_key_is_refused() {
        let bytes = br#"{
            "v": 1,
            "id": "aa9994ea-90ae-44e2-ba69-2189ecab382d",
            "kind": "requirement",
            "title": "Duplicate state",
            "state": "pending",
            "state": "confirmed"
        }"#;
        assert_eq!(malformed(requirement(bytes).unwrap_err()).0, "state");
    }

    #[test]
    fn a_wrong_shape_is_malformed_not_absent() {
        let bytes = definition("requirement", json!({"state": 3}));
        let (member, reason) = malformed(requirement(&bytes).unwrap_err());
        assert_eq!(member, "state");
        assert!(!reason.is_empty());
    }

    #[test]
    fn a_decision_with_a_waiver_round_trips() {
        let candidate = CANDIDATE.repeat(40);
        let tree = CANDIDATE.repeat(64);
        let spec = DecisionSpec {
            alternatives: vec![
                Alternative {
                    id: "a1".into(),
                    title: "Thin bracket".into(),
                    candidate: Some(candidate.clone()),
                    review: None,
                    note: "uses less material".into(),
                },
                Alternative {
                    id: "a2".into(),
                    title: "Thick bracket".into(),
                    candidate: None,
                    review: None,
                    note: "stronger".into(),
                },
            ],
            choice: Some(Choice {
                alternative: Some("a1".into()),
                by: "alice".into(),
                reason: "the goal only needs stiffness".into(),
                waiver: Some(Waiver {
                    candidate_tree: tree.clone(),
                    requirements: vec!["r1".into(), "r2".into()],
                }),
            }),
        };
        let mut item = Item::new(ID.into(), "decision", "Which bracket".into());
        set_decision(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(decision(&bytes).unwrap(), spec);
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(
            parsed.extra["alternatives"][0],
            json!({
                "id": "a1",
                "title": "Thin bracket",
                "candidate": candidate,
                "note": "uses less material"
            })
        );
        assert_eq!(
            parsed.extra["choice"]["waiver"],
            json!({"candidate_tree": tree, "requirements": ["r1", "r2"]})
        );
    }

    #[test]
    fn a_review_backed_alternative_round_trips_in_v1_and_an_old_reader_refuses_it() {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        #[allow(dead_code)]
        struct OldAlternative {
            id: String,
            title: String,
            #[serde(default)]
            candidate: Option<String>,
            note: String,
        }

        let candidate = CANDIDATE.repeat(40);
        let spec = DecisionSpec {
            alternatives: vec![Alternative {
                id: "a1".into(),
                title: "Reviewed candidate".into(),
                candidate: Some(candidate.clone()),
                review: Some("review-1".into()),
                note: "the app froze this candidate".into(),
            }],
            choice: None,
        };
        let mut item = Item::new(ID.into(), "decision", "Which bracket".into());
        set_decision(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(decision(&bytes).unwrap(), spec);
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(parsed.v, 1, "review stays in version 1");
        assert_eq!(
            parsed.extra["alternatives"][0]["review"],
            json!("review-1")
        );
        let old = serde_json::from_value::<OldAlternative>(
            parsed.extra["alternatives"][0].clone(),
        );
        assert!(
            old.is_err(),
            "an older alternative reader must refuse the unknown `review` member"
        );
    }

    #[test]
    fn an_unsafe_review_id_is_malformed() {
        let bytes = definition(
            "decision",
            json!({"alternatives": [{
                "id": "a1",
                "title": "Unsafe review",
                "candidate": CANDIDATE.repeat(40),
                "review": "../not-a-review",
                "note": ""
            }]}),
        );
        assert_eq!(malformed(decision(&bytes).unwrap_err()).0, "alternatives");
    }

    #[test]
    fn a_newer_version_with_a_review_is_refused_not_misread() {
        let bytes = format!(
            r#"{{"v": 2, "id": "{ID}", "kind": "decision", "title": "Future",
                "alternatives": [{{"id": "a1", "title": "Future", "candidate": "{}",
                    "review": "review-1", "note": ""}}]}}"#,
            CANDIDATE.repeat(40)
        );
        assert!(matches!(
            format::parse_item(bytes.as_bytes()),
            Err(format::FormatError::NewerVersion { .. })
        ));
    }

    #[test]
    fn a_goal_without_removed_requirements_reads_as_empty() {
        let bytes = definition("goal", json!({"delivery_target": "refs/heads/main"}));
        assert_eq!(
            goal(&bytes).unwrap(),
            GoalSpec {
                delivery_target: Some("refs/heads/main".into()),
                design_path: None,
                removed_requirements: Vec::new(),
            }
        );
    }

    #[test]
    fn a_goal_remembers_removed_requirements_and_omits_an_empty_list() {
        let spec = GoalSpec {
            delivery_target: Some("refs/heads/main".into()),
            design_path: Some("designs/Bracket.sc".into()),
            removed_requirements: vec!["reqa".into(), "reqb".into()],
        };
        let mut item = Item::new(ID.into(), "goal", "Ship the bracket".into());
        set_goal(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(goal(&bytes).unwrap(), spec);
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(parsed.extra["removed_requirements"], json!(["reqa", "reqb"]));

        let empty = GoalSpec { removed_requirements: Vec::new(), ..spec };
        set_goal(&mut item, &empty);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(goal(&bytes).unwrap(), empty);
        assert!(format::parse_item(&bytes).unwrap().extra.get("removed_requirements").is_none());
    }

    #[test]
    fn a_malformed_removed_requirements_member_is_reported() {
        for (value, needle) in [
            (json!("reqa"), "invalid type"),
            (json!(3), "invalid type"),
            (json!([3]), "invalid type"),
            (json!(["../escape"]), "safe Work Item id"),
            (json!(["reqa", "reqa"]), "more than once"),
            (Value::Null, "null"),
        ] {
            let bytes = definition("goal", json!({"removed_requirements": value}));
            let (member, reason) = malformed(goal(&bytes).unwrap_err());
            assert_eq!(member, "removed_requirements", "{value}");
            assert!(reason.contains(needle), "{value}: {reason}");
        }
        let duplicate = raw_definition(
            "goal",
            r#","removed_requirements": ["reqa"], "removed_requirements": ["reqb"]"#,
        );
        assert_eq!(malformed(goal(&duplicate).unwrap_err()).0, "removed_requirements");
    }

    #[test]
    fn a_goal_target_under_task_is_malformed() {
        for target in ["refs/heads/task/aa9994ea", "refs/heads/work/aa9994ea"] {
            let bytes = definition("goal", json!({"delivery_target": target}));
            assert_eq!(
                malformed(goal(&bytes).unwrap_err()).0,
                "delivery_target",
                "{target} must be refused"
            );
        }
        let bytes = definition("goal", json!({"delivery_target": "refs/heads/main"}));
        assert_eq!(
            goal(&bytes).unwrap(),
            GoalSpec {
                delivery_target: Some("refs/heads/main".into()),
                design_path: None,
                removed_requirements: Vec::new(),
            }
        );
    }

    #[test]
    fn unknown_members_survive_set_requirement() {
        let bytes = definition(
            "requirement",
            json!({
                "volume_limit": {"path": "designs/Old.sc", "max_mm3": 5.0},
                "future": {"nested": [1, 2, 3]}
            }),
        );
        let mut item = format::parse_item(&bytes).unwrap();
        let spec = RequirementSpec {
            state: RequirementState::Pending,
            constraint: Constraint::Manual,
            source: None,
            proposed_by: Some("bob".into()),
            confirmed_by: None,
        };
        set_requirement(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(parsed.extra["future"], json!({"nested": [1, 2, 3]}));
        assert_eq!(requirement(&bytes).unwrap(), spec);
        assert!(parsed.extra.get("volume_limit").is_none());
        assert_eq!(parsed.extra["proposed_by"], json!("bob"));
    }

    #[test]
    fn a_reader_refuses_another_kind() {
        let goal_bytes = definition("goal", json!({}));
        assert!(matches!(requirement(&goal_bytes), Err(KindError::WrongKind)));
        assert!(matches!(decision(&goal_bytes), Err(KindError::WrongKind)));
        let requirement_bytes = definition("requirement", json!({}));
        assert!(matches!(goal(&requirement_bytes), Err(KindError::WrongKind)));
        let decision_bytes = definition("decision", json!({}));
        assert!(matches!(requirement(&decision_bytes), Err(KindError::WrongKind)));
    }

    #[test]
    fn set_requirement_removes_default_members() {
        let mut item = Item::new(ID.into(), "requirement", "Confirmed".into());
        set_requirement(
            &mut item,
            &RequirementSpec {
                state: RequirementState::Pending,
                constraint: Constraint::Envelope {
                    path: "designs/Box.sc".into(),
                    max_mm: [1.0, 2.0, 3.0],
                },
                source: Some(Source {
                    kind: SourceKind::Person,
                    path: None,
                    locator: None,
                    quote: Some("make it small".into()),
                }),
                proposed_by: Some("alice".into()),
                confirmed_by: Some("alice".into()),
            },
        );
        set_requirement(
            &mut item,
            &RequirementSpec {
                state: RequirementState::Confirmed,
                constraint: Constraint::Manual,
                source: None,
                proposed_by: None,
                confirmed_by: None,
            },
        );
        assert!(item.extra.is_empty(), "{:?}", item.extra);
    }

    #[test]
    fn a_decision_is_bounded_to_sixteen_alternatives() {
        let alternatives = |count: usize| {
            (0..count)
                .map(|index| json!({"id": format!("a{index}"), "title": "Option", "note": ""}))
                .collect::<Vec<_>>()
        };
        let sixteen = definition("decision", json!({"alternatives": alternatives(16)}));
        assert_eq!(decision(&sixteen).unwrap().alternatives.len(), 16);
        let seventeen = definition("decision", json!({"alternatives": alternatives(17)}));
        assert_eq!(
            malformed(decision(&seventeen).unwrap_err()).0,
            "alternatives"
        );
    }

    #[test]
    fn measured_bounds_are_finite_positive_and_bounded() {
        for max_mm in [
            json!([0.0, 10.0, 10.0]),
            json!([-1.0, 10.0, 10.0]),
            json!([1.0e6 + 1.0, 10.0, 10.0]),
        ] {
            let bytes = definition(
                "requirement",
                json!({"envelope": {"path": "designs/Box.sc", "max_mm": max_mm}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "envelope",
                "{max_mm} must be refused"
            );
        }
        for max_mm3 in [0.0, -1.0, 1.0e12 + 1.0] {
            let bytes = definition(
                "requirement",
                json!({"volume_limit": {"path": "designs/Box.sc", "max_mm3": max_mm3}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "volume_limit",
                "{max_mm3} must be refused"
            );
        }
        let bytes = definition(
            "requirement",
            json!({"envelope": {"path": "designs/Box.sc", "max_mm": [1.0e6, 1.0, 1.0]}}),
        );
        assert!(requirement(&bytes).is_ok());
        let bytes = definition(
            "requirement",
            json!({"volume_limit": {"path": "designs/Box.sc", "max_mm3": 1.0e12}}),
        );
        assert!(requirement(&bytes).is_ok());
    }

    #[test]
    fn candidate_ids_are_exact_lowercase_hex() {
        for candidate in ["A".repeat(40), "b".repeat(39), "g".repeat(40), "c".repeat(41)] {
            let bytes = definition(
                "decision",
                json!({"alternatives": [{"id": "a1", "title": "T", "candidate": candidate, "note": ""}]}),
            );
            assert_eq!(
                malformed(decision(&bytes).unwrap_err()).0,
                "alternatives",
                "{candidate} must be refused"
            );
        }
        let bytes = definition(
            "decision",
            json!({"choice": {
                "alternative": "a1",
                "by": "alice",
                "reason": "because",
                "waiver": {"candidate_tree": "C".repeat(40), "requirements": []}
            }}),
        );
        assert_eq!(malformed(decision(&bytes).unwrap_err()).0, "choice");
    }

    #[test]
    fn an_answer_that_takes_no_alternative_has_no_alternative_member() {
        let bytes = definition("decision", json!({"choice": {"by": "alice", "reason": ""}}));
        let spec = decision(&bytes).unwrap();
        let choice = spec.choice.clone().expect("the answer is read");
        assert_eq!(choice.alternative, None);
        assert_eq!(choice.waiver, None);

        let mut item = format::parse_item(&bytes).unwrap();
        set_decision(&mut item, &spec);
        assert_eq!(item.extra["choice"], json!({"by": "alice", "reason": ""}));
    }

    #[test]
    fn an_answer_that_takes_no_alternative_cannot_excuse_a_requirement() {
        let bytes = definition(
            "decision",
            json!({"choice": {
                "by": "alice",
                "reason": "none of them",
                "waiver": {"candidate_tree": CANDIDATE.repeat(40), "requirements": ["r1"]}
            }}),
        );
        let (member, reason) = malformed(decision(&bytes).unwrap_err());
        assert_eq!(member, "choice");
        assert_eq!(reason, "an answer that takes no alternative cannot excuse a requirement");
    }

    #[test]
    fn a_constraint_path_is_a_canonical_project_path() {
        for path in ["", "/designs/Box.sc", "../Box.sc", "designs//Box.sc", "C:/Box.sc", "designs/./Box.sc"] {
            let bytes = definition(
                "requirement",
                json!({"envelope": {"path": path, "max_mm": [1.0, 1.0, 1.0]}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "envelope",
                "{path:?} must be refused"
            );
        }
        let bytes = definition(
            "requirement",
            json!({"volume_limit": {"path": "designs//Box.sc", "max_mm3": 1.0}}),
        );
        assert_eq!(
            malformed(requirement(&bytes).unwrap_err()).0,
            "volume_limit"
        );
    }

    #[test]
    fn a_nested_duplicate_key_is_refused() {
        let duplicate_path = r#","volume_limit": {"path": "../bad", "path": "designs/Ok.sc", "max_mm3": 1.0}"#;
        assert_eq!(
            malformed(requirement(&raw_definition("requirement", duplicate_path)).unwrap_err()).0,
            "volume_limit"
        );

        let duplicate_max_mm =
            r#","envelope": {"path": "designs/Ok.sc", "max_mm": [0.0, 0.0, 0.0], "max_mm": [1.0, 2.0, 3.0]}"#;
        assert_eq!(
            malformed(requirement(&raw_definition("requirement", duplicate_max_mm)).unwrap_err()).0,
            "envelope"
        );

        let candidate = CANDIDATE.repeat(40);
        let duplicate_candidate = format!(
            r#","alternatives": [{{"id": "a1", "title": "T", "candidate": "{}", "candidate": "{candidate}", "note": ""}}]"#,
            "g".repeat(40)
        );
        assert_eq!(
            malformed(decision(&raw_definition("decision", &duplicate_candidate)).unwrap_err()).0,
            "alternatives"
        );

        let tree = CANDIDATE.repeat(64);
        let duplicate_tree = format!(
            r#","choice": {{"alternative": "a1", "by": "alice", "reason": "because", "waiver": {{"candidate_tree": "{}", "candidate_tree": "{tree}", "requirements": []}}}}"#,
            "g".repeat(40)
        );
        assert_eq!(
            malformed(decision(&raw_definition("decision", &duplicate_tree)).unwrap_err()).0,
            "choice"
        );
    }

    #[test]
    fn a_delivery_target_with_an_empty_or_dot_component_is_malformed() {
        for target in [
            "refs/heads/",
            "refs/heads//main",
            "refs/heads/main/",
            "refs/heads/./main",
            "refs/heads/main/..",
            "refs/heads/task",
            "refs/heads/work/branch",
        ] {
            let bytes = definition("goal", json!({"delivery_target": target}));
            assert_eq!(
                malformed(goal(&bytes).unwrap_err()).0,
                "delivery_target",
                "{target} must be refused"
            );
        }
        for target in ["refs/heads/main", "refs/heads/release/1.0"] {
            let bytes = definition("goal", json!({"delivery_target": target}));
            assert_eq!(goal(&bytes).unwrap().delivery_target.as_deref(), Some(target));
        }
    }

    #[test]
    fn a_source_path_must_be_canonical() {
        for path in ["", "/requirements.md", "../requirements.md", "docs//requirements.md", "C:/requirements.md", "docs/./requirements.md"] {
            let bytes = definition(
                "requirement",
                json!({"source": {"kind": "project_file", "path": path}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "source",
                "{path:?} must be refused"
            );
        }
        let bytes = definition(
            "requirement",
            json!({"source": {"kind": "project_file", "path": "docs/requirements.md"}}),
        );
        assert_eq!(
            requirement(&bytes).unwrap().source.unwrap().path.as_deref(),
            Some("docs/requirements.md")
        );
        let bytes = definition(
            "requirement",
            json!({"source": {"kind": "person"}}),
        );
        assert!(requirement(&bytes).unwrap().source.unwrap().path.is_none());
    }
}
