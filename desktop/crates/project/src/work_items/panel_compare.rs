//! Pinned comparison state owned by the native Tickets view.

use std::path::Path;

use serde::Serialize;

use super::{Choice, Integration, IntegrationError, WorkItems, format};
use super::panel_preview::{self, ComparisonGeometry, Picture};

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
    pub(super) preview: Option<Picture>,
    #[serde(skip)]
    checkpoint: Option<String>,
}

#[derive(Serialize)]
struct PathChoice {
    path: String,
    stages: Vec<StagePreview>,
    choice: Option<Side>,
}

#[derive(Serialize)]
struct StagePreview {
    stage: u8,
    mode: String,
    object: String,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Current,
    Incoming,
}

#[derive(Serialize)]
struct Frozen {
    commit: String,
    tree: String,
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
        let conflicts = integration.conflicts()?.into_iter().map(|conflict| PathChoice {
            path: conflict.path,
            stages: conflict.stages.into_iter().map(|stage| StagePreview {
                stage: stage.stage, mode: stage.mode, object: stage.object,
            }).collect(),
            choice: None,
        }).collect();
        let base = integration.base_commit().to_owned();
        let checkpoint = integration.checkpoint()?;
        Ok(Self {
            id: format::new_id(), item: item.into(), source_ref: source.reference.clone(), source_tip: source.tip.clone(),
            source_author: author(&source.tip), target_ref: target.0.into(), target_tip: target.1.into(),
            target_author: author(target.1), base, conflicts, choices_locked: false, candidate: None,
            preview: None, checkpoint: Some(checkpoint),
        })
    }

    pub(super) fn geometry(&self, store: &WorkItems, path: &str, stage: u8) -> Result<ComparisonGeometry, String> {
        let revision = match stage {
            1 => &self.base,
            2 => &self.target_tip,
            3 => &self.source_tip,
            _ => return Err("choose an ancestor, current, or incoming stage".into()),
        };
        let pin = self.conflicts.iter().find(|entry| entry.path == path)
            .and_then(|entry| entry.stages.iter().find(|pin| pin.stage == stage))
            .ok_or("this comparison has no file at the selected stage")?;
        panel_preview::geometry(store.git(), revision, path, &pin.mode, &pin.object)
    }

    pub(super) fn choose(&mut self, path: &str, choice: &str) -> Result<(), IntegrationError> {
        if self.choices_locked {
            return Err(IntegrationError::Invalid("the choices are fixed once preparation starts; cancel and reopen to change them".into()));
        }
        let side = match choice {
            "current" => Side::Current,
            "incoming" => Side::Incoming,
            _ => return Err(IntegrationError::Invalid("choose the current or incoming file".into())),
        };
        let path = self.conflicts.iter_mut().find(|entry| entry.path == path)
            .ok_or_else(|| IntegrationError::Invalid("the path is not on this comparison".into()))?;
        path.choice = Some(side);
        Ok(())
    }

    pub(super) fn prepare(&mut self, root: &Path) -> Result<(), IntegrationError> {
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
                let side = self.conflicts.iter().find(|path| path.path == conflict.path).and_then(|path| path.choice)
                    .ok_or_else(|| IntegrationError::Unresolved(vec![conflict.path.clone()]))?;
                integration.resolve(&conflict.path, match side { Side::Current => Choice::Current, Side::Incoming => Choice::Incoming })?;
            }
            integration.finish_review(Some(&self.item), "Work Items: prepare a comparison result\n")
        })();
        match result {
            Ok(result) => {
                self.candidate = Some(Frozen { commit: result.commit, tree: result.tree });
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

    pub(super) fn cancel(&mut self, root: &Path) -> Result<(), IntegrationError> {
        if let Some(checkpoint) = &self.checkpoint {
            Integration::cancel_checkpoint(root, checkpoint).map_err(|error| IntegrationError::Invalid(
                format!("{error}; private comparison checkpoint `{checkpoint}` was preserved"),
            ))?;
            self.checkpoint = None;
        }
        Ok(())
    }
}
