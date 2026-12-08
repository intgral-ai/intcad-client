//! Pinned comparison state owned by the native Tickets view.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{Choice, Git, Integration, IntegrationError, Lock, WorkItems, format};
use super::integrate::{FrozenReview, publish_panel_task};
use super::panel_preview::{ComparisonPicture, ComparisonPreviewJob, is_preview_file};
use super::panel_third::ThirdEdit;

#[derive(Serialize)]
pub(super) struct Branch {
    pub(super) reference: String,
    pub(super) tip: String,
}

pub(super) fn contributions(store: &WorkItems, id: &str) -> Result<Vec<Branch>, IntegrationError> {
    let prefix = format!("refs/heads/work/{id}/");
    Ok(store.git().refs(&[prefix.trim_end_matches('/')])?.into_iter()
        .filter(|(reference, _)| reference.starts_with(&prefix))
        .map(|(reference, tip)| Branch { reference, tip }).collect())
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
    pub(super) preview: Option<ComparisonPicture>,
    pub(super) preview_pending: bool,
    pub(super) preview_error: Option<String>,
    #[serde(skip)]
    checkpoint: Option<String>,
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
    #[serde(skip)]
    review: String,
}

impl Comparison {
    pub(super) fn start(
        store: &WorkItems, item: &str, source: &Branch, target: (&str, &str),
    ) -> Result<Self, IntegrationError> {
        let mut integration = Integration::start_pinned(store.root(), (&source.reference, &source.tip), target)?;
        if integration.base_commit() == integration.source_tip() {
            return Err(IntegrationError::Invalid("the contribution is already part of this task".into()));
        }
        integration.bind_review_item(Some(item))?;
        let author = |tip| store.git().text(&["show", "-s", "--no-show-signature", "--format=%an", tip])
            .ok().filter(|name| !name.is_empty());
        let base = integration.base_commit().to_owned();
        let git = store.git().clone().exact_local_objects();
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
        let checkpoint = integration.checkpoint()?;
        Ok(Self {
            id: format::new_id(), item: item.into(), source_ref: source.reference.clone(), source_tip: source.tip.clone(),
            source_author: author(&source.tip), target_ref: target.0.into(), target_tip: target.1.into(),
            target_author: author(target.1), base, conflicts, choices_locked: false, candidate: None, published: false,
            preview: None, preview_pending: false, preview_error: None, checkpoint: Some(checkpoint), third_edit: None,
        })
    }

    pub(super) fn has_third_editor(&self) -> bool {
        self.third_edit.is_some()
    }

    pub(super) fn third_editor_storage(&self, root: &Path) -> Result<PathBuf, String> {
        let git = Git::open(root).map_err(|error| error.to_string())?;
        self.third_edit.as_ref().ok_or("no third-result editor is open")?.make_storage(&git)
    }

    pub(super) fn begin_third_edit(&mut self, root: &Path, pin: ComparisonPreviewJob, actor: &str) -> Result<PathBuf, String> {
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
        let edit = self.third_edit.as_ref().ok_or("no third-result editor is open")?;
        if edit.actor != actor {
            return Err("sign in with the account that started this third-result edit before importing it".into());
        }
        let checkpoint = self.checkpoint.as_deref().ok_or("the result is already frozen")?;
        let _pending = Integration::resume(root, checkpoint).map_err(|error| error.to_string())?;
        let git = Git::open(root).map_err(|error| error.to_string())?.exact_local_objects();
        let path = self.conflicts.iter_mut().find(|entry| entry.path == edit.path)
            .ok_or("the third result no longer matches a conflict in this comparison")?;
        let bytes = edit.saved_bytes(&git)?;
        edit.cancel(&git)?;
        path.third = Some((edit.mode.clone(), bytes));
        path.choice = Some(Side::Third);
        self.third_edit = None;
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
        Ok(ComparisonPreviewJob { git: store.git().clone(), revision: revision.clone(),
            path: path.into(), stage, mode: pin.mode.clone(), object: pin.object.clone() })
    }

    pub(super) fn choose(&mut self, path: &str, choice: &str) -> Result<(), IntegrationError> {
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
        let path = self.conflicts.iter_mut().find(|entry| entry.path == path)
            .ok_or_else(|| IntegrationError::Invalid("the path is not on this comparison".into()))?;
        path.choice = Some(side);
        path.third = None;
        Ok(())
    }

    pub(super) fn prepare(&mut self, root: &Path) -> Result<(), IntegrationError> {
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
            integration.finish_review(Some(&self.item), "Work Items: prepare a comparison result\n")
        })();
        match result {
            Ok(result) => {
                self.candidate = Some(Frozen { commit: result.commit, tree: result.tree, review: result.review });
                self.checkpoint = None;
                Ok(())
            }
            Err(error) => {
                // Keep the actual index if some choices already applied.
                let _ = integration.checkpoint();
                Err(error)
            }
        }
    }

    pub(super) fn publish(&mut self, root: &Path, seen: &str) -> Result<(), IntegrationError> {
        let candidate = self.candidate.as_ref().filter(|candidate| candidate.commit == seen)
            .ok_or_else(|| IntegrationError::Invalid("publish only the candidate shown in this comparison".into()))?;
        if self.published {
            // Duplicate delivery of this UI action is only a replay of its receipt.
            return Ok(());
        }
        let shown = FrozenReview {
            item: Some(self.item.clone()), source_ref: self.source_ref.clone(), source: self.source_tip.clone(),
            target_ref: self.target_ref.clone(), target: self.target_tip.clone(),
            commit: candidate.commit.clone(), tree: candidate.tree.clone(),
            parents: vec![self.target_tip.clone(), self.source_tip.clone()],
        };
        publish_panel_task(root, &self.item, &candidate.review, &shown)?;
        self.published = true;
        Ok(())
    }

    pub(super) fn was_published(&self) -> bool {
        self.published
    }

    pub(super) fn cancel(&mut self, root: &Path) -> Result<(), IntegrationError> {
        if self.has_third_editor() {
            return Err(IntegrationError::Invalid("close or cancel the third-result editor before closing the comparison".into()));
        }
        if let Some(checkpoint) = &self.checkpoint {
            Integration::cancel_checkpoint(root, checkpoint).map_err(|error| IntegrationError::Invalid(
                format!("{error}; private comparison checkpoint `{checkpoint}` was preserved"),
            ))?;
            self.checkpoint = None;
        }
        Ok(())
    }
}
