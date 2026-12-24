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
pub(super) const MAX_HISTORY: usize = 1024;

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
    /// The inbox recognizes this as an older revision of the local requirement.
    NeedsCarry,
    /// The candidate carries the requirement, but no local `task/<requirement>` branch defines
    /// it. Legacy embedded requirements were written onto the goal branch; they stay read-only
    /// here until the migration makes their own branch.
    MissingTaskBranch,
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
    /// Immutable decision versions used by the gate's waived rows.
    #[serde(skip)]
    pub waiver_versions: BTreeMap<String, String>,
    /// Child tickets whose task tip is not an ancestor of the candidate.
    pub unintegrated_tickets: Vec<String>,
    /// Unresolved decisions that name the goal, its tickets or its requirements.
    pub open_decisions: Vec<String>,
    /// Local task refs whose item definition is missing or is not a regular file.
    pub unreadable_items: Vec<String>,
    /// Requirements the candidate carries that a person confirmed.
    pub confirmed_requirements: usize,
    /// Whether the evidence still applies to the current goal branch and, for a frozen review,
    /// its recorded delivery target. A closure that added only its own events keeps this true;
    /// any other source or target advance makes it false.
    #[serde(default)]
    pub current: bool,
    /// Every non-pending requirement passes or is waived, all tickets are integrated, no
    /// decision is open, no item definition is unreadable, and the evidence is still current.
    pub satisfied: bool,
}

/// One local task ref and the definition read from its tip in the single enumeration.
pub struct LocalTask {
    pub id: String,
    pub tip: String,
    /// The tip blob, or `None` when the item file is missing or not a regular file.
    blob: Option<String>,
    /// The tip bytes, when the item file is a readable regular file.
    pub bytes: Option<Vec<u8>>,
    /// The parsed definition, when it parses and its id matches the ref.
    pub item: Option<Item>,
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
    evaluate_at(git, goal, candidate, None)
}

/// Evaluate one goal at a frozen review's merged candidate.
///
/// The review is read with the bounded frozen-review reader; its reviewed source is the ancestry
/// anchor, exactly as closure and delivery use it. This is the read the gate command exposes for
/// `review`, so an agent can inspect the same candidate a person is asked to close.
pub(crate) fn evaluate_review(
    git: &Git,
    goal: &str,
    review: &str,
) -> Result<GateReport, CheckError> {
    format::safe_id(goal).map_err(|error| CheckError::Format(error.to_string()))?;
    let frozen = super::deliver::read_frozen_review(git, goal, review)
        .map_err(|error| CheckError::Format(error.to_string()))?;
    if frozen.source_ref != store::WorkItems::task_ref_for(goal) {
        return Err(CheckError::Format("the review is not for this goal".into()));
    }
    let mut report = evaluate_at(git, goal, &frozen.commit, Some(&frozen.source))?;
    // A frozen review stays a valid record of its candidate tree; `current` answers whether its
    // pins still describe the branches a person is about to act on. The one authorized advance
    // is the goal's own event-only closure commit. Any other goal move or a moved target makes
    // the review stale and no longer satisfied for closure or delivery.
    let source_current = match git.ref_target(&frozen.source_ref)? {
        Some(tip) => {
            tip == frozen.source
                || super::panel_goal::closure_advance(
                    git,
                    goal,
                    &frozen.source,
                    &tip,
                    &frozen.tree,
                )?
        }
        None => false,
    };
    let target_current =
        git.ref_target(&frozen.target_ref)?.as_deref() == Some(frozen.target.as_str());
    report.current = source_current && target_current;
    if !report.current {
        report.satisfied = false;
    }
    Ok(report)
}

