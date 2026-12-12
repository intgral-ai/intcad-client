//! The evidence gate: whether a goal may be closed or delivered.
//!
//! This module is the app's own answer, not a caller's report. It reads committed bytes from an
//! exact-local repository, measures the exact candidate with the app's checks, and accepts a
//! requirement only when the candidate carries the newest definition a person confirmed on the
//! requirement's own branch. A miss or an uncovered condition becomes a pass only through a
//! person's waiver for that exact candidate tree. The gate never reads `check_report` events.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::check::{self, Check, CheckError, CheckResult};
use super::format::{self, Item};
use super::git::{Git, GitError};
use super::kinds::{self, RequirementState};
use super::policy::GateSummary;
use super::store;

/// The longest path-limited history a requirement or a decision choice may have.
const MAX_HISTORY: usize = 1024;

/// What the gate found for one requirement of the goal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequirementVerdict {
    /// The app measured the candidate and it meets the requirement.
    Pass,
    /// A person waived the requirement for this exact candidate tree.
    Waived { decision: String },
    /// The app measured the candidate and it misses the requirement.
    Miss,
    /// The app could not check the condition, or the condition has no measurement.
    Uncovered(String),
    /// The candidate carries an unconfirmed requirement; it is not a constraint yet.
    Pending,
    /// The candidate does not carry the requirement definition at all.
    NotInCandidate,
    /// The definition cannot be trusted: unreadable, malformed, shadowed or agent-written.
    Malformed(String),
}

/// The gate's complete finding for one goal and one exact candidate commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GateReport {
    /// The exact commit that was evaluated.
    pub candidate: String,
    /// Its exact tree, which is what a waiver records.
    pub candidate_tree: String,
    /// Every requirement of the goal, in the goal's link order.
    pub requirements: Vec<(String, RequirementVerdict, Option<Check>)>,
    /// Child tickets whose task tip is not an ancestor of the candidate.
    pub unintegrated_tickets: Vec<String>,
    /// Unresolved decisions that name the goal, its tickets or its requirements.
    pub open_decisions: Vec<String>,
    /// Local task refs whose item definition is missing or is not a regular file.
    pub unreadable_items: Vec<String>,
    /// Requirements the candidate carries that a person confirmed.
    pub confirmed_requirements: usize,
    /// Every non-pending requirement passes or is waived, all tickets are integrated, no
    /// decision is open and no item definition is unreadable.
    pub satisfied: bool,
}

/// One local task ref and the definition read from its tip in the single enumeration.
struct LocalTask {
    id: String,
    tip: String,
    /// The tip blob, or `None` when the item file is missing or not a regular file.
    blob: Option<String>,
    /// The tip bytes, when the item file is a readable regular file.
    bytes: Option<Vec<u8>>,
    /// The parsed definition, when it parses and its id matches the ref.
    item: Option<Item>,
}

impl LocalTask {
    fn unreadable(&self) -> bool {
        self.blob.is_none()
    }
}

