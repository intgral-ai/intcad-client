//! Local, read-only snapshots for the existing Tickets view.

use std::{collections::{BTreeSet, VecDeque}, path::{Path, PathBuf}};

use serde::Serialize;

use crate::project::tickets::{Host, MAX_COMMENT};

use super::{Discovery, Event, Item, Lock, WorkItems, action, check, format, git::RefUpdate};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    context: String,
    items: Vec<Row>,
    detail: Option<Detail>,
    error: Option<String>,
    comment: Option<CommentReply>,
}

#[derive(Clone, Serialize)]
struct CommentReply {
    request: String,
    #[serde(flatten)]
    result: CommentResult,
}

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CommentResult {
    Recorded { commit: String, needs_recovery: bool },
    Uncertain { error: String },
    Stale,
    Refused { error: String },
}

#[derive(Serialize)]
struct Row {
    id: String,
    key: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    divergent: bool,
    locations: Vec<Location>,
}

#[derive(Serialize)]
struct Location {
    reference: String,
    tip: String,
    error: Option<String>,
}

#[derive(Serialize)]
struct Detail {
    id: String,
    definition: Option<Item>,
    events: Vec<Event>,
    locations: Vec<Location>,
    error: Option<String>,
}

/// No request may change selection after its checkout has been replaced, even
/// when the new checkout contains the same stable item IDs.
#[derive(Default)]
pub struct Panel {
    root: Option<PathBuf>,
    context: u64,
    snapshot: Option<Snapshot>,
    discovered: Vec<Discovery>,
    store: Option<WorkItems>,
    comment_receipts: VecDeque<CommentReply>,
    uncertain_items: BTreeSet<String>,
}

impl Panel {
    /// This port is for the trusted native Tickets host only. The request
    /// cannot choose an actor, a repository, a branch, or an event path.
    pub fn submit_comment(&mut self, host: &Host, context: &str, id: &str, seen: &str, request: &str, text: &str) {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else { return };
        if format::safe_id(request).is_err() || format::safe_id(id).is_err() {
            return;
        }
        if let Some(receipt) = self.comment_receipts.iter().find(|receipt| receipt.request == request) {
            if view.comment.as_ref().is_none_or(|latest| latest.request == request) {
                view.comment = Some(receipt.clone());
            }
            return;
        }
        let refuse = |error: &str| CommentResult::Refused { error: error.into() };
        let result = if self.uncertain_items.contains(id) {
            CommentResult::Uncertain { error: "check the local branch and recover the previous write before retrying".into() }
        } else if let Some(person) = host.account.as_ref().filter(|person| host.enabled && !person.account.trim().is_empty()) {
            let reference = format!("refs/heads/task/{id}");
            let selected = view.detail.as_ref().filter(|detail| detail.id == id && detail.definition.is_some());
            let tip = selected.and_then(|detail| detail.locations.iter().find(|location| location.reference == reference));
            match (&self.store, tip) {
                (Some(store), Some(tip)) if tip.tip == seen => {
                    let actor = if person.name.trim().is_empty() { person.account.trim() } else { person.name.trim() };
                    record_comment(store, id, &reference, seen, actor, text)
                }
                (Some(_), Some(_)) => CommentResult::Stale,
                _ => refuse("select a local Work Item without conflicting versions before submitting"),
            }
        } else {
            refuse("sign in to submit a Work Items comment")
        };
        let reply = CommentReply { request: request.into(), result };
        if matches!(reply.result, CommentResult::Uncertain { .. }) {
            self.uncertain_items.insert(id.into());
        }
        if matches!(reply.result, CommentResult::Recorded { .. }) {
            self.read(Some(id));
        }
        if matches!(reply.result, CommentResult::Recorded { .. } | CommentResult::Uncertain { .. }) {
            if self.comment_receipts.len() == 32 {
                self.comment_receipts.pop_front();
            }
            self.comment_receipts.push_back(reply.clone());
        }
        if let Some(view) = self.snapshot.as_mut() {
            view.comment = Some(reply);
        }
    }