/// Evaluate one goal at one exact candidate commit whose reviewed source may have advanced by
/// event-only commits (a goal closure) since the candidate was frozen.
///
/// The candidate must descend from `reviewed_source` rather than the current goal tip, but
/// `reviewed_source` itself must still be on the goal branch. The public [`evaluate`] keeps
/// requiring the current tip.
pub(super) fn evaluate_at(
    git: &Git,
    goal: &str,
    candidate: &str,
    reviewed_source: Option<&str>,
) -> Result<GateReport, CheckError> {
    format::safe_id(goal).map_err(|error| CheckError::Format(error.to_string()))?;
    let git = git.evidence_reads();
    check::require_local_evidence(&git)?;
    let candidate = check::exact_commit(&git, candidate)?;
    let candidate_tree = git.commit_tree(&candidate)?;
    let (candidate_goal, _) = read_goal(&git, &candidate, goal)?;

    // One enumeration serves every scan below: tickets, decisions, waivers, unreadable items
    // and the requirement provenance checks.
    let tasks = local_tasks(&git)?;
    let strict_waivers = git.is_inbox_read().then(|| {
        waiver_reads_at(&git, &tasks, Some(&candidate_tree), true)
            .map(|(_, result)| result).collect::<Result<Vec<_>, _>>()
    }).transpose()?;
    evaluate_loaded(&git, goal, (candidate, candidate_tree, &candidate_goal), reviewed_source, &tasks, strict_waivers.as_deref())
}