/// Evaluate one goal at one exact candidate commit.
///
/// The caller's handle is only a location: every read and measurement uses a fresh exact-local
/// handle, so a partial clone or a missing object is an error rather than a pass. A failure to
/// measure one requirement (an unsupported design, a missing input) is reported as
/// [`RequirementVerdict::Uncovered`] and can still be waived for the exact candidate tree.
pub fn evaluate(git: &Git, goal: &str, candidate: &str) -> Result<GateReport, CheckError> {
    format::safe_id(goal).map_err(|error| CheckError::Format(error.to_string()))?;
    let git = check::open_local_evidence(git.root())?;
    let candidate = check::exact_commit(&git, candidate)?;
    let candidate_tree = git.commit_tree(&candidate)?;
    let (candidate_goal, _) = read_goal(&git, &candidate, goal)?;

    // One enumeration serves every scan below: tickets, decisions, waivers, unreadable items
    // and the requirement provenance checks.
    let tasks = local_tasks(&git)?;
    let Some(goal_task) = tasks.iter().find(|task| task.id == goal) else {
        return Err(CheckError::Missing(format!(
            "`refs/heads/task/{goal}` does not exist; the goal has no branch to verify"
        )));
    };
    let Some(tip_goal) = &goal_task.item else {
        return Err(CheckError::Format(
            "the goal branch definition cannot be read".into(),
        ));
    };
    if tip_goal.kind != "goal" {
        return Err(CheckError::Format(format!(
            "`{goal}` is not a goal at its branch tip"
        )));
    }
    if !is_ancestor(&git, &goal_task.tip, &candidate)? {
        return Err(CheckError::Format(
            "the candidate is not on the goal branch".into(),
        ));
    }

    let candidate_requires = requires(&candidate_goal);
    let tip_requires = requires_set(tip_goal);
    let unreadable_items: Vec<String> = tasks
        .iter()
        .filter(|task| task.unreadable())
        .map(|task| task.id.clone())
        .collect();

    let (ticket_ids, unintegrated_tickets) = child_tickets(&git, &tasks, goal, &candidate)?;
    let mut decision_ids = BTreeSet::from([goal.to_string()]);
    decision_ids.extend(ticket_ids);
    decision_ids.extend(candidate_requires.iter().cloned());
    decision_ids.extend(tip_requires.iter().cloned());
    let open_decisions = open_decisions(&tasks, &decision_ids);
    let waivers = candidate_waivers(&git, &tasks, &candidate_tree)?;

    let mut requirements = Vec::new();
    let present: BTreeSet<&str> = candidate_requires.iter().map(String::as_str).collect();
    for requirement in &candidate_requires {
        let (verdict, check) =
            requirement_verdict(&git, &candidate, goal, requirement, &tasks, &waivers)?;
        requirements.push((requirement.clone(), verdict, check));
    }
    for dropped in tip_requires
        .iter()
        .filter(|id| !present.contains(id.as_str()))
    {
        requirements.push((
            dropped.clone(),
            RequirementVerdict::Malformed("the candidate drops a requirement of the goal".into()),
            None,
        ));
    }

    let confirmed_requirements = requirements
        .iter()
        .filter(|(_, verdict, _)| {
            matches!(
                verdict,
                RequirementVerdict::Pass
                    | RequirementVerdict::Waived { .. }
                    | RequirementVerdict::Miss
                    | RequirementVerdict::Uncovered(_)
            )
        })
        .count();
    let satisfied = requirements.iter().all(|(_, verdict, _)| {
        matches!(
            verdict,
            RequirementVerdict::Pass
                | RequirementVerdict::Waived { .. }
                | RequirementVerdict::Pending
        )
    }) && unintegrated_tickets.is_empty()
        && open_decisions.is_empty()
        && unreadable_items.is_empty();

    Ok(GateReport {
        candidate,
        candidate_tree,
        requirements,
        unintegrated_tickets,
        open_decisions,
        unreadable_items,
        confirmed_requirements,
        satisfied,
    })
}

impl GateReport {
    /// What the policy needs to allow or refuse closure and delivery.
    pub fn summary(&self) -> GateSummary {
        GateSummary {
            satisfied: self.satisfied,
            confirmed_requirements: self.confirmed_requirements,
        }
    }

    /// One lowercase fragment for each blocking fact, plus the informational fragment an agent
    /// needs when the goal carries no confirmed requirement.
    pub fn reasons(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        for (id, verdict, _) in &self.requirements {
            match verdict {
                RequirementVerdict::Miss => {
                    reasons.push(format!("requirement {id} misses its limit"));
                }
                RequirementVerdict::Uncovered(text) => {
                    reasons.push(format!("requirement {id} is not covered: {text}"));
                }
                RequirementVerdict::NotInCandidate => {
                    reasons.push(format!("requirement {id} is not in the candidate"));
                }
                RequirementVerdict::Malformed(text) => {
                    reasons.push(format!("requirement {id} is malformed: {text}"));
                }
                RequirementVerdict::Pass
                | RequirementVerdict::Waived { .. }
                | RequirementVerdict::Pending => {}
            }
        }
        for id in &self.unintegrated_tickets {
            reasons.push(format!("ticket {id} is not integrated"));
        }
        for id in &self.open_decisions {
            reasons.push(format!("decision {id} is open"));
        }
        for id in &self.unreadable_items {
            reasons.push(format!("work item {id} cannot be read"));
        }
        if self.confirmed_requirements == 0 {
            reasons.push("the goal has no confirmed requirement".into());
        }
        reasons
    }
}

