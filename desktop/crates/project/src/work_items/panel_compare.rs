//! Pinned comparison state owned by the native Tickets view.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{Choice, Git, GitError, Integration, IntegrationError, Lock, WorkItems, format};
use super::deliver::{self, Confirm, Delivery};
use super::integrate::{FrozenReview, publish_panel_task};
use super::panel_delivery::{self, ReviewFile};
use super::panel_preview::{ComparisonPicture, ComparisonPreviewJob, is_preview_file};
use super::panel_third::ThirdEdit;

#[derive(Serialize)]
pub(super) struct Branch {
    pub(super) reference: String,
    pub(super) tip: String,
}

/// A local delivery destination. `open` means this window's project checkout has it checked
/// out, so confirming will install the delivered files there and reload the session.
#[derive(Clone, Serialize)]
pub(super) struct DeliveryTarget {
    pub(super) reference: String,
    pub(super) tip: String,
    pub(super) open: bool,
    #[serde(skip)]
    pub(super) main: bool,
    pub(super) destination: Option<super::panel_goal::DeliveryDestination>,
}

/// A contribution branch with the person it is named for and the latest author.
#[derive(Clone, Serialize)]
pub(super) struct Contribution {
    pub(super) reference: String,
    pub(super) tip: String,
    pub(super) label: Option<String>,
    pub(super) author: Option<String>,
    /// Git registers a worktree for this exact branch and its folder holds the design file.
    pub(super) open: bool,
}

/// Labels and authors already read for one `(reference, tip)`, so a snapshot or a refresh does
/// not run Git again for every row on the owner thread. Bounded; a full cache starts over.
pub(super) type ContributionCache = HashMap<(String, String), (Option<String>, Option<String>)>;

/// More rows than a person can reasonably compare; beyond it the cache is emptied, not grown.
const MAX_CONTRIBUTION_CACHE: usize = 256;
/// A person's name is shown beside their contribution; a hostile commit can make it arbitrarily
/// long or multi-line.
const MAX_AUTHOR_CHARS: usize = 64;
const START_SUBJECT: &str = "Work Items: start contribution";
/// The newest commits one label lookup reads. The branch's start commit is normally the first,
/// and a bounded look keeps a hostile or enormous history from stalling the snapshot.
const MAX_LABEL_COMMITS: usize = 512;

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn contributions(
    store: &WorkItems,
    id: &str,
    cache: &mut ContributionCache,
) -> Result<Vec<Contribution>, IntegrationError> {
    // The project-layer test callers keep the one short owner-thread budget. The page's own
    // reads use `contributions_bounded` with the one 60 s/2048 off-thread scan budget.
    let bounded = store.git().bounded_reads(Instant::now() + Duration::from_secs(5), 512);
    contributions_bounded(&bounded, id, cache)
}

/// The contribution rows read through a caller-owned bounded handle. Every Git read here uses
/// that one budget, and a failure is returned instead of looking like an empty result.
pub(super) fn contributions_bounded(
    git: &Git,
    id: &str,
    cache: &mut ContributionCache,
) -> Result<Vec<Contribution>, IntegrationError> {
    let prefix = format!("refs/heads/work/{id}/");
    let task = WorkItems::task_ref_for(id);
    let task_tip = git.ref_target(&task)?;
    let design = match task_tip.as_deref().map(|tip| super::contribution::primary_design(git, tip)) {
        None => None,
        Some(Ok(design)) => Some(design),
        // A missing design is optional for a row; a failed Git read is not.
        Some(Err(super::contribution::ContributionError::Git(error))) => return Err(IntegrationError::Git(error)),
        Some(Err(_)) => None,
    };
    let worktrees = git.worktrees()?;
    let mut rows = Vec::new();
    for (reference, tip) in git.refs(&[prefix.trim_end_matches('/')])? {
        if !reference.starts_with(&prefix) || !contribution_uuid(&reference[prefix.len()..]) {
            continue;
        }
        let (label, author) = cached_contribution(git, cache, &reference, &tip, &task)?;
        // The window's own checkout is not a copy it can open again.
        let open = design.as_ref().is_some_and(|design| worktrees.iter().any(|entry| {
            entry.branch.as_deref() == Some(reference.as_str())
                && !super::contribution::same_path(&entry.path, git.root())
                && copy_present(&entry.path, design)
        }));
        rows.push(Contribution { reference, tip, label, author, open });
    }
    Ok(rows)
}

