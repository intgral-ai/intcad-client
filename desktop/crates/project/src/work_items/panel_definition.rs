//! Definition writes dedicated to the native Tickets host.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};
use sha2::{Digest, Sha256};

use crate::project::tickets::{Host, MAX_TEXT, MAX_TITLE};

use super::{
    ActionError, Discovery, Git, GitError, Item, Lock, WorkItems, WorkItemsError, action, format,
    git::{DefinitionRefError, RefUpdate, Version},
};

// We read each acknowledgement while stdin is still open. Git 2.34.0's
// release notes record the update-ref --stdin flush/deadlock fix. One-shot
// writers and readers don't need this feature-specific floor.
const MIN_TRANSACTION_GIT: Version = Version(2, 34, 0);

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionPin {
    pub reference: String,
    pub tip: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionKind {
    Goal,
    Ticket,
    Requirement,
    Decision,
}

impl DefinitionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Ticket => "ticket",
            Self::Requirement => "requirement",
            Self::Decision => "decision",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDefinition {
    pub base: DefinitionPin,
    pub kind: DefinitionKind,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EditDefinition {
    pub item: String,
    pub target: DefinitionPin,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Serialize)]
pub struct DefinitionReceipt {
    pub request: String,
    pub operation: DefinitionOperation,
    #[serde(flatten)]
    pub result: DefinitionResult,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionOperation {
    Create,
    Edit,
}

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DefinitionResult {
    Recorded { item: String, reference: String, commit: String },
    Stale,
    Refused { error: String },
    Uncertain {
        #[serde(flatten)]
        publication: PublicationEvidence,
        error: String,
    },
}

impl DefinitionResult {
    pub(super) fn refused(error: impl Into<String>) -> Self {
        Self::Refused { error: error.into() }
    }

    pub(super) fn reconcile(&mut self, git: &Git) {
        if let Self::Uncertain { publication, .. } = self
            && publication.is_exact_tip(git)
        {
            *self = publication.recorded();
        }
    }
}

/// A candidate prepared and verified before Git was asked to publish it.
#[derive(Clone, Serialize)]
pub struct PublicationEvidence {
    pub(super) item: String,
    pub(super) reference: String,
    pub(super) commit: String,
    #[serde(skip)]
    pub(super) parent: String,
    #[serde(skip)]
    pub(super) blob: String,
}

impl PublicationEvidence {
    fn is_exact_tip(&self, git: &Git) -> bool {
        // The candidate's sole change was verified before sending commit.
        // Verify the exact direct ref, not just an equivalent tree or blob
        // on another commit (nor an alias that now resolves to this commit).
        let expected = format!("{}\0{}\0", self.reference, self.commit);
        git.text(&["for-each-ref", "--format=%(refname)%00%(objectname)%00%(symref)", &self.reference])
            .is_ok_and(|target| target == expected)
            && git.parents(&self.commit).is_ok_and(|parents| parents == [self.parent.as_str()])
            && git.tree_entry(&self.commit, &Item::path(&self.item))
                .is_ok_and(|entry| entry.is_some_and(|(mode, blob)| mode == "100644" && blob == self.blob))
    }

    fn recorded(&self) -> DefinitionResult {
        DefinitionResult::Recorded { item: self.item.clone(), reference: self.reference.clone(), commit: self.commit.clone() }
    }
}

pub(super) fn finish_publication(
    git: &Git, publication: PublicationEvidence, result: Result<(), DefinitionRefError>,
) -> DefinitionResult {
    let error = match result {
        Err(DefinitionRefError::BeforeCommit(error)) => return DefinitionResult::refused(error.to_string()),
        Err(DefinitionRefError::PossiblyCommitted(error)) => format!("{error}; refresh to verify the local branch before retrying"),
        Ok(()) if publication.is_exact_tip(git) => return publication.recorded(),
        Ok(()) => "Git acknowledged publication, but the exact local definition could not be verified; refresh before retrying".into(),
    };
    DefinitionResult::Uncertain { publication, error }
}

#[derive(Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub(super) enum Request {
    Create(CreateDefinition),
    Edit(EditDefinition),
}

impl Request {
    pub(super) fn operation(&self) -> DefinitionOperation {
        match self {
            Self::Create(_) => DefinitionOperation::Create,
            Self::Edit(_) => DefinitionOperation::Edit,
        }
    }

    pub(super) fn pin(&self) -> &DefinitionPin {
        match self {
            Self::Create(draft) => &draft.base,
            Self::Edit(draft) => &draft.target,
        }
    }

    fn text(&self) -> (&str, &str) {
        match self {
            Self::Create(draft) => (&draft.title, &draft.description),
            Self::Edit(draft) => (&draft.title, &draft.description),
        }
    }

    pub(super) fn fingerprint(&self, actor: &str) -> Result<[u8; 32], String> {
        let (title, description) = self.text();
        if title.len() > MAX_TITLE * 4 || title.chars().count() > MAX_TITLE
            || title.trim().is_empty() || title.chars().any(char::is_control)
        {
            return Err(format!("a title must be one nonempty line of up to {MAX_TITLE} characters"));
        }
        if description.len() > MAX_TEXT * 4 || description.chars().count() > MAX_TEXT
            || description.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(format!("a description can contain up to {MAX_TEXT} characters and no control codes"));
        }
        let pin = self.pin();
        if pin.reference.len() > 1024 || !pin.reference.starts_with("refs/heads/")
            || !matches!(pin.tip.len(), 40 | 64) || !pin.tip.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err("a local branch and full commit ID are required".into());
        }
        if let Self::Edit(draft) = self
            && (draft.item.len() > 128 || format::safe_id(&draft.item).is_err())
        {
            return Err("a valid Work Item ID is required".into());
        }
        let bytes = serde_json::to_vec(&(actor, self)).map_err(|error| error.to_string())?;
        Ok(Sha256::digest(bytes).into())
    }
}