fn evaluate_loaded(
    git: &Git,
    goal: &str,
    (candidate, candidate_tree, candidate_goal): (String, String, &Item),
    reviewed_source: Option<&str>,
    tasks: &[LocalTask],
    reviewed_waivers: Option<&[ReviewedWaiver]>,
) -> Result<GateReport, CheckError> {
    let Some(goal_task) = tasks.iter().find(|task| task.id == goal) else {
        return Err(CheckError::Missing(format!(
            "`refs/heads/task/{goal}` does not exist; the goal has no branch to verify"
        )));
    };
    // An unreadable goal ref is reported through `unreadable_items`; it blocks the gate rather
    // than turning the whole evaluation into an error. Its tip requires are unknown, so the
    // dropped-requirement check has nothing to compare and the report stays unsatisfied.
    let tip_requires = if goal_task.unreadable() {
        BTreeSet::new()
    } else {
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
        requires_set(tip_goal)
    };
    if !goal_task.unreadable() {
        if let Some(source) = reviewed_source
            && !is_ancestor(git, source, &goal_task.tip)?
        {
            return Err(CheckError::Format(
                "the candidate is not on the goal branch".into(),
            ));
        }
        let anchor = reviewed_source.unwrap_or(goal_task.tip.as_str());
        if anchor != candidate && !is_ancestor(git, anchor, &candidate)? {
            return Err(CheckError::Format(
                "the candidate is not on the goal branch".into(),
            ));
        }
    }

    let candidate_requires = requires(candidate_goal);
    let unreadable_items: Vec<String> = tasks
        .iter()
        .filter(|task| task.unreadable())
        .map(|task| task.id.clone())
        .collect();

    let (_, mut decision_ids) = goal_scope(tasks, goal_task.item.as_ref().unwrap_or(candidate_goal));
    let unintegrated_tickets = child_tickets(git, tasks, goal, &candidate)?;
    decision_ids.extend(unintegrated_tickets.iter().cloned());
    decision_ids.extend(candidate_requires.iter().cloned());
    decision_ids.extend(tip_requires.iter().cloned());
    let open_decisions = open_decisions(tasks, &decision_ids);
    let inbox = reviewed_waivers.is_some();
    let mut waivers = BTreeMap::new();
    let read;
    let verified = if let Some(verified) = reviewed_waivers {
        verified
    } else {
        read = recorded_waivers(git, tasks, Some(&candidate_tree))?;
        &read
    };
    for waiver in verified.iter().filter(|waiver| waiver.candidate_tree == candidate_tree) {
        for requirement in &waiver.requirements {
            waivers.entry(requirement.clone()).or_insert_with(|| waiver.decision.clone());
        }
    }

    let mut requirements = Vec::new();
    let present: BTreeSet<&str> = candidate_requires.iter().map(String::as_str).collect();
    for requirement in &candidate_requires {
        let (verdict, check) =
            requirement_verdict(git, &candidate, goal, requirement, tasks, &waivers, inbox)?;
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
    let waiver_versions = requirements.iter().filter_map(|(_, verdict, _)| {
        let RequirementVerdict::Waived { decision } = verdict else { return None };
        let waiver = verified.iter().find(|waiver| &waiver.decision == decision && waiver.candidate_tree == candidate_tree)?;
        Some((decision.clone(), waiver.version.clone()))
    }).collect();

    Ok(GateReport {
        candidate,
        candidate_tree,
        requirements,
        waiver_versions,
        unintegrated_tickets,
        open_decisions,
        unreadable_items,
        confirmed_requirements,
        current: true,
        satisfied,
    })
}

impl GateReport {
    pub(super) fn requires_manual_confirmation(verdict: &RequirementVerdict, check: Option<&Check>) -> bool {
        matches!(verdict, RequirementVerdict::Uncovered(_))
            && check.is_some_and(|check| check.result == CheckResult::Manual)
    }

    pub(super) fn manual_requirements(&self) -> BTreeSet<&str> {
        self.requirements.iter().filter(|(_, verdict, check)| {
            Self::requires_manual_confirmation(verdict, check.as_ref())
        }).map(|(id, _, _)| id.as_str()).collect()
    }

    /// The gate's own answer to whether a person can open acceptance for this candidate.
    pub fn ready_for_human_acceptance(&self) -> bool {
        self.current && self.unintegrated_tickets.is_empty() && self.open_decisions.is_empty()
            && self.unreadable_items.is_empty()
            && self.requirements.iter().all(|(_, verdict, check)| {
                matches!(verdict, RequirementVerdict::Pass | RequirementVerdict::Waived { .. } | RequirementVerdict::Pending)
                    || Self::requires_manual_confirmation(verdict, check.as_ref())
            })
    }

    /// What the policy needs to allow or refuse closure and delivery.
    pub fn summary(&self) -> GateSummary {
        GateSummary {
            satisfied: self.satisfied,
            confirmed_requirements: self.confirmed_requirements,
        }
    }

    /// Informational facts a caller should show but that do not block a person.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.confirmed_requirements == 0 {
            notes.push("the goal has no confirmed requirement".into());
        }
        notes
    }

    /// One lowercase fragment for each fact that blocks closure or delivery. Informational
    /// notes are kept separate so a completed no-requirement record is not called blocked.
    pub fn blocking_reasons(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        for (id, verdict, _) in &self.requirements {
            match verdict {
                RequirementVerdict::Miss => {
                    reasons.push(format!("requirement {id} misses its limit"));
                }
                RequirementVerdict::Uncovered(text) => {
                    reasons.push(format!("requirement {id} is not covered: {text}"));
                }
                RequirementVerdict::NotInCandidate | RequirementVerdict::NeedsCarry => {
                    reasons.push(format!("requirement {id} is not in the candidate"));
                }
                RequirementVerdict::MissingTaskBranch => {
                    reasons.push(format!("requirement {id} has no task branch"));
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
            reasons.push(format!(
                "work item {id} cannot be read; repair or remove the branch task/{id}"
            ));
        }
        reasons
    }

    /// Blockers followed by notes. Kept for callers that have one refusal line; new command
    /// reports expose `blocking_reasons()` and `notes()` separately.
    pub fn reasons(&self) -> Vec<String> {
        let mut reasons = self.blocking_reasons();
        reasons.extend(self.notes());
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

/// Every local Work Item ref, read exactly once. Only single-component, safe ids are items; a
/// non-commit tip or a missing/non-regular item file is kept as an unreadable entry rather than
/// silently skipped or returned as an error.
fn local_tasks(git: &Git) -> Result<Vec<LocalTask>, CheckError> {
    read_task_refs(git, task_refs(&git.refs(&["refs/heads/task"])?))
}

fn task_refs(ref_list: &[(String, String)]) -> Vec<(String, String)> {
    let mut refs = Vec::new();
    for (ref_name, tip) in ref_list {
        let Some((store::Source::Local, id)) = store::task_ref_parts(ref_name) else {
            continue;
        };
        if id.is_empty() || id.contains('/') || format::safe_id(&id).is_err() {
            continue;
        }
        refs.push((id, tip.clone()));
    }
    refs
}

fn read_task_refs(git: &Git, refs: Vec<(String, String)>) -> Result<Vec<LocalTask>, CheckError> {
    let tips = refs.iter().map(|(_, tip)| tip.clone()).collect::<Vec<_>>();
    let kinds = git.batch_kinds(&tips)?;
    let mut tasks = Vec::with_capacity(refs.len());
    let mut objects = Vec::new();
    for ((id, tip), kind) in refs.into_iter().zip(kinds) {
        let mut task = LocalTask { id, tip, blob: None, bytes: None, item: None };
        if kind.as_deref() == Some("commit")
            && let Some((mode, blob)) = git.tree_entry(&task.tip, &Item::path(&task.id))?
            && regular_mode(&mode)
        {
            objects.push(blob.clone());
            task.blob = Some(blob);
        }
        tasks.push(task);
    }
    let bytes = git.batch_blobs(&objects)?;
    for (task, bytes) in tasks.iter_mut().filter(|task| task.blob.is_some()).zip(bytes) {
        let bytes = bytes.ok_or_else(|| CheckError::Missing(format!("the definition of `{}` has a missing Git blob", task.id)))?;
        task.item = format::parse_item(&bytes).ok().filter(|item| item.id == task.id);
        task.bytes = Some(bytes);
    }
    Ok(tasks)
}

/// A bounded inventory shared by every goal in the window projection.
pub fn inbox_tasks(git: &Git, refs: &[(String, String)]) -> Result<(Vec<LocalTask>, bool), CheckError> {
    check::require_local_evidence(git)?;
    let refs = task_refs(refs);
    let mut limited = false;
    let mut tasks = Vec::new();
    for chunk in refs.chunks(32) {
        match read_task_refs(git, chunk.to_vec()) {
            Ok(batch) => tasks.extend(batch),
            Err(CheckError::Git(GitError::ReadLimited)) => { limited = true; break; }
            Err(error) => return Err(error),
        }
    }
    Ok((tasks, limited))
}

/// Evaluate an already enumerated local goal tip, without another inventory.
pub fn evaluate_inbox_tip(
    git: &Git, task: &LocalTask, tasks: &[LocalTask], waivers: &[ReviewedWaiver],
) -> Result<GateReport, CheckError> {
    let item = task.item.as_ref().filter(|item| item.kind == "goal")
        .ok_or_else(|| CheckError::Format("the goal branch definition cannot be read".into()))?;
    let tree = git.commit_tree(&task.tip)?;
    evaluate_loaded(git, &item.id, (task.tip.clone(), tree, item), None, tasks, Some(waivers))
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
/// an unreadable child must not disappear from the gate. A ticket whose commits beyond the
/// candidate only record its own activity (a comment) has no work left to bring in (INT-1664).
fn child_tickets(
    git: &Git,
    tasks: &[LocalTask],
    goal: &str,
    candidate: &str,
) -> Result<Vec<String>, CheckError> {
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
                if child
                    && !is_ancestor(git, &task.tip, candidate)?
                    && !only_own_activity_beyond(git, &task.id, &task.tip, candidate)?
                {
                    unintegrated.push(task.id.clone());
                }
            }
            Some(_) => {}
            None => {
                if let Some(bytes) = &task.bytes
                    && store::mentions(bytes, goal)
                {
                    unintegrated.push(task.id.clone());
                }
            }
        }
    }
    Ok(unintegrated)
}

/// Whether every commit on `tip` that `candidate` lacks is a single-parent commit that changes only
/// files under the item's own events folder. Such a commit records activity on the ticket (a
/// comment, a blocked note) and carries no design or definition change. Bringing it into the goal
/// would only move the goal, so a frozen review, an open decision's options and a waiver pinned to
/// the reviewed tree would stop matching for a change that is not work (INT-1664).
fn only_own_activity_beyond(git: &Git, id: &str, tip: &str, candidate: &str) -> Result<bool, CheckError> {
    let events = format!("{}/", Item::event_dir(id));
    let commits = git.text(&["rev-list", "--parents", tip, "--not", candidate])?;
    let mut any = false;
    for line in commits.lines() {
        let mut fields = line.split_whitespace();
        let Some(commit) = fields.next() else { continue };
        if fields.count() != 1 {
            return Ok(false);
        }
        let paths = git.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", "-z", commit])?;
        if paths.split('\0').filter(|path| !path.is_empty()).any(|path| !path.starts_with(&events)) {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}

/// The bound goal's decision subjects: the goal, its tickets and linked requirements.
pub fn goal_scope(tasks: &[LocalTask], goal: &Item) -> (Vec<String>, BTreeSet<String>) {
    let tickets: Vec<_> = tasks.iter().filter_map(|task| task.item.as_ref())
        .filter(|item| item.kind == "ticket" && item.links.iter().any(|link| link.rel == "parent" && link.id == goal.id))
        .map(|item| item.id.clone()).collect();
    let requirements = requires(goal).into_iter().filter(|id| {
        tasks.iter().find(|task| &task.id == id).and_then(|task| task.item.as_ref())
            .is_none_or(|item| item.kind == "requirement")
    });
    let subjects = std::iter::once(goal.id.clone()).chain(tickets.iter().cloned()).chain(requirements).collect();
    (tickets, subjects)
}

/// Every local unresolved decision that names one of `ids`, plus a local ref whose item bytes
/// cannot be read as that ref's definition but mention one of them. The latter is fail-closed: an
/// unreadable or mismatched decision must not silently disappear.
pub fn open_decisions(tasks: &[LocalTask], ids: &BTreeSet<String>) -> Vec<String> {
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewedWaiver {
    pub decision: String,
    #[serde(skip)]
    pub version: String,
    pub review: Option<String>,
    pub candidate: Option<String>,
    pub candidate_tree: String,
    pub requirements: Vec<String>,
}

fn recorded_waivers(
    git: &Git,
    tasks: &[LocalTask],
    candidate_tree: Option<&str>,
) -> Result<Vec<ReviewedWaiver>, CheckError> {
    waiver_reads_at(git, tasks, candidate_tree, false).map(|(_, result)| result).collect()
}

/// Read each waiver with its source decision, so a partial inbox can refuse
/// the related goals without dropping evidence already verified for others.
pub fn waiver_reads<'a>(
    git: &'a Git,
    tasks: &'a [LocalTask],
) -> impl Iterator<Item = (&'a Item, Result<ReviewedWaiver, CheckError>)> {
    waiver_reads_at(git, tasks, None, true)
}

fn waiver_reads_at<'a>(
    git: &'a Git,
    tasks: &'a [LocalTask],
    candidate_tree: Option<&'a str>,
    inbox: bool,
) -> impl Iterator<Item = (&'a Item, Result<ReviewedWaiver, CheckError>)> {
    tasks.iter().filter_map(move |task| {
        let item = task.item.as_ref()?;
        if item.kind != "decision" {
            return None;
        }
        let spec = match kinds::decision(task.bytes.as_deref()?) {
            Ok(spec) => spec,
            Err(error) if inbox => return Some((item, Err(CheckError::Format(error.to_string())))),
            Err(_) => return None,
        };
        let choice = spec.choice?;
        let waiver = choice.waiver.as_ref()?;
        if candidate_tree.is_some_and(|tree| waiver.candidate_tree != tree) {
            return None;
        }
        let path = Item::path(&task.id);
        match choice_is_person_made(git, &task.tip, &path, &task.id, &choice, MAX_HISTORY, inbox) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(error) => return Some((item, Err(error))),
        }
        let requirements: Vec<_> = waiver.requirements.iter().filter(|requirement|
            item.links.iter().any(|link| link.rel == "resolves" && &link.id == *requirement)
        ).cloned().collect();
        if requirements.is_empty() {
            return None;
        }
        let alternative = spec.alternatives.iter().find(|alternative| Some(alternative.id.as_str()) == choice.alternative.as_deref());
        Some((item, Ok(ReviewedWaiver {
            decision: task.id.clone(),
            version: task.tip.clone(),
            review: alternative.and_then(|alternative| alternative.review.clone()),
            candidate: alternative.and_then(|alternative| alternative.candidate.clone()),
            candidate_tree: waiver.candidate_tree.clone(),
            requirements,
        })))
    })
}

/// One path-changing commit and the exact mode/blob after the change.
pub(super) struct PathVersion {
    pub(super) commit: String,
    pub(super) mode: String,
    pub(super) blob: String,
}

/// The commits that changed the definition path, from the plain path-limited log (never
/// `--first-parent`). `--raw -m` gives each commit's resulting blob without a per-commit
/// `ls-tree`, and shows a merge against every parent. At most `limit + 1` commits are returned so
/// the caller can distinguish "at most limit" from "more history exists".
pub(super) fn path_versions(
    git: &Git,
    tip: &str,
    path: &str,
    limit: usize,
) -> Result<Vec<PathVersion>, CheckError> {
    let count = format!("--max-count={}", limit.saturating_add(1));
    let log = git.text(&[
        "log",
        "--no-show-signature",
        "--no-abbrev",
        "--raw",
        "-m",
        "--no-renames",
        "--format=%H",
        &count,
        tip,
        "--",
        path,
    ])?;
    let mut versions = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current: Option<String> = None;
    for line in log.lines() {
        if line.starts_with(':') {
            let Some(commit) = current.clone() else {
                continue;
            };
            if !seen.insert(commit.clone()) {
                continue;
            }
            let metadata = line.split('\t').next().unwrap_or("");
            let fields: Vec<&str> = metadata.split_whitespace().collect();
            if fields.len() < 5 {
                return Err(CheckError::Format(
                    "could not read the changed definition path".into(),
                ));
            }
            let blob = fields[3];
            if blob.len() != tip.len() || !blob.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(CheckError::Format(
                    "the path history has an invalid blob id".into(),
                ));
            }
            versions.push(PathVersion {
                commit,
                mode: fields[1].into(),
                blob: blob.into(),
            });
        } else {
            let line = line.trim();
            if line.len() == tip.len() && line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                current = Some(line.to_string());
            }
        }
    }
    Ok(versions)
}