/// Whether one registered worktree folder holds the project's primary design as real files.
fn copy_present(directory: &Path, design: &str) -> bool {
    let Ok(root) = std::fs::symlink_metadata(directory) else { return false };
    if !root.is_dir() || root.file_type().is_symlink() || super::git::metadata_is_reparse(&root) {
        return false;
    }
    std::fs::symlink_metadata(directory.join(design)).is_ok_and(|metadata| {
        metadata.is_file() && !metadata.file_type().is_symlink() && !super::git::metadata_is_reparse(&metadata)
    })
}

/// The label and author for one contribution row, from `(reference, tip)` when already read.
/// `git` must carry a history budget. Only a successful read is cached: a failure or limit is
/// returned and never becomes an authoritative "no label".
pub(super) fn cached_contribution(
    git: &Git,
    cache: &mut ContributionCache,
    reference: &str,
    tip: &str,
    task: &str,
) -> Result<(Option<String>, Option<String>), GitError> {
    let key = (reference.to_string(), tip.to_string());
    if let Some(cached) = cache.get(&key) {
        return Ok(cached.clone());
    }
    let label = contribution_label_read(git, reference, task)?;
    let author = latest_author_read(git, tip)?;
    if cache.len() >= MAX_CONTRIBUTION_CACHE {
        cache.clear();
    }
    cache.insert(key, (label.clone(), author.clone()));
    Ok((label, author))
}

/// Whether `name` is a canonical version-4 UUID, the only contribution segment this release
/// writes. A branch such as `work/t01/feature` is someone else's branch, not a contribution.
pub(super) fn contribution_uuid(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            14 => byte.eq_ignore_ascii_case(&b'4'),
            19 => matches!(*byte, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
            _ => byte.is_ascii_hexdigit(),
        })
}

/// The item id in a `refs/heads/work/<item>/<uuid>` reference, when the UUID is canonical.
fn contribution_item(reference: &str) -> Option<&str> {
    let rest = reference.strip_prefix("refs/heads/work/")?;
    let (item, uuid) = rest.split_once('/')?;
    (format::safe_id(item).is_ok() && contribution_uuid(uuid)).then_some(item)
}

/// The label lives on the start commit, found by its shape anywhere in the contribution branch's
/// bounded history: the subject `Work Items: start contribution`, exactly one label trailer, one
/// parent, the parent's tree, and a parent that holds this item's definition (a Work Item task
/// tip). The shape survives publication, when the task contains the start commit and a plain
/// `rev-list <ref> --not task` is empty. Reads are bounded; a limited or malformed read leaves
/// the row unlabelled rather than failing the snapshot.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn contribution_label(git: &Git, reference: &str, task: &str) -> Option<String> {
    contribution_label_read(git, reference, task).ok().flatten()
}