fn read_goal(git: &Git, revision: &str, goal: &str) -> Result<(Item, Vec<u8>), CheckError> {
    let (item, bytes) = check::read_definition_at(git, revision, goal)?;
    if item.kind != "goal" {
        return Err(CheckError::Format(format!(
            "`{goal}` is not a goal at `{revision}`"
        )));
    }
    Ok((item, bytes))
}

/// Every local task ref, read exactly once. A missing or non-regular item file is kept as an
/// unreadable entry rather than silently skipped.
fn local_tasks(git: &Git) -> Result<Vec<LocalTask>, CheckError> {
    let mut tasks = Vec::new();
    for (ref_name, tip) in git.refs(&["refs/heads/task"])? {
        let Some((store::Source::Local, id)) = store::task_ref_parts(&ref_name) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let path = Item::path(&id);
        let Some((mode, blob)) = git.tree_entry(&tip, &path)? else {
            tasks.push(LocalTask {
                id,
                tip,
                blob: None,
                bytes: None,
                item: None,
            });
            continue;
        };
        if !matches!(mode.as_str(), "100644" | "100755") {
            tasks.push(LocalTask {
                id,
                tip,
                blob: None,
                bytes: None,
                item: None,
            });
            continue;
        }
        let bytes = check::read_object(git, &blob)?;
        let item = match format::parse_item(&bytes) {
            Ok(item) if item.id == id => Some(item),
            _ => None,
        };
        tasks.push(LocalTask {
            id,
            tip,
            blob: Some(blob),
            bytes: Some(bytes),
            item,
        });
    }
    Ok(tasks)
}

fn requires(item: &Item) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for link in item.links.iter().filter(|link| link.rel == "requires") {
        if seen.insert(link.id.clone()) {
            ids.push(link.id.clone());
        }
    }
    ids
}

fn requires_set(item: &Item) -> BTreeSet<String> {
    item.links
        .iter()
        .filter(|link| link.rel == "requires")
        .map(|link| link.id.clone())
        .collect()
}

fn is_ancestor(git: &Git, ancestor: &str, descendant: &str) -> Result<bool, CheckError> {
    let output = git.output(&["merge-base", "--is-ancestor", ancestor, descendant])?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(CheckError::Git(GitError::Repository(
            "could not compare a commit with the candidate".into(),
        ))),
    }
}

/// Every local ticket whose definition belongs to this goal, and those whose tip is not part of
/// the candidate. A ticket whose bytes cannot be read but that mentions the goal is still listed:
/// an unreadable child must not disappear from the gate.
fn child_tickets(
    git: &Git,
    tasks: &[LocalTask],
    goal: &str,
    candidate: &str,
) -> Result<(BTreeSet<String>, Vec<String>), CheckError> {
    let mut tickets = BTreeSet::new();
    let mut unintegrated = Vec::new();
    for task in tasks {
        if task.id == goal || task.unreadable() {
            continue;
        }
        match &task.item {
            Some(item) if item.kind == "ticket" => {
                let child = item
                    .links
                    .iter()
                    .any(|link| link.rel == "parent" && link.id == goal);
                if child {
                    tickets.insert(task.id.clone());
                    if !is_ancestor(git, &task.tip, candidate)? {
                        unintegrated.push(task.id.clone());
                    }
                }
            }
            Some(_) => {}
            None => {
                if let Some(bytes) = &task.bytes
                    && store::mentions(bytes, goal)
                {
                    tickets.insert(task.id.clone());
                    unintegrated.push(task.id.clone());
                }
            }
        }
    }
    Ok((tickets, unintegrated))
}

