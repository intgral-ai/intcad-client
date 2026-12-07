//! Checks: pinned inputs, measured values, uncovered conditions, and mass limits.
//!
//! A check applies only to the exact dependency blobs, requirement revisions, selection and
//! method it recorded. A comment does not invalidate it; changing any input does. An imported or
//! assistant-asserted number is not a measurement, and an unknown mass is never a pass.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::action::{self, ActionError};
use super::format::{self, Event};
use super::git::{Git, GitError};

/// One pinned model, assembly, material or resource path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pin {
    pub path: String,
    pub blob: String,
}

/// One requirement definition at the revision the check used.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RequirementPin {
    pub id: String,
    pub blob: String,
}

/// Everything that decides whether a check applies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    #[serde(default)]
    pub paths: Vec<Pin>,
    #[serde(default)]
    pub requirements: Vec<RequirementPin>,
    #[serde(default)]
    pub selection: Value,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub units: String,
}

/// What a check concluded, kept separate from the person who reviewed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    /// The measured value meets the limit.
    Pass,
    /// The measured value misses the limit.
    Miss,
    /// An input is missing or the condition is unsupported; there is no number.
    NotChecked,
    /// A person, or a named check, must decide; the app has no passing number.
    Manual,
}

/// One recorded check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub inputs: Inputs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<f64>,
    #[serde(default)]
    pub uncovered: Vec<String>,
    pub result: CheckResult,
}