fn contribution_label_read(git: &Git, reference: &str, task: &str) -> Result<Option<String>, GitError> {
    let Some(item) = contribution_item(reference) else { return Ok(None) };
    let _ = task;
    let count = format!("--max-count={MAX_LABEL_COMMITS}");
    let output = git.text(&[
        "log", "--topo-order", &count, "--no-show-signature",
        "--format=%x1e%H%x1f%T%x1f%P%x1f%s%x1f%(trailers:key=IntCAD-Contribution-Label,valueonly)",
        reference,
    ])?;
    let mut trees: HashMap<String, String> = HashMap::new();
    let mut records: Vec<(String, String, String)> = Vec::new();
    for record in output.split('\u{1e}').skip(1) {
        let fields: Vec<&str> = record.splitn(5, '\u{1f}').collect();
        if fields.len() != 5 {
            continue;
        }
        let hash = fields[0].trim().to_string();
        let tree = fields[1].trim().to_string();
        let parent = fields[2].split_whitespace().collect::<Vec<_>>();
        let subject = fields[3];
        let trailers = fields[4].trim_end_matches(['\r', '\n']);
        if !object_id(&hash) || !object_id(&tree) {
            continue;
        }
        if subject == START_SUBJECT && parent.len() == 1 && object_id(parent[0]) {
            records.push((tree.clone(), parent[0].to_string(), trailers.to_string()));
        }
        trees.insert(hash, tree);
    }
    let mut label = None;
    for (tree, parent, trailers) in records {
        // Topo order is newest first; the last matching record is the branch's oldest start.
        let parent_tree = match trees.get(&parent) {
            Some(tree) => Some(tree.clone()),
            None => git.text(&["show", "-s", "--no-show-signature", "--format=%T", &parent])?
                .trim().to_string().into(),
        };
        if parent_tree.as_deref() != Some(tree.as_str()) {
            continue;
        }
        let mut lines = trailers.lines().filter(|line| !line.trim().is_empty());
        let (Some(raw), None) = (lines.next(), lines.next()) else { continue };
        let Some(clean) = sanitize_label(raw) else { continue };
        // The parent must be a Work Item task tip: it holds this item's definition. A branch
        // built from `main` with the same empty commit shape is not a contribution.
        let Some((mode, blob)) = git.tree_entry(&parent, &format::Item::path(item))? else { continue };
        if !matches!(mode.as_str(), "100644" | "100755") {
            continue;
        }
        let bytes = git.history_blob(&blob)?;
        let Ok(found) = format::parse_item(&bytes) else { continue };
        if found.id != item {
            continue;
        }
        label = Some(clean);
    }
    Ok(label)
}

fn object_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// One trimmed line of at most 64 characters, with no control, bidi, format or line-separator
/// characters. The write side and the read side share this one rule.
pub(super) fn sanitize_label(raw: &str) -> Option<String> {
    let label = raw.trim();
    (!label.is_empty()
        && label.chars().count() <= 64
        && !label.chars().any(|character| character.is_control() || is_bidi_or_format(character)))
        .then(|| label.to_owned())
}