    pub fn observe(&mut self, root: Option<&Path>) {
        if self.root.as_deref() == root {
            return;
        }
        self.root = root.map(Path::to_path_buf);
        self.context = self.context.wrapping_add(1);
        self.snapshot = None;
        self.comment_receipts.clear();
        self.uncertain_items.clear();
        self.read(None);
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    pub fn context(&self) -> String {
        self.context.to_string()
    }

    pub fn open(&mut self, context: &str, id: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else {
            return false;
        };
        let (Some(store), Some(item)) = (&self.store, self.discovered.iter().find(|item| item.id == id)) else {
            return false;
        };
        view.detail = Some(detail(store, item));
        true
    }

    pub fn refresh(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context) else {
            return false;
        };
        let selected = view.detail.as_ref().map(|detail| detail.id.clone());
        self.read(selected.as_deref());
        true
    }

    pub fn close(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else {
            return false;
        };
        view.detail = None;
        true
    }

    fn read(&mut self, id: Option<&str>) {
        self.store = None;
        self.discovered.clear();
        let Some(root) = self.root.as_deref().filter(|root| root.join(".git").exists()) else {
            self.snapshot = None;
            return;
        };
        let mut view = Snapshot {
            context: self.context.to_string(), items: Vec::new(), detail: None, error: None, comment: None,
        };
        let keep_legacy = self.snapshot.is_none() && root.join(super::migrate::LEGACY_DIR).is_dir();
        let store = WorkItems::open(root).and_then(|store| {
            // Decide from ref names first; no object lookup or lazy fetch is
            // needed to keep the legacy-only view in a partial clone.
            if keep_legacy && !store.has_task_refs()? {
                return Ok(None);
            }
            store.exact_local_reads().map(Some)
        });
        match store {
            Ok(None) => return,
            Ok(Some(store)) => match store.discover() {
                Ok(items) => {
                    view.items = items.iter().map(Row::from).collect();
                    view.detail = id.and_then(|id| items.iter().find(|item| item.id == id))
                        .map(|item| detail(&store, item));
                    self.store = Some(store);
                    self.discovered = items;
                }
                Err(error) => view.error = Some(error.to_string()),
            },
            Err(error) => view.error = Some(error.to_string()),
        }
        self.snapshot = Some(view);
    }
}

fn record_comment(store: &WorkItems, id: &str, reference: &str, seen: &str, actor: &str, text: &str) -> CommentResult {
    let git = store.git();
    let write = || -> Result<CommentResult, super::ActionError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_COMMENT || text.contains('\0') {
            return Err(super::ActionError::Verification(format!("a comment must contain 1–{MAX_COMMENT} characters")));
        }
        if git.is_partial_clone()? {
            return Err(super::ActionError::Verification("comments require a complete local repository".into()));
        }
        let _lock = Lock::acquire(git)?;
        action::require_no_unfinished_action(git)?;
        if git.ref_target(reference)?.as_deref() != Some(seen) {
            return Ok(CommentResult::Stale);
        }
        let configuration = git.unsafe_configuration()?;
        if !configuration.is_empty() {
            return Err(super::ActionError::UnsafeConfiguration(configuration));
        }
        let path = Item::event_path(id, &format::new_id());
        let bytes = format::event_bytes(&Event::new("comment", actor.into(), Some(text.into())))?;
        let tree = git.tree_from(Some(seen), &[(path.clone(), Some(bytes.clone()))])?;
        let commit = git.commit_object(&tree, &[seen.into()], "Work Items: record a local comment\n")?;
        if git.blob(&commit, &path)?.as_deref() != Some(bytes.as_slice()) {
            return Err(super::ActionError::Verification("the commit did not contain the comment".into()));
        }
        let update = RefUpdate { name: reference.into(), new: commit.clone(), old: seen.into() };
        // A checked-out task must be installed with its index and work tree;
        // another checkout owns its own branch publication.
        Ok(finish_comment_publication(git, update, &path, &bytes,
            |git, update| action::publish_target(git, update, &[])))
    };
    match write() {
        Ok(result) => result,
        Err(error) => {
            if matches!(&error, super::ActionError::Git(_))
                && git.ref_target(reference).is_ok_and(|tip| tip.as_deref().is_some_and(|tip| tip != seen))
            {
                CommentResult::Stale
            } else {
                CommentResult::Refused { error: error.to_string() }
            }
        }
    }
}