/// Every local unresolved decision that names one of `ids`, plus a local ref whose item bytes
/// cannot be read as that ref's definition but mention one of them. The latter is fail-closed: an
/// unreadable or mismatched decision must not silently disappear.
fn open_decisions(tasks: &[LocalTask], ids: &BTreeSet<String>) -> Vec<String> {
    let mut open = BTreeSet::new();
    for task in tasks {
        let Some(bytes) = &task.bytes else {
            continue;
        };
        let Some(item) = &task.item else {
            if ids.iter().any(|id| store::mentions(bytes, id)) {
                open.insert(task.id.clone());
            }
            continue;
        };
        if item.kind != "decision"
            || !item
                .links
                .iter()
                .any(|link| link.rel == "resolves" && ids.contains(&link.id))
        {
            continue;
        }
        match kinds::decision(bytes) {
            Ok(spec) if spec.choice.is_none() => {
                open.insert(task.id.clone());
            }
            Ok(_) => {}
            Err(_) => {
                open.insert(task.id.clone());
            }
        }
    }
    open.into_iter().collect()
}

/// The requirement verdicts that a person waived for this exact tree, keyed by requirement id.
/// A decision only counts when it parses, is resolved, names the candidate's exact tree, lists
/// the requirement, resolves it, and the commit that introduced the current choice is not
/// agent-written.
fn candidate_waivers(
    git: &Git,
    tasks: &[LocalTask],
    candidate_tree: &str,
) -> Result<BTreeMap<String, String>, CheckError> {
    let mut waivers = BTreeMap::new();
    for task in tasks {
        let (Some(item), Some(bytes)) = (&task.item, &task.bytes) else {
            continue;
        };
        if item.kind != "decision" {
            continue;
        }
        let Ok(spec) = kinds::decision(bytes) else {
            continue;
        };
        let Some(choice) = spec.choice else {
            continue;
        };
        let Some(waiver) = choice.waiver.as_ref() else {
            continue;
        };
        if waiver.candidate_tree != candidate_tree {
            continue;
        }
        let path = Item::path(&task.id);
        let Some(introducer) =
            choice_introducer(git, &task.tip, &path, &task.id, &choice, MAX_HISTORY)?
        else {
            continue;
        };
        if store::commit_is_agent_authored(git, &introducer)? {
            continue;
        }
        for requirement in &waiver.requirements {
            if !item
                .links
                .iter()
                .any(|link| link.rel == "resolves" && link.id == *requirement)
            {
                continue;
            }
            waivers
                .entry(requirement.clone())
                .or_insert_with(|| task.id.clone());
        }
    }
    Ok(waivers)
}

/// Only the commits that changed the definition path, newest first, up to `limit + 1`. The extra
/// entry distinguishes "at most limit" from "more history exists".
fn path_history(
    git: &Git,
    tip: &str,
    path: &str,
    limit: usize,
) -> Result<Vec<String>, CheckError> {
    let count = format!("--max-count={}", limit.saturating_add(1));
    let log = git.text(&["log", "--no-show-signature", "--first-parent", "--format=%H", &count, tip, "--", path])?;
    let mut commits = Vec::new();
    for line in log.split_whitespace() {
        if line.len() != tip.len() || !line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(CheckError::Format(
                "the commit history has an invalid commit id".into(),
            ));
        }
        commits.push(line.to_string());
    }
    Ok(commits)
}

/// The commit that introduced the current choice on the decision's first-parent history. A later
/// edit that keeps the same choice does not move the attribution back to the chooser.
fn choice_introducer(
    git: &Git,
    tip: &str,
    path: &str,
    decision: &str,
    choice: &kinds::Choice,
    limit: usize,
) -> Result<Option<String>, CheckError> {
    let commits = path_history(git, tip, path, limit)?;
    if commits.is_empty() || commits.len() > limit {
        return Ok(None);
    }
    let mut introducer = None;
    for commit in commits {
        let Some((mode, blob)) = git.tree_entry(&commit, path)? else {
            break;
        };
        if !matches!(mode.as_str(), "100644" | "100755") {
            break;
        }
        let bytes = check::read_object(git, &blob)?;
        let Ok(item) = format::parse_item(&bytes) else {
            break;
        };
        if item.id != decision || item.kind != "decision" {
            break;
        }
        let Ok(spec) = kinds::decision(&bytes) else {
            break;
        };
        if spec.choice.as_ref() != Some(choice) {
            break;
        }
        introducer = Some(commit);
    }
    Ok(introducer)
}