pub(super) fn actor(host: &Host) -> Result<&str, &'static str> {
    let actor = host.account.as_ref().filter(|_| host.enabled).map(|person| person.account.trim());
    actor.filter(|actor| !actor.is_empty() && actor.len() <= 1024 && !actor.chars().any(char::is_control))
        .ok_or("sign in to record a Work Item definition")
}

fn refused(error: impl Into<String>) -> WorkItemsError {
    ActionError::Verification(error.into()).into()
}

fn symbolic_target(git: &Git, name: &str) -> Result<Option<String>, GitError> {
    let output = git.output(&["symbolic-ref", "--quiet", "--no-recurse", name])?;
    match output.status.code() {
        Some(0) => String::from_utf8(output.stdout).map(|value| Some(value.trim_end_matches(['\r', '\n']).into()))
            .map_err(|_| GitError::Repository("the symbolic Git reference is not UTF-8".into())),
        Some(1) => Ok(None),
        _ => Err(GitError::Repository(format!("could not inspect Git reference `{name}`"))),
    }
}

fn require_transaction_git(version: Version) -> Result<(), WorkItemsError> {
    if version < MIN_TRANSACTION_GIT {
        return Err(refused(format!("recording definitions requires Git {MIN_TRANSACTION_GIT} or newer")));
    }
    Ok(())
}

pub(super) fn available(git: &Git) -> Result<(), WorkItemsError> {
    require_transaction_git(git.version())?;
    if git.is_partial_clone()? {
        return Err(refused("recording definitions requires a complete local repository, not a partial clone"));
    }
    let unsafe_config = git.unsafe_configuration()?;
    if !unsafe_config.is_empty() {
        return Err(ActionError::UnsafeConfiguration(unsafe_config).into());
    }
    action::require_no_publication_hooks(git)?;
    if action::checkout_operation_active(git)? {
        return Err(refused("finish the in-progress Git operation before recording a definition"));
    }
    Ok(())
}

pub(super) fn create_base(git: &Git) -> Result<Option<DefinitionPin>, GitError> {
    let Some(reference) = symbolic_target(git, "HEAD")? else { return Ok(None) };
    if !reference.starts_with("refs/heads/") || symbolic_target(git, &reference)?.is_some() {
        return Ok(None);
    }
    let Some(tip) = git.ref_target(&reference)? else { return Ok(None) };
    if git.object_kind(&tip)?.as_deref() != Some("commit") {
        return Ok(None);
    }
    Ok(Some(DefinitionPin { reference, tip }))
}