fn zero_blob(blob: &str) -> bool {
    !blob.is_empty() && blob.bytes().all(|byte| byte == b'0')
}

fn regular_mode(mode: &str) -> bool {
    matches!(mode, "100644" | "100755")
}

/// Whether every path-changing commit whose decision choice equals the current choice is
/// person-authored (or unattributed). A side-branch agent choice merged by a person is still an
/// agent choice; the plain path-limited log keeps the side commit visible.
pub(super) fn choice_is_person_made(
    git: &Git,
    tip: &str,
    path: &str,
    decision: &str,
    choice: &kinds::Choice,
    limit: usize,
    inbox: bool,
) -> Result<bool, CheckError> {
    let versions = path_versions(git, tip, path, limit)?;
    if inbox && versions.len() > limit {
        return Err(GitError::ReadLimited.into());
    }
    if inbox && versions.is_empty() {
        return Err(CheckError::Format("the recorded choice has no readable provenance".into()));
    }
    if versions.is_empty() || versions.len() > limit {
        return Ok(false);
    }
    let mut matched = false;
    for version in versions {
        if zero_blob(&version.blob) {
            continue;
        }
        if !regular_mode(&version.mode) {
            if inbox {
                return Err(CheckError::Format("a historical decision is not a regular definition".into()));
            }
            continue;
        }
        let bytes = check::read_object(git, &version.blob)?;
        let item = match format::parse_item(&bytes) {
            Ok(item) => item,
            Err(error) if inbox => return Err(CheckError::Format(error.to_string())),
            Err(_) => continue,
        };
        if item.id != decision || item.kind != "decision" {
            continue;
        }
        let spec = match kinds::decision(&bytes) {
            Ok(spec) => spec,
            Err(error) if inbox => return Err(CheckError::Format(error.to_string())),
            Err(_) => continue,
        };
        if spec.choice.as_ref() != Some(choice) {
            continue;
        }
        matched = true;
        if store::commit_is_agent_authored_at(git, &version.commit, inbox)? {
            return Ok(false);
        }
    }
    if inbox && !matched {
        return Err(CheckError::Format("the recorded choice has no readable provenance".into()));
    }
    Ok(matched)
}