/// Why a check could not be recorded.
#[derive(Debug)]
pub enum CheckError {
    Git(GitError),
    Action(ActionError),
    Format(String),
    /// The item does not have a local task branch.
    Missing(String),
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Git(error) => write!(f, "{error}"),
            Self::Action(error) => write!(f, "{error}"),
            Self::Format(message) | Self::Missing(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CheckError {}

impl From<GitError> for CheckError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<ActionError> for CheckError {
    fn from(error: ActionError) -> Self {
        Self::Action(error)
    }
}

/// Record a caller's report separately from measured or verified evidence.
/// Neither matching pins nor the reported actor establish who ran a check.
pub fn record_report(
    root: &Path,
    item: &str,
    actor: &str,
    check: &Check,
    action: Option<&str>,
) -> Result<super::store::Commit, CheckError> {
    format::safe_id(item).map_err(|error| CheckError::Format(error.to_string()))?;
    let git = Git::open(root)?;
    let ref_name = format!("refs/heads/task/{item}");
    let Some(tip) = git.ref_target(&ref_name)? else {
        return Err(CheckError::Missing(format!("`{ref_name}` does not exist")));
    };
    let id = match action {
        Some(action) => {
            format::safe_id(action).map_err(|error| CheckError::Format(error.to_string()))?;
            action.to_string()
        }
        None => format::new_id(),
    };
    let path = format::Item::event_path(item, &id);
    if action.is_some() && git.blob(&tip, &path)?.is_some() {
        return Ok(super::store::Commit {
            ref_name,
            commit: tip.clone(),
            tree: git.commit_tree(&tip)?,
            recorded: false,
        });
    }
    let mut event = Event::new("check_report", actor.into(), None);
    let mut extra = Map::new();
    extra.insert(
        "check".into(),
        serde_json::to_value(check).map_err(|error| CheckError::Format(error.to_string()))?,
    );
    event.extra = extra;
    let bytes =
        format::event_bytes(&event).map_err(|error| CheckError::Format(error.to_string()))?;
    let committed = action::commit_on_ref(
        &git,
        &ref_name,
        None,
        &[(path, Some(bytes))],
        &format!("Work Items: record a check report on {item}\n"),
        false,
    )?;
    Ok(super::store::Commit {
        ref_name,
        commit: committed.commit,
        tree: committed.tree,
        recorded: committed.recorded,
    })
}

/// Pin the named paths as they are at `revision` (normally the reviewed commit). A missing file
/// is an error, not an empty pin: an absent input cannot silently pass.
pub fn pin_paths(root: &Path, revision: &str, paths: &[String]) -> Result<Vec<Pin>, CheckError> {
    Ok(pin_inputs(root, revision, paths, &[])?.0)
}

/// Pin regular dependency files and requirement definitions from one immutable commit.
pub fn pin_inputs(
    root: &Path,
    revision: &str,
    paths: &[String],
    requirements: &[String],
) -> Result<(Vec<Pin>, Vec<RequirementPin>), CheckError> {
    pin_inputs_after_resolve(root, revision, paths, requirements, || Ok(()))
}

fn pin_inputs_after_resolve(
    root: &Path,
    revision: &str,
    paths: &[String],
    requirements: &[String],
    after_resolve: impl FnOnce() -> Result<(), CheckError>,
) -> Result<(Vec<Pin>, Vec<RequirementPin>), CheckError> {
    if revision.is_empty() || revision.starts_with('-') {
        return Err(CheckError::Format("expected a check revision, not a Git option".into()));
    }
    let git = Git::open(root)?.without_replacements();
    let tip = git.resolve(&format!("{revision}^{{commit}}"))?;
    after_resolve()?;
    let regular_blob = |path: &str| -> Result<String, CheckError> {
        action::safe_path(path)?;
        if path.contains(':') || path.split('/').any(|component| matches!(component, "" | "." | "..")) {
            return Err(CheckError::Format(format!("`{path}` is not a canonical project path")));
        }
        let Some((mode, blob)) = git.tree_entry(&tip, path)? else {
            return Err(CheckError::Missing(format!("`{path}` does not exist at `{tip}`")));
        };
        if !matches!(mode.as_str(), "100644" | "100755") {
            return Err(CheckError::Format(format!("`{path}` is not a regular file at `{tip}`")));
        }
        Ok(blob)
    };
    let mut pins = paths.iter().map(|path| Ok(Pin { path: path.clone(), blob: regular_blob(path)? }))
        .collect::<Result<Vec<_>, CheckError>>()?;
    pins.sort_unstable();
    pins.dedup();
    let mut requirement_pins = Vec::with_capacity(requirements.len());
    for id in requirements {
        format::safe_id(id).map_err(|error| CheckError::Format(error.to_string()))?;
        let path = format::Item::path(id);
        let blob = regular_blob(&path)?;
        let bytes = git.output(&["cat-file", "blob", &blob])?;
        if !bytes.status.success() {
            return Err(CheckError::Missing(format!("missing requirement blob `{blob}` for `{id}`")));
        }
        let definition = format::parse_item(&bytes.stdout).map_err(|error| CheckError::Format(error.to_string()))?;
        if definition.kind != "requirement" || definition.id != *id {
            return Err(CheckError::Format(format!("`{id}` is not the matching requirement at `{tip}`")));
        }
        requirement_pins.push(RequirementPin { id: id.clone(), blob });
    }
    requirement_pins.sort_unstable();
    requirement_pins.dedup();
    Ok((pins, requirement_pins))
}

/// Whether a recorded check still applies to the current inputs. Matching inputs establish
/// applicability; they do not establish that the value came from a trusted executor.
pub fn applies(recorded: &Inputs, current: &Inputs) -> bool {
    stale_reasons(recorded, current).is_empty()
}

fn same_pins<T: Ord>(left: &[T], right: &[T]) -> bool {
    let mut left: Vec<_> = left.iter().collect();
    let mut right: Vec<_> = right.iter().collect();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}

/// The parts of current inputs that a recorded check no longer covers.
pub fn stale_reasons(recorded: &Inputs, current: &Inputs) -> Vec<String> {
    let mut reasons = Vec::new();
    if !same_pins(&recorded.paths, &current.paths) {
        reasons.push("model or dependency blobs changed".into());
    }
    if !same_pins(&recorded.requirements, &current.requirements) {
        reasons.push("requirement revisions changed".into());
    }
    if recorded.selection != current.selection {
        reasons.push("the selected faces, instances or configuration changed".into());
    }
    if recorded.method != current.method || recorded.version != current.version {
        reasons.push("the check method or version changed".into());
    }
    if recorded.units != current.units {
        reasons.push("the units changed".into());
    }
    reasons
}

/// How a mass limit may be judged.
#[derive(Clone, Debug, PartialEq)]
pub enum Mass {
    /// No material or density result: there is no number.
    Unknown,
    /// A legacy assumed density: not a measured pass or miss.
    Assumed(f64),
    /// A value the app measured on the pinned design.
    Measured(f64),
    /// A bought part's declared unit mass; it counts as measured only after a person confirms it.
    Declared { mass: f64, confirmed: bool },
}

/// The outcome of comparing a mass to a limit.
#[derive(Clone, Debug, PartialEq)]
pub enum MassOutcome {
    /// An input is missing or unsupported; do not record a pass or a miss.
    NotChecked(String),
    /// A measured value that passes or misses.
    Measured { pass: bool, mass: f64 },
    /// A confirmed declaration; the comparison says that it includes declared mass.
    IncludesDeclared { pass: bool, mass: f64 },
    /// The declaration needs a person's confirmation before it can count.
    NeedsConfirmation { mass: f64 },
}

/// Compare a mass limit with the available status. Missing inputs take precedence over a
/// declaration, and an assumed density never produces a pass or a miss.
pub fn mass_outcome(limit: f64, mass: &Mass) -> MassOutcome {
    let valid = |number: f64| number.is_finite() && number >= 0.0;
    if !valid(limit) {
        return MassOutcome::NotChecked("invalid mass limit".into());
    }
    if matches!(mass, Mass::Measured(mass) | Mass::Declared { mass, .. } if !valid(*mass)) {
        return MassOutcome::NotChecked("invalid mass value".into());
    }
    match mass {
        Mass::Unknown => MassOutcome::NotChecked("material or mass missing".into()),
        Mass::Assumed(value) => MassOutcome::NotChecked(format!(
            "legacy assumed density {value}; not a measured value"
        )),
        Mass::Measured(value) => MassOutcome::Measured {
            pass: *value <= limit,
            mass: *value,
        },
        Mass::Declared {
            mass,
            confirmed: false,
        } => MassOutcome::NeedsConfirmation { mass: *mass },
        Mass::Declared {
            mass,
            confirmed: true,
        } => MassOutcome::IncludesDeclared {
            pass: *mass <= limit,
            mass: *mass,
        },
    }
}

/// The whole-design or subassembly outcome: any missing required input wins over a declaration.
pub fn mass_outcome_with_inputs(limit: f64, mass: &Mass, missing_inputs: &[String]) -> MassOutcome {
    if !missing_inputs.is_empty() {
        return MassOutcome::NotChecked(format!("missing inputs: {}", missing_inputs.join(", ")));
    }
    mass_outcome(limit, mass)
}

/// A recorded receipt for a human review of the exact check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub check: String,
    pub decision: String,
    #[serde(default)]
    pub inputs: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(path: &str, blob: &str) -> Pin {
        Pin {
            path: path.into(),
            blob: blob.into(),
        }
    }

    #[test]
    fn a_comment_keeps_applicability_and_a_model_change_removes_it() {
        let recorded = Inputs {
            paths: vec![pin("bracket.sc", "b1")],
            requirements: vec![],
            selection: Value::Null,
            method: "measure".into(),
            version: "1".into(),
            units: "mm".into(),
        };
        let same = recorded.clone();
        assert!(applies(&recorded, &same));
        let changed = Inputs {
            paths: vec![pin("bracket.sc", "b2")],
            ..same.clone()
        };
        assert!(!applies(&recorded, &changed));
        assert!(
            stale_reasons(&recorded, &changed)
                .iter()
                .any(|reason| reason.contains("blobs"))
        );
    }

    #[test]
    fn sorted_paths_and_requirements_are_the_same_inputs() {
        let a = Inputs {
            paths: vec![pin("a.sc", "1"), pin("b.sc", "2")],
            requirements: vec![
                RequirementPin {
                    id: "r1".into(),
                    blob: "x".into(),
                },
                RequirementPin {
                    id: "r2".into(),
                    blob: "y".into(),
                },
            ],
            selection: Value::Null,
            method: "measure".into(),
            version: "1".into(),
            units: "mm".into(),
        };
        let mut b = a.clone();
        b.paths.reverse();
        b.requirements.reverse();
        assert!(applies(&a, &b));
        assert!(stale_reasons(&a, &b).is_empty(), "applicability and the explanation must agree");
    }

    #[test]
    fn an_unknown_or_assumed_mass_is_never_a_pass() {
        assert!(matches!(
            mass_outcome(50.0, &Mass::Unknown),
            MassOutcome::NotChecked(_)
        ));
        assert!(matches!(
            mass_outcome(50.0, &Mass::Assumed(10.0)),
            MassOutcome::NotChecked(_)
        ));
    }

    #[test]
    fn a_declared_mass_needs_confirmation_and_says_so() {
        assert_eq!(
            mass_outcome(
                50.0,
                &Mass::Declared {
                    mass: 10.0,
                    confirmed: false
                }
            ),
            MassOutcome::NeedsConfirmation { mass: 10.0 }
        );
        assert_eq!(
            mass_outcome(
                50.0,
                &Mass::Declared {
                    mass: 10.0,
                    confirmed: true
                }
            ),
            MassOutcome::IncludesDeclared {
                pass: true,
                mass: 10.0
            }
        );
    }

    #[test]
    fn a_missing_input_wins_over_a_declaration() {
        let outcome = mass_outcome_with_inputs(
            50.0,
            &Mass::Declared {
                mass: 1.0,
                confirmed: true,
            },
            &["material".into()],
        );
        assert!(
            matches!(outcome, MassOutcome::NotChecked(message) if message.contains("material"))
        );
    }

    #[test]
    fn pinned_paths_are_the_blobs_at_the_named_revision() {
        let temp = std::env::temp_dir().join(format!("intcad-check-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&temp).args(args).env("LC_ALL", "C").output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        };
        run(&["init", "-q", "-b", "main", "."]); run(&["config", "user.name", "T"]); run(&["config", "user.email", "t@e"]);
        std::fs::write(temp.join("a.sc"), b"v1").unwrap(); run(&["add", "a.sc"]); run(&["commit", "-q", "-m", "one"]);
        let first = super::super::git::Git::open(&temp).unwrap().resolve("HEAD").unwrap();
        std::fs::write(temp.join("a.sc"), b"v2").unwrap(); run(&["add", "a.sc"]); run(&["commit", "-q", "-m", "two"]);
        let pins = pin_paths(&temp, &first, &["a.sc".into()]).unwrap();
        let pins2 = pin_paths(&temp, "HEAD", &["a.sc".into()]).unwrap();
        assert_ne!(pins[0].blob, pins2[0].blob, "the revision decides the pin");
        assert!(pin_paths(&temp, &first, &["missing.sc".into()]).is_err());
        let git = Git::open(&temp).unwrap();
        let latest = git.resolve("HEAD").unwrap();
        git.text(&["update-ref", "refs/heads/check-inputs", &first]).unwrap();
        let (moved, _) = pin_inputs_after_resolve(&temp, "refs/heads/check-inputs", &["a.sc".into()], &[], || {
            git.text(&["update-ref", "refs/heads/check-inputs", &latest, &first])?;
            Ok(())
        }).unwrap();
        assert_eq!(moved, pins, "lookup must not resolve the now-moved ref again");
        assert_eq!(git.resolve("refs/heads/check-inputs").unwrap(), latest);
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn a_measured_miss_stays_a_miss() {
        assert_eq!(
            mass_outcome(5.0, &Mass::Measured(7.5)),
            MassOutcome::Measured {
                pass: false,
                mass: 7.5
            }
        );
    }

    #[test]
    fn invalid_mass_or_limit_is_never_a_pass_or_miss() {
        for mass in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(mass_outcome(50.0, &Mass::Measured(mass)), MassOutcome::NotChecked(_)));
            assert!(matches!(mass_outcome(50.0, &Mass::Declared { mass, confirmed: true }), MassOutcome::NotChecked(_)));
        }
        for limit in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(mass_outcome(limit, &Mass::Measured(10.0)), MassOutcome::NotChecked(_)));
        }
    }
}