fn finish_comment_publication(
    git: &super::Git,
    update: RefUpdate,
    path: &str,
    bytes: &[u8],
    publish: impl FnOnce(&super::Git, RefUpdate) -> Result<(), super::ActionError>,
) -> CommentResult {
    let commit = update.new.clone();
    if let Err(error) = publish(git, update.clone()) {
        // Publishing a checked-out branch can fail *after* advancing its ref.
        // Check the exact event bytes at the current ref before offering retry.
        let original_error = error.to_string();
        match git.ref_target(&update.name) {
            Ok(Some(tip)) if tip == commit => return CommentResult::Recorded { commit, needs_recovery: true },
            Ok(Some(tip)) => match git.tree_entry(&tip, path) {
                Ok(Some((mode, blob))) if mode == "100644" && git.hash_blob(bytes).is_ok_and(|expected| expected == blob) => {
                    return CommentResult::Recorded { commit, needs_recovery: true };
                }
                Ok(None) if tip != update.old => return CommentResult::Stale,
                Ok(None) => {}
                _ => return CommentResult::Uncertain { error: original_error },
            },
            _ => return CommentResult::Uncertain { error: original_error },
        }
        return CommentResult::Refused { error: original_error };
    }
    CommentResult::Recorded { commit, needs_recovery: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::{Git, test_support::scratch_repo};

    #[test]
    fn comment_published_before_cleanup_failure_gets_a_recovery_receipt() {
        let root = scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let path = Item::event_path("t01", "comment-fixture");
        let bytes = format::event_bytes(&Event::new("comment", "Pat".into(), Some("Saved".into()))).unwrap();
        let tree = git.tree_from(Some(&base), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "comment\n").unwrap();
        let update = RefUpdate { name: "refs/heads/main".into(), old: base, new: commit.clone() };
        let receipt = finish_comment_publication(&git, update, &path, &bytes, |git, update| {
            git.update_ref(&update)?;
            Err(super::super::ActionError::Verification("cleanup interrupted".into()))
        });
        assert!(matches!(receipt, CommentResult::Recorded { ref commit, needs_recovery: true } if commit == &git.resolve("HEAD").unwrap()));
        assert_eq!(git.blob("HEAD", &path).unwrap().unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn locations(discovery: &Discovery) -> Vec<Location> {
    discovery.found.iter().map(|found| Location {
        reference: found.ref_name.clone(), tip: found.tip.clone(), error: found.error.clone(),
    }).collect()
}

impl From<&Discovery> for Row {
    fn from(discovery: &Discovery) -> Self {
        let divergent = discovery.divergent();
        let item = (!divergent && discovery.errors().is_empty())
            .then(|| discovery.found.iter().find_map(|found| found.item.as_ref())).flatten();
        Self {
            id: discovery.id.clone(), key: item.and_then(|item| item.key.clone()),
            title: item.map(|item| item.title.clone()), kind: item.map(|item| item.kind.clone()),
            divergent, locations: locations(discovery),
        }
    }
}

fn detail(store: &WorkItems, discovery: &Discovery) -> Detail {
    let mut view = Detail {
        id: discovery.id.clone(), definition: None, events: Vec::new(),
        locations: locations(discovery), error: None,
    };
    if !discovery.divergent() && discovery.errors().is_empty()
        && let Some(found) = discovery.found.first()
    {
        match store.git().is_partial_clone() {
            Ok(false) => {}
            Ok(true) => {
                view.error = Some("reading activity requires a complete local repository, not a partial clone".into());
                return view;
            }
            Err(error) => {
                view.error = Some(error.to_string());
                return view;
            }
        }
        view.definition = found.item.clone();
        match store.events_at(&discovery.id, &found.tip) {
            Ok(mut events) => {
                for event in &mut events {
                    check::label_git_check(event);
                }
                view.events = events;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
    }
    view
}