enum PriorConfirmation {
    Never,
    Confirmed,
    TooLong,
}

/// Whether any version of a pending requirement on its path history was Confirmed. A requirement
/// that a raw, legacy or forged commit flips from confirmed to pending must not silently stop
/// constraining the goal.
fn prior_confirmation(
    git: &Git,
    tip: &str,
    path: &str,
    limit: usize,
    inbox: bool,
) -> Result<PriorConfirmation, CheckError> {
    let versions = path_versions(git, tip, path, limit)?;
    if inbox && versions.is_empty() {
        return Err(CheckError::Format("the recorded requirement has no readable history".into()));
    }
    if versions.len() > limit {
        return Ok(PriorConfirmation::TooLong);
    }
    for version in versions {
        if zero_blob(&version.blob) {
            continue;
        }
        if !regular_mode(&version.mode) {
            if inbox {
                return Err(CheckError::Format("a historical requirement is not a regular definition".into()));
            }
            continue;
        }
        let bytes = check::read_object(git, &version.blob)?;
        let item = match format::parse_item(&bytes) {
            Ok(item) => item,
            Err(error) if inbox => return Err(CheckError::Format(error.to_string())),
            Err(_) => continue,
        };
        if item.kind != "requirement" {
            continue;
        }
        let spec = match kinds::requirement(&bytes) {
            Ok(spec) => spec,
            Err(error) if inbox => return Err(CheckError::Format(error.to_string())),
            Err(_) => continue,
        };
        if spec.state == RequirementState::Confirmed {
            return Ok(PriorConfirmation::Confirmed);
        }
    }
    Ok(PriorConfirmation::Never)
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
    inbox: bool,
) -> Result<OlderDefinition, CheckError> {
    let versions = path_versions(git, tip, path, MAX_HISTORY)?;
    if inbox && versions.is_empty() {
        return Err(CheckError::Format("the recorded requirement has no readable history".into()));
    }
    for version in versions.iter().take(MAX_HISTORY) {
        if regular_mode(&version.mode)
            && !zero_blob(&version.blob)
            && version.blob == candidate_blob
        {
            return Ok(OlderDefinition::Found);
        }
    }
    if versions.len() > MAX_HISTORY {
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
    inbox: bool,
) -> Result<(RequirementVerdict, Option<Check>), CheckError> {
    let malformed = |message: String| {
        if inbox {
            Err(CheckError::Format(message))
        } else {
            Ok((RequirementVerdict::Malformed(message), None))
        }
    };
    let path = Item::path(requirement);
    let Some((mode, candidate_blob)) = git.tree_entry(candidate, &path)? else {
        return Ok((RequirementVerdict::NotInCandidate, None));
    };
    if !matches!(mode.as_str(), "100644" | "100755") {
        return malformed("the candidate requirement is not a regular file".into());
    }
    let bytes = check::read_object(git, &candidate_blob)?;
    match format::parse_item(&bytes) {
        Ok(item) if item.id == requirement && item.kind == "requirement" => {}
        Ok(_) => return malformed("the candidate definition is not the named requirement".into()),
        Err(error) => return malformed(error.to_string()),
    }
    // `parse_item` has vetted the container; only now may a kind reader interpret its members.
    let spec = match kinds::requirement(&bytes) {
        Ok(spec) => spec,
        Err(error) => return malformed(error.to_string()),
    };

    let Some(task) = tasks.iter().find(|task| task.id == requirement) else {
        return Ok((RequirementVerdict::MissingTaskBranch, None));
    };
    if task.unreadable() {
        return malformed("the requirement branch definition cannot be read".into());
    }
    let tip_blob = task
        .blob
        .as_deref()
        .expect("a readable task has a blob");
    if candidate_blob != tip_blob {
        let verdict = match older_definition(git, &task.tip, &path, &candidate_blob, inbox)? {
            OlderDefinition::Found if inbox => RequirementVerdict::NeedsCarry,
            OlderDefinition::Found => RequirementVerdict::Malformed(
                "the candidate carries an older definition of this requirement; carry it again"
                    .into(),
            ),
            OlderDefinition::NotFound => RequirementVerdict::Malformed(
                "the candidate's definition of this requirement is not from its own branch".into(),
            ),
            OlderDefinition::TooLong if inbox => return Err(GitError::ReadLimited.into()),
            OlderDefinition::TooLong => RequirementVerdict::Malformed(
                "requirement history too long to verify".into(),
            ),
        };
        return Ok((verdict, None));
    }

    if spec.state == RequirementState::Pending {
        let verdict = match prior_confirmation(git, &task.tip, &path, MAX_HISTORY, inbox)? {
            PriorConfirmation::Never => RequirementVerdict::Pending,
            PriorConfirmation::Confirmed => RequirementVerdict::Malformed(
                "this requirement was confirmed and is now pending; a person must confirm it again"
                    .into(),
            ),
            PriorConfirmation::TooLong if inbox => return Err(GitError::ReadLimited.into()),
            PriorConfirmation::TooLong => {
                RequirementVerdict::Malformed("requirement history too long to verify".into())
            }
        };
        return Ok((verdict, None));
    }
    let Some(introduced) = store::latest_definition_commit(git, &task.tip, &path)? else {
        return malformed("the requirement has no authored definition".into());
    };
    if store::commit_is_agent_authored_at(git, &introduced, inbox)? {
        return Ok((
            RequirementVerdict::Malformed(
                "the requirement's definition was written by an agent".into(),
            ),
            None,
        ));
    }

    let check = match check::measure_constraint_at(git, candidate, goal, requirement, inbox) {
        Ok(check) => check,
        Err(CheckError::Git(error)) => return Err(CheckError::Git(error)),
        Err(CheckError::Action(error)) => return Err(CheckError::Action(error)),
        Err(error @ CheckError::Format(_)) if inbox => return Err(error),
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
                    review: None,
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
            alternative: Some("a1".into()),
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
        let mut tip = git
            .commit_object(&tree, std::slice::from_ref(&base), "choice\n")
            .unwrap();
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
        assert!(
            !choice_is_person_made(&git, &tip, &path, "decision-bound", &choice, 3, false).unwrap(),
            "more path history than the limit must not count"
        );
        assert!(choice_is_person_made(&git, &tip, &path, "decision-bound", &choice, 4, false).unwrap());
        assert!(matches!(
            choice_is_person_made(&git, &tip, &path, "decision-bound", &choice, 3, true),
            Err(CheckError::Git(GitError::ReadLimited)),
        ));
        let _ = std::fs::remove_dir_all(root);
    }
}