enum OlderDefinition {
    Found,
    NotFound,
    TooLong,
}

/// Whether the candidate's blob is one of the path-changing definitions older than the tip.
fn older_definition(
    git: &Git,
    tip: &str,
    path: &str,
    candidate_blob: &str,
) -> Result<OlderDefinition, CheckError> {
    let commits = path_history(git, tip, path, MAX_HISTORY)?;
    for commit in commits.iter().take(MAX_HISTORY) {
        let Some((mode, blob)) = git.tree_entry(commit, path)? else {
            continue;
        };
        if matches!(mode.as_str(), "100644" | "100755") && blob == candidate_blob {
            return Ok(OlderDefinition::Found);
        }
    }
    if commits.len() > MAX_HISTORY {
        Ok(OlderDefinition::TooLong)
    } else {
        Ok(OlderDefinition::NotFound)
    }
}

fn requirement_verdict(
    git: &Git,
    candidate: &str,
    goal: &str,
    requirement: &str,
    tasks: &[LocalTask],
    waivers: &BTreeMap<String, String>,
) -> Result<(RequirementVerdict, Option<Check>), CheckError> {
    let path = Item::path(requirement);
    let Some((mode, candidate_blob)) = git.tree_entry(candidate, &path)? else {
        return Ok((RequirementVerdict::NotInCandidate, None));
    };
    if !matches!(mode.as_str(), "100644" | "100755") {
        return Ok((
            RequirementVerdict::Malformed(
                "the candidate requirement is not a regular file".into(),
            ),
            None,
        ));
    }
    let bytes = check::read_object(git, &candidate_blob)?;
    match format::parse_item(&bytes) {
        Ok(item) if item.id == requirement && item.kind == "requirement" => {}
        Ok(_) => {
            return Ok((
                RequirementVerdict::Malformed(
                    "the candidate definition is not the named requirement".into(),
                ),
                None,
            ));
        }
        Err(error) => {
            return Ok((
                RequirementVerdict::Malformed(error.to_string()),
                None,
            ));
        }
    }
    // `parse_item` has vetted the container; only now may a kind reader interpret its members.
    let spec = match kinds::requirement(&bytes) {
        Ok(spec) => spec,
        Err(error) => {
            return Ok((
                RequirementVerdict::Malformed(error.to_string()),
                None,
            ));
        }
    };

    let Some(task) = tasks.iter().find(|task| task.id == requirement) else {
        return Ok((RequirementVerdict::NotInCandidate, None));
    };
    if task.unreadable() {
        return Ok((
            RequirementVerdict::Malformed(
                "the requirement branch definition cannot be read".into(),
            ),
            None,
        ));
    }
    let tip_blob = task
        .blob
        .as_deref()
        .expect("a readable task has a blob");
    if candidate_blob != tip_blob {
        let verdict = match older_definition(git, &task.tip, &path, &candidate_blob)? {
            OlderDefinition::Found => RequirementVerdict::Malformed(
                "the candidate carries an older definition of this requirement; carry it again"
                    .into(),
            ),
            OlderDefinition::NotFound => RequirementVerdict::Malformed(
                "the candidate's definition of this requirement is not from its own branch".into(),
            ),
            OlderDefinition::TooLong => RequirementVerdict::Malformed(
                "requirement history too long to verify".into(),
            ),
        };
        return Ok((verdict, None));
    }

    if spec.state == RequirementState::Pending {
        return Ok((RequirementVerdict::Pending, None));
    }
    let Some(introduced) = store::latest_definition_commit(git, &task.tip, &path)? else {
        return Ok((
            RequirementVerdict::Malformed("the requirement has no authored definition".into()),
            None,
        ));
    };
    if store::commit_is_agent_authored(git, &introduced)? {
        return Ok((
            RequirementVerdict::Malformed(
                "the requirement's definition was written by an agent".into(),
            ),
            None,
        ));
    }

    let check = match check::measure_constraint(git, candidate, goal, requirement) {
        Ok(check) => check,
        Err(CheckError::Git(error)) => return Err(CheckError::Git(error)),
        Err(CheckError::Action(error)) => return Err(CheckError::Action(error)),
        Err(CheckError::Missing(text) | CheckError::Format(text)) => {
            let verdict = waive_or(waivers.get(requirement), RequirementVerdict::Uncovered(text));
            return Ok((verdict, None));
        }
    };
    let verdict = match check.result {
        CheckResult::Pass => RequirementVerdict::Pass,
        CheckResult::Miss => waive_or(waivers.get(requirement), RequirementVerdict::Miss),
        CheckResult::NotChecked => {
            let text = check
                .uncovered
                .first()
                .cloned()
                .unwrap_or_else(|| "not checked".into());
            waive_or(
                waivers.get(requirement),
                RequirementVerdict::Uncovered(text),
            )
        }
        CheckResult::Manual => waive_or(
            waivers.get(requirement),
            RequirementVerdict::Uncovered("no measurable constraint".into()),
        ),
    };
    Ok((verdict, Some(check)))
}