pub(super) fn edit_target(git: &Git, discovery: &Discovery) -> Result<Option<DefinitionPin>, WorkItemsError> {
    let reference = WorkItems::task_ref_for(&discovery.id);
    let Some(local) = discovery.found.iter().find(|found| found.ref_name == reference
        && found.item.as_ref().is_some_and(Item::editable)) else { return Ok(None) };
    if discovery.divergent() || discovery.found.iter().any(|found| found.error.is_some()) {
        return Ok(None);
    }
    for found in &discovery.found {
        if symbolic_target(git, &found.ref_name)?.is_some() {
            return Ok(None);
        }
    }
    if git.object_kind(&local.tip)?.as_deref() != Some("commit")
        || !git.tree_entry(&local.tip, &Item::path(&discovery.id))?.is_some_and(|(mode, _)| mode == "100644")
        || action::current_ref(git, &reference)
    {
        return Ok(None);
    }
    action::ensure_target_checkout(git, &reference)?;
    Ok(Some(DefinitionPin { reference, tip: local.tip.clone() }))
}

fn verify_candidate(git: &Git, commit: &str, parent: &str, path: &str, bytes: &[u8]) -> Result<(), WorkItemsError> {
    let changed = git.output(&["diff-tree", "--no-commit-id", "--name-only", "--no-renames", "-r", "-z", parent, commit])?;
    if git.parents(commit)? != [parent]
        || !changed.status.success() || changed.stdout.strip_suffix(b"\0") != Some(path.as_bytes())
        || !git.tree_entry(commit, path)?.is_some_and(|(mode, _)| mode == "100644")
        || git.blob(commit, path)?.as_deref() != Some(bytes)
    {
        return Err(refused("the prepared commit did not contain exactly the requested definition change"));
    }
    Ok(())
}