/// The characters that can reorder or hide the text around a label. Unicode `Cf` has no stable
/// standard-library predicate, so the format characters this page can meet are named here.
pub(super) fn is_bidi_or_format(character: char) -> bool {
    matches!(character,
        '\u{00ad}' | '\u{061c}' | '\u{070f}' | '\u{0890}'..='\u{0891}' | '\u{08e2}' | '\u{180e}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2028}' | '\u{2029}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
        | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
}

fn latest_author_read(git: &Git, tip: &str) -> Result<Option<String>, GitError> {
    let name = git.text(&["show", "-s", "--no-show-signature", "--format=%an", tip])?;
    let name = name.trim();
    if name.is_empty()
        || name.chars().any(|character| character.is_control() || is_bidi_or_format(character))
    {
        return Ok(None);
    }
    Ok(Some(name.chars().take(MAX_AUTHOR_CHARS).collect()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Comparison {
    pub(super) id: String,
    item: String,
    source_ref: String,
    source_tip: String,
    source_author: Option<String>,
    target_ref: String,
    target_tip: String,
    target_author: Option<String>,
    base: String,
    conflicts: Vec<PathChoice>,
    choices_locked: bool,
    candidate: Option<Frozen>,
    published: bool,
    formal_delivery: bool,
    delivery: Option<Delivery>,
    delivery_blocked: bool,
    pub(super) preview: Option<ComparisonPicture>,
    pub(super) preview_pending: bool,
    pub(super) preview_error: Option<super::PageError>,
    #[serde(skip)]
    checkpoint: Option<String>,
    /// The saved state this comparison last saw; a write is refused if another window changed it.
    #[serde(skip)]
    checkpoint_snapshot: Option<String>,
    #[serde(skip)]
    read_only: bool,
    #[serde(skip)]
    third_edit: Option<ThirdEdit>,
}

#[derive(Serialize)]
struct PathChoice {
    path: String,
    stages: Vec<StagePreview>,
    choice: Option<Side>,
    #[serde(skip)]
    third: Option<(String, Vec<u8>)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StagePreview {
    stage: u8,
    mode: String,
    object: String,
    can_preview: Option<bool>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Current,
    Incoming,
    Third,
}

#[derive(Serialize)]
struct Frozen {
    commit: String,
    tree: String,
    files: Option<Vec<ReviewFile>>,
    models: Option<Vec<ReviewFile>>,
    #[serde(skip)]
    review: String,
    #[serde(skip)]
    parents: Vec<String>,
    #[serde(skip)]
    reviewer: String,
}

impl Comparison {
    pub(super) fn start(
        store: &WorkItems, item: &str, source: &Branch, target: (&str, &str), formal_delivery: bool,
    ) -> Result<Self, IntegrationError> {
        let saved = Integration::find_checkpoint(store.git(), item, (&source.reference, &source.tip), target)?;
        Self::open(store, item, source, target, formal_delivery, saved)
    }

    pub(super) fn open(
        store: &WorkItems, item: &str, source: &Branch, target: (&str, &str), formal_delivery: bool,
        saved: Option<String>,
    ) -> Result<Self, IntegrationError> {
        // A review of the same unchanged task whose delivery was undone is refused before any
        // scratch worktree exists, so the page offers no freeze control the host would reject.
        if formal_delivery
            && super::deliver::prior_delivery(store.git(), item, target.0, target.1, &source.tip)?
                == Some(super::deliver::PriorDelivery::Undone)
        {
            return Err(IntegrationError::DeliveryUndone {
                source: source.tip.clone(),
                target: target.0.to_string(),
            });
        }
        let source_pin = (source.reference.as_str(), source.tip.as_str());
        let mut integration = match &saved {
            Some(id) => {
                let integration = Integration::resume(store.root(), id)?;
                if !integration.matches_pins(source_pin, target) {
                    return Err(IntegrationError::Invalid("the saved comparison changed; open it again".into()));
                }
                integration
            }
            None => Integration::start_pinned(store.root(), source_pin, target)?,
        };
        if !formal_delivery && integration.base_commit() == integration.source_tip() {
            return Err(IntegrationError::Invalid("the contribution is already part of this task".into()));
        }
        integration.bind_review_item(Some(item))?;
        let author = |tip| store.git().text(&["show", "-s", "--no-show-signature", "--format=%an", tip])
            .ok().filter(|name| !name.is_empty());
        let base = integration.base_commit().to_owned();
        let git = store.git().operation().exact_local_objects();
        let conflicts = integration.conflicts()?.into_iter().map(|conflict| {
            let stages = conflict.stages.into_iter().map(|stage| {
                let revision = match stage.stage {
                    1 => &base,
                    2 => target.1,
                    3 => &source.tip,
                    _ => "",
                };
                let can_preview = is_preview_file(&conflict.path, &stage.mode).then(|| matches!(
                    git.tree_entry(revision, &conflict.path),
                    Ok(Some((mode, object))) if mode == stage.mode && object == stage.object
                ));
                StagePreview { stage: stage.stage, mode: stage.mode, object: stage.object, can_preview }
            }).collect();
            PathChoice { path: conflict.path, stages, choice: None, third: None }
        }).collect();
        let checkpoint_snapshot = integration.snapshot_id()?;
        let checkpoint = match saved {
            Some(id) => id,
            None => integration.checkpoint()?,
        };
        Ok(Self {
            id: format::new_id(), item: item.into(), source_ref: source.reference.clone(), source_tip: source.tip.clone(),
            source_author: author(&source.tip), target_ref: target.0.into(), target_tip: target.1.into(),
            target_author: author(target.1), base, conflicts, choices_locked: false, candidate: None, published: false,
            formal_delivery, delivery: None, delivery_blocked: false,
            preview: None, preview_pending: false, preview_error: None, checkpoint: Some(checkpoint),
            checkpoint_snapshot: Some(checkpoint_snapshot),
            read_only: false, third_edit: None,
        })
    }

    pub(super) fn make_read_only(&mut self) {
        self.read_only = true;
    }

    fn require_writable(&self) -> Result<(), IntegrationError> {
        if self.read_only {
            return Err(IntegrationError::Invalid("bring the destination changes into the goal to resolve them".into()));
        }
        Ok(())
    }

    pub(super) fn has_third_editor(&self) -> bool {
        self.third_edit.is_some()
    }

    pub(super) fn third_editor_storage(&self, root: &Path) -> Result<PathBuf, String> {
        let git = Git::open(root).map_err(|error| error.to_string())?;
        self.third_edit.as_ref().ok_or("no third-result editor is open")?.make_storage(&git)
    }

    pub(super) fn begin_third_edit(&mut self, root: &Path, pin: ComparisonPreviewJob, actor: &str) -> Result<PathBuf, String> {
        self.require_writable().map_err(|error| error.to_string())?;
        if self.choices_locked || self.has_third_editor() {
            return Err("close the third-result editor or reopen the comparison before starting another edit".into());
        }
        let checkpoint = self.checkpoint.as_deref().ok_or("the result is already frozen")?;
        let _pending = Integration::resume(root, checkpoint).map_err(|error| error.to_string())?;
        let edit = ThirdEdit::start(pin, actor)?;
        let file = edit.file();
        self.third_edit = Some(edit);
        Ok(file)
    }

    pub(super) fn accept_third_edit(&mut self, root: &Path, actor: &str) -> Result<(), String> {
        let checkpoint = self.checkpoint.as_deref().ok_or("the result is already frozen")?.to_owned();
        let (path_name, mode, bytes, checkpoint_snapshot) = {
            let edit = self.third_edit.as_ref().ok_or("no third-result editor is open")?;
            if edit.actor != actor {
                return Err("sign in with the account that started this third-result edit before importing it".into());
            }
            let git = Git::open(root).map_err(|error| error.to_string())?.exact_local_objects();
            let bytes = edit.saved_bytes(&git)?;
            // Keep the imported result in the saved comparison's own index before the editor
            // copy goes away, so leaving and reopening the comparison keeps it. Refuse when
            // another window changed the saved comparison since this one looked.
            let expected = self.checkpoint_snapshot.clone().ok_or("the comparison has no saved state")?;
            let mut integration = Integration::resume_pinned(root, &checkpoint, &expected)
                .map_err(|error| error.to_string())?;
            integration.stage_validated_model(&edit.path, &edit.mode, &bytes).map_err(|error| error.to_string())?;
            let next = integration.snapshot_id().map_err(|error| error.to_string())?;
            integration.checkpoint().map_err(|error| error.to_string())?;
            edit.cancel(&git)?;
            (edit.path.clone(), edit.mode.clone(), bytes, next)
        };
        let path = self.conflicts.iter_mut().find(|entry| entry.path == path_name)
            .ok_or("the third result no longer matches a conflict in this comparison")?;
        path.third = Some((mode, bytes));
        path.choice = Some(Side::Third);
        self.third_edit = None;
        self.checkpoint_snapshot = Some(checkpoint_snapshot);
        Ok(())
    }

    pub(super) fn cancel_third_edit(&mut self, root: &Path) -> Result<(), String> {
        let edit = self.third_edit.as_ref().ok_or("no third-result editor is open")?;
        let git = Git::open(root).map_err(|error| error.to_string())?.exact_local_objects();
        let _guard = Lock::acquire(&git).map_err(|error| error.to_string())?;
        edit.cancel(&git)?;
        self.third_edit = None;
        Ok(())
    }

    pub(super) fn preview_job(&self, store: &WorkItems, path: &str, stage: u8) -> Result<ComparisonPreviewJob, String> {
        if stage == 4 && self.formal_delivery {
            let candidate = self.candidate.as_ref().ok_or("prepare a delivery candidate first")?;
            let file = candidate.models.as_ref().and_then(|models| models.iter().find(|file| file.path == path))
                .ok_or("this candidate path has no native geometry preview")?;
            let object = file.object.as_ref().ok_or("the candidate removed this file")?;
            return Ok(ComparisonPreviewJob { git: store.git().operation(), revision: candidate.commit.clone(),
                path: path.into(), stage, mode: file.mode.clone(), object: object.clone() });
        }
        let revision = match stage {
            1 => &self.base,
            2 => &self.target_tip,
            3 => &self.source_tip,
            _ => return Err("choose an ancestor, current, or incoming stage".into()),
        };
        let pin = self.conflicts.iter().find(|entry| entry.path == path)
            .and_then(|entry| entry.stages.iter().find(|pin| pin.stage == stage))
            .ok_or("this comparison has no file at the selected stage")?;
        if pin.can_preview != Some(true) {
            return Err("the stage cannot be matched to a native file at this path in its pinned commit".into());
        }
        Ok(ComparisonPreviewJob { git: store.git().operation(), revision: revision.clone(),
            path: path.into(), stage, mode: pin.mode.clone(), object: pin.object.clone() })
    }

    pub(super) fn choose(&mut self, root: &Path, path: &str, choice: &str) -> Result<(), IntegrationError> {
        self.require_writable()?;
        if self.choices_locked {
            return Err(IntegrationError::Invalid("the choices are fixed once preparation starts; cancel and reopen to change them".into()));
        }
        if self.has_third_editor() {
            return Err(IntegrationError::Invalid("finish or cancel the third-result editor before changing file choices".into()));
        }
        let side = match choice {
            "current" => Side::Current,
            "incoming" => Side::Incoming,
            _ => return Err(IntegrationError::Invalid("choose the current or incoming file".into())),
        };
        let checkpoint = self.checkpoint.as_deref().ok_or_else(|| IntegrationError::Invalid("the result is already frozen".into()))?.to_owned();
        let expected = self.checkpoint_snapshot.clone()
            .ok_or_else(|| IntegrationError::Invalid("the comparison has no saved state".into()))?;
        let entry = self.conflicts.iter_mut().find(|entry| entry.path == path)
            .ok_or_else(|| IntegrationError::Invalid("the path is not on this comparison".into()))?;
        let imported = entry.third.take().is_some();
        entry.choice = Some(side);
        // Every side change is pinned to the state this comparison saw: a stale page may not
        // overwrite another window's imported edit, and its own import must be put back first.
        let mut integration = Integration::resume_pinned(root, &checkpoint, &expected)?;
        if imported {
            integration.restore_conflict(path)?;
            self.checkpoint_snapshot = Some(integration.snapshot_id()?);
            integration.checkpoint()?;
        }
        Ok(())
    }

    pub(super) fn prepare(&mut self, root: &Path, actor: &super::Actor) -> Result<(), IntegrationError> {
        self.require_writable()?;
        if self.has_third_editor() {
            return Err(IntegrationError::Invalid("finish or cancel the third-result editor before preparing".into()));
        }
        let unresolved: Vec<_> = self.conflicts.iter().filter(|path| path.choice.is_none())
            .map(|path| path.path.clone()).collect();
        if !unresolved.is_empty() {
            return Err(IntegrationError::Unresolved(unresolved));
        }
        let checkpoint = self.checkpoint.as_deref().ok_or_else(|| IntegrationError::Invalid("the result is already frozen".into()))?;
        let mut integration = Integration::resume(root, checkpoint)?;
        integration.bind_actor(actor);
        self.choices_locked = true;
        let result = (|| {
            for conflict in integration.conflicts()? {
                let path = self.conflicts.iter().find(|path| path.path == conflict.path)
                    .ok_or_else(|| IntegrationError::Unresolved(vec![conflict.path.clone()]))?;
                match path.choice {
                    Some(Side::Current) => { integration.resolve(&conflict.path, Choice::Current)?; }
                    Some(Side::Incoming) => { integration.resolve(&conflict.path, Choice::Incoming)?; }
                    Some(Side::Third) => {
                        let (mode, bytes) = path.third.as_ref()
                            .ok_or_else(|| IntegrationError::Unresolved(vec![conflict.path.clone()]))?;
                        integration.stage_validated_model(&conflict.path, mode, bytes)?;
                    }
                    None => return Err(IntegrationError::Unresolved(vec![conflict.path])),
                }
            }
            integration.finish_panel_review(root, &self.item, actor, "Work Items: prepare a comparison result\n")
        })();
        match result {
            Ok(result) => {
                self.checkpoint = None;
                let mut candidate = Frozen { commit: result.commit, tree: result.tree, review: result.review,
                    parents: result.parents, reviewer: actor.label(), files: None, models: None };
                if self.formal_delivery {
                    let validation = (|| {
                        let git = Git::open(root)?.exact_local_objects();
                        candidate.files = Some(panel_delivery::changes(&git, &self.target_tip, &candidate.tree)?);
                        candidate.models = Some(panel_delivery::validated_models(&git, &candidate.commit)?);
                        Ok(())
                    })();
                    self.candidate = Some(candidate);
                    return validation;
                }
                self.candidate = Some(candidate);
                Ok(())
            }
            Err(error) => {
                // Keep the actual index if some choices already applied.
                let _ = integration.checkpoint();
                Err(error)
            }
        }
    }

    pub(super) fn publish(&mut self, root: &Path, seen: &str, actor: &super::Actor) -> Result<bool, IntegrationError> {
        if self.formal_delivery {
            return Err(IntegrationError::Invalid("use the formal delivery confirmation for this comparison".into()));
        }
        let candidate = self.candidate.as_ref().filter(|candidate| candidate.commit == seen)
            .ok_or_else(|| IntegrationError::Invalid("publish only the candidate shown in this comparison".into()))?;
        if self.published {
            // Duplicate delivery of this UI action is only a replay of its receipt.
            return Ok(false);
        }
        let shown = self.review(candidate);
        publish_panel_task(root, actor, &self.item, &candidate.review, &shown)?;
        self.published = true;
        Ok(true)
    }

    fn review(&self, candidate: &Frozen) -> FrozenReview {
        FrozenReview {
            item: Some(self.item.clone()), source_ref: self.source_ref.clone(), source: self.source_tip.clone(),
            target_ref: self.target_ref.clone(), target: self.target_tip.clone(),
            commit: candidate.commit.clone(), tree: candidate.tree.clone(),
            parents: candidate.parents.clone(),
        }
    }

    pub(super) fn confirm_delivery(&mut self, root: &Path, expected: &str, tree: &str, actor: &super::Actor) -> Result<super::panel::ComparisonDeliveryOutcome, super::panel::ComparisonFailure> {
        use super::panel::ComparisonDeliveryOutcome;
        let candidate = self.candidate.as_ref().filter(|candidate| self.formal_delivery
            && candidate.models.is_some() && candidate.tree == tree && self.target_tip == expected)
            .ok_or_else(|| super::panel::ComparisonFailure::message(super::RefusalReason::NotReady, "confirm only a validated frozen delivery and the target version shown in this comparison"))?;
        if candidate.reviewer != actor.label() {
            return Err(super::panel::ComparisonFailure::message(super::RefusalReason::SignIn, "sign in with the account that prepared this delivery review"));
        }
        if self.delivery.is_some() {
            return Ok(ComparisonDeliveryOutcome::Replayed);
        }
        if self.delivery_blocked {
            return Err(super::panel::ComparisonFailure::message(super::RefusalReason::ItemNoLongerListed, "this delivery review is no longer eligible; close it and review again"));
        }
        let shown = self.review(candidate);
        let confirm = Confirm { review: candidate.review.clone(), item: self.item.clone(),
            source: self.source_tip.clone(), target_ref: self.target_ref.clone(), target: self.target_tip.clone(),
            candidate: candidate.tree.clone() };
        // Any failed attempt requires a fresh review, even if a branch later
        // returns to its previous OID. Do not rebase or retry the old approval.
        self.delivery_blocked = true;
        self.delivery = Some(deliver::deliver_panel(root, &confirm, &shown, actor)
            .map_err(|failure| {
                let delivery_attempt = failure.proposal.map(|proposal| Box::new(super::panel::ComparisonDelivery {
                    item: self.item.clone(), target: proposal.target, commit: proposal.commit,
                    receipt: proposal.receipt, paths: Vec::new(),
                }));
                super::panel::ComparisonFailure {
                    delivery_attempt,
                    ..super::panel::ComparisonFailure::from_delivery(failure.error)
                }
            })?);
        Ok(ComparisonDeliveryOutcome::Recorded { root: root.to_owned() })
    }

    pub(super) fn was_published(&self) -> bool {
        self.published || self.delivery.is_some()
    }

    pub(super) fn target_ref(&self) -> &str {
        &self.target_ref
    }

    /// Files a delivery installed in this window's checkout, for the session reload.
    pub(super) fn delivered_paths(&self) -> Option<&[String]> {
        self.delivery.as_ref().filter(|delivery| delivery.checked_out).map(|delivery| delivery.paths.as_slice())
    }

    /// The verified delivery this comparison recorded, if its confirmation succeeded.
    pub(super) fn delivery(&self) -> Option<&Delivery> {
        self.delivery.as_ref()
    }

    /// The Work Item this comparison supports.
    pub(super) fn item(&self) -> &str {
        &self.item
    }
}