fn waive_or(decision: Option<&String>, verdict: RequirementVerdict) -> RequirementVerdict {
    match decision {
        Some(decision) => RequirementVerdict::Waived {
            decision: decision.clone(),
        },
        None => verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::format;
    use crate::work_items::kinds::{Alternative, Choice, DecisionSpec, Waiver};
    use crate::work_items::test_support::scratch_repo;

    fn decision(choice: Choice) -> Item {
        let mut item = Item::new("decision-bound".into(), "decision", "Bound".into());
        kinds::set_decision(
            &mut item,
            &DecisionSpec {
                alternatives: vec![Alternative {
                    id: "a1".into(),
                    title: "A".into(),
                    candidate: None,
                    note: String::new(),
                }],
                choice: Some(choice),
            },
        );
        item
    }

    /// The waiver bound is tested with an injected limit of 3: four path-changing commits are
    /// enough; a 1025-commit real fixture would only repeat the same walk.
    #[test]
    fn a_choice_beyond_the_path_history_limit_does_not_count() {
        let root = scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let tree = git.commit_tree(&base).unwrap();
        let choice = Choice {
            alternative: "a1".into(),
            by: "alice".into(),
            reason: "it is enough".into(),
            waiver: Some(Waiver {
                candidate_tree: tree,
                requirements: vec![],
            }),
        };
        let item = decision(choice.clone());
        let path = Item::path(&item.id);
        let tree = git
            .tree_from(
                Some(&base),
                &[(path.clone(), Some(format::item_bytes(&item).unwrap()))],
            )
            .unwrap();
        let first = git
            .commit_object(&tree, std::slice::from_ref(&base), "choice\n")
            .unwrap();
        let mut tip = first.clone();
        for edit in 0..3 {
            let mut changed = item.clone();
            changed.title = format!("Bound {edit}");
            let tree = git
                .tree_from(
                    Some(&tip),
                    &[(path.clone(), Some(format::item_bytes(&changed).unwrap()))],
                )
                .unwrap();
            tip = git
                .commit_object(&tree, std::slice::from_ref(&tip), "edit\n")
                .unwrap();
        }
        assert_eq!(
            choice_introducer(&git, &tip, &path, "decision-bound", &choice, 3).unwrap(),
            None,
            "more path history than the limit must not count"
        );
        assert_eq!(
            choice_introducer(&git, &tip, &path, "decision-bound", &choice, 4)
                .unwrap()
                .as_deref(),
            Some(first.as_str())
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