fn edit_bytes(git: &Git, id: &str, parent: &str, path: &str, title: &str, description: &str) -> Result<Vec<u8>, WorkItemsError> {
    let original = git.blob(parent, path)?.ok_or_else(|| refused("no definition at the pinned revision"))?;
    let item = format::parse_item(&original)?;
    if item.id != id || !item.editable() {
        return Err(refused("the pinned definition is not editable"));
    }
    if item.title == title && item.description == description {
        return Err(refused("the title and description have not changed"));
    }
    // Patch the original document, not a reserialized Item: optional members
    // can be explicitly present, and unrelated members must stay intact.
    let mut document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_slice(&original).map_err(format::FormatError::from)?;
    if item.title != title {
        document.insert("title".into(), to_raw_value(title).map_err(format::FormatError::from)?);
    }
    if item.description != description {
        document.insert("description".into(), to_raw_value(description).map_err(format::FormatError::from)?);
    }
    let mut bytes = serde_json::to_vec_pretty(&document).map_err(format::FormatError::from)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn record(store: &WorkItems, actor: &str, request: &Request) -> Result<DefinitionResult, WorkItemsError> {
    let git = store.git();
    let _lock = Lock::acquire(git)?;
    available(git)?;
    action::require_no_unfinished_action(git)?;
    let head = git.resolve("HEAD")?;
    let pin = request.pin();
    let parent = pin.tip.as_str();
    let (title, description) = request.text();
    let title = title.trim();
    let (id, bytes, creates, message) = match request {
        Request::Create(draft) => {
            if head != parent || create_base(git)?.as_ref() != Some(pin) {
                return Ok(DefinitionResult::Stale);
            }
            let id = format::new_id();
            let discovered = store.discover()?;
            if discovered.iter().any(|entry| entry.id == id) || git.tree_entry(parent, &Item::path(&id))?.is_some() {
                return Err(refused("the new Work Item ID already exists"));
            }
            let keys = discovered.iter().flat_map(|entry| &entry.found)
                .filter_map(|found| found.item.as_ref()?.key.clone()).collect::<Vec<_>>();
            let kind = draft.kind.as_str();
            let mut item = Item::new(id.clone(), kind, title.into());
            item.key = Some(format::next_key(kind, &keys));
            item.description = description.into();
            (id, format::item_bytes(&item)?, true, "create")
        }
        Request::Edit(draft) => {
            let canonical = WorkItems::task_ref_for(&draft.item);
            if canonical != pin.reference || symbolic_target(git, &canonical)?.is_some() {
                return Err(refused("only the canonical local task branch can be edited"));
            }
            match git.ref_target(&canonical)?.as_deref() {
                Some(tip) if tip == parent => {},
                Some(_) => return Ok(DefinitionResult::Stale),
                None => return Err(refused("the local task branch does not exist")),
            }
            let discoveries = store.discover()?;
            let target = discoveries.iter().find(|item| item.id == draft.item)
                .map(|discovery| edit_target(git, discovery)).transpose()?.flatten();
            if target.as_ref() != Some(pin) {
                return Err(refused("select an unchecked-out local Work Item without conflicting versions or aliases"));
            }
            let bytes = edit_bytes(git, &draft.item, parent, &Item::path(&draft.item), title, description)?;
            (draft.item.clone(), bytes, false, "edit")
        }
    };
    let path = Item::path(&id);
    let reference = WorkItems::task_ref_for(&id);
    let tree = git.definition_tree(parent, &path, &bytes)?;
    let message = format!("Work Items: {message} definition\n\nWork-Items-Actor: {actor}\n");
    let commit = git.definition_commit(&tree, parent, &message)?;
    verify_candidate(git, &commit, parent, &path, &bytes)?;
    let blob = git.hash_blob(&bytes)?;
    let update = RefUpdate {
        name: reference.clone(), new: commit.clone(),
        old: if creates { "0".repeat(parent.len()) } else { parent.into() },
    };
    let publish = publish_prepared(git, &update, &head, creates.then_some(pin));
    if matches!(&publish, Err(DefinitionRefError::BeforeCommit(_)))
        && ((creates && create_base(git).is_ok_and(|base| base.as_ref() != Some(pin)))
            || (!creates && git.ref_target(&reference).is_ok_and(|tip| tip.as_deref().is_some_and(|tip| tip != parent))))
    {
        return Ok(DefinitionResult::Stale);
    }
    let evidence = PublicationEvidence { item: id, reference, commit, parent: parent.into(), blob };
    Ok(finish_publication(git, evidence, publish))
}

fn publish_prepared(
    git: &Git, update: &RefUpdate, head: &str, create_base: Option<&DefinitionPin>,
) -> Result<(), DefinitionRefError> {
    let reference = &update.name;
    git.publish_definition_ref(update, head, || {
        let refuse = |message: &str| GitError::Repository(message.into());
        if symbolic_target(git, reference)?.is_some() {
            return Err(refuse("the task ref is a symbolic alias"));
        }
        if let Some(pin) = create_base
            && (symbolic_target(git, "HEAD")?.as_deref() != Some(&pin.reference)
                || symbolic_target(git, &pin.reference)?.is_some())
        {
            return Err(refuse("the named base checkout changed before publication"));
        }
        available(git).map_err(|error| GitError::Repository(error.to_string()))?;
        // As for task publish/deliver, require exclusive editing access:
        // recheck registered worktrees now, but other Git clients can create
        // or switch a linked checkout without taking our worktree's HEAD lock.
        action::ensure_target_checkout(git, reference).map_err(|error| GitError::Repository(error.to_string()))?;
        if action::current_ref(git, reference) {
            return Err(refuse("switch off the task branch before editing its definition"));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_transaction_floor_is_independent_of_repository_read_support() {
        let error = require_transaction_git(Version(2, 33, 9)).unwrap_err();
        assert!(error.to_string().contains("requires Git 2.34.0 or newer"));
        assert!(require_transaction_git(Version(2, 34, 0)).is_ok());
    }

    #[test]
    fn prepared_definition_publication_rechecks_a_linked_owner_after_candidate_creation() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let head = git.resolve("HEAD").unwrap();
        let name = "refs/heads/task/edit";
        git.text(&["branch", "task/edit"]).unwrap();
        action::ensure_target_checkout(&git, name).unwrap();
        let candidate = git.commit_object(&git.commit_tree(&head).unwrap(), std::slice::from_ref(&head), "candidate").unwrap();
        let update = RefUpdate { name: name.into(), new: candidate, old: head.clone() };
        let owner = crate::work_items::test_support::Temp::new("late-linked");
        let linked = owner.join("checkout");
        git.text(&["worktree", "add", linked.to_str().unwrap(), "task/edit"]).unwrap();
        let result = publish_prepared(&git, &update, &head, None);
        assert!(matches!(result, Err(DefinitionRefError::BeforeCommit(error)) if error.to_string().contains("checked out in another worktree")));
        assert_eq!(git.resolve(name).unwrap(), head);
        git.text(&["worktree", "remove", linked.to_str().unwrap()]).unwrap();
    }
}
