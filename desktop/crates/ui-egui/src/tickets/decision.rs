//! A decision review owns frozen evidence and, while previewing it, one camera.
use std::{path::PathBuf, sync::mpsc, time::Duration};

use intcad_project::work_items::{
    gate::RequirementVerdict,
    panel::{ReviewedDecisionOption, decision_option_evidence},
};
use serde_json::{Value, json};
use solidcraft_engine::geom::prelude::*;
use solidcraft_engine::render::Camera;

use super::work_items_inbox::{GoalProgress, HumanRequest, ResponseError};

pub(super) type ReviewRead = mpsc::Receiver<Result<Vec<ReviewedDecisionOption>, String>>;

pub(super) struct Review {
    pub id: String,
    pub goal: GoalProgress,
    pub request: HumanRequest,
    pub previous_rail: Option<String>,
    pub choosing: bool,
    pub visible: bool,
    read: Option<ReviewRead>,
    options: Vec<OptionView>,
    preview: Option<Preview>,
}

struct OptionView {
    checked: ReviewedDecisionOption,
    picture: Option<String>,
}

struct Preview {
    option: usize,
    camera: Camera,
    picture: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub(super) enum CameraInput {
    Orbit { dx: f64, dy: f64 },
    Pan { dx: f64, dy: f64 },
    Zoom { dy: f64 },
    Reset,
}

pub(super) enum CameraMotion {
    Orbit(f64, f64),
    Pan(f64, f64),
    Zoom(f64),
    Reset,
}

impl From<CameraInput> for CameraMotion {
    fn from(input: CameraInput) -> Self {
        match input {
            CameraInput::Orbit { dx, dy } => Self::Orbit(dx, dy),
            CameraInput::Pan { dx, dy } => Self::Pan(dx, dy),
            CameraInput::Zoom { dy } => Self::Zoom(dy),
            CameraInput::Reset => Self::Reset,
        }
    }
}

impl CameraMotion {
    pub(super) fn apply(self, camera: &mut Camera, initial: Camera) {
        match self {
            Self::Orbit(dx, dy) => crate::viewport::orbit_snapshot_camera(camera, dx, dy),
            Self::Pan(dx, dy) => camera.pan(dx.clamp(-120.0, 120.0), dy.clamp(-120.0, 120.0), 400.0),
            Self::Zoom(dy) => {
                camera.zoom_at((dy.clamp(-120.0, 120.0) * 0.0025).exp(), None);
                camera.distance = camera.distance.clamp(initial.distance * 0.6, initial.distance * 3.0);
            }
            Self::Reset => *camera = initial,
        }
        // Keep the initial centre in view even after zooming.
        let offset = camera.target - initial.target;
        let distance = offset.len();
        let limit = camera.half_height() * 0.5;
        if distance > limit {
            camera.target = initial.target + offset * (limit / distance);
        }
    }
}

impl Review {
    pub(super) fn begin(
        id: String, root: PathBuf, goal: GoalProgress, request: HumanRequest, previous_rail: Option<String>,
    ) -> Result<Self, ResponseError> {
        let goal_pin = (goal.goal.clone(), goal.seen.clone());
        let decision_pin = (request.item.clone(), request.seen.clone());
        let (send, read) = mpsc::channel();
        std::thread::Builder::new().name("work-items-decision-review".into()).spawn(move || {
            let _ = send.send(decision_option_evidence(
                &root, (&goal_pin.0, &goal_pin.1), (&decision_pin.0, &decision_pin.1),
            ));
        }).map_err(|_| ResponseError::Unavailable)?;
        Ok(Self { id, goal, request, previous_rail, choosing: false, visible: true,
            read: Some(read), options: Vec::new(), preview: None })
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        let Some(read) = &self.read else { return };
        match read.try_recv() {
            Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            result => {
                self.options = result.ok().and_then(Result::ok).unwrap_or_default().into_iter().map(|checked| {
                    let model = checked.evidence.as_ref().and_then(|evidence| evidence.model.as_ref());
                    let picture = model.and_then(|model| model.picture(&model.camera).ok());
                    OptionView { checked, picture }
                }).collect();
                self.read = None;
                ctx.request_repaint();
            }
        }
    }

    /// Neither previewing an option nor recording an answer.
    pub(super) fn idle(&self) -> bool {
        self.preview.is_none() && !self.choosing
    }

    pub(super) fn release_read(&mut self) -> Option<ReviewRead> {
        self.read.take()
    }

    pub(super) fn page(&self, current: bool, loaded: bool, read_only: bool, error: Option<ResponseError>) -> Value {
        let options: Vec<_> = self.options.iter().map(|view| {
            let option = &view.checked.alternative;
            let checks: Vec<_> = view.checked.evidence.iter().flat_map(|evidence| {
                evidence.report.requirements.iter().map(|(item, verdict, check)| {
                    let title = self.goal.requirements.iter().find(|row| &row.item == item).map(|row| row.title.as_str());
                    let waiver = evidence.waiver.as_ref().is_some_and(|waiver| waiver.requirements.contains(item));
                    let verdict = match verdict {
                        RequirementVerdict::Pass => "pass",
                        RequirementVerdict::Miss => "miss",
                        RequirementVerdict::Uncovered(_) => "uncovered",
                        RequirementVerdict::Waived { .. } => "waived",
                        RequirementVerdict::Pending => "pending",
                        RequirementVerdict::NeedsCarry | RequirementVerdict::NotInCandidate => "requirement_changed",
                        _ => "unknown",
                    };
                    json!({ "title": title, "verdict": verdict, "waiver": waiver,
                        "measured": check.as_ref().and_then(|check| check.measured),
                        "extents": check.as_ref().and_then(|check| check.extents_mm) })
                })
            }).collect();
            let ready = view.checked.evidence.as_ref().is_some_and(|evidence| evidence.requirements_current);
            json!({
                "id": option.id, "title": option.title, "note": option.note, "ready": ready,
                "requirementChanged": view.checked.evidence.as_ref().is_some_and(|evidence| evidence.requirement_changed),
                "picture": view.picture, "checks": checks,
                "canPreview": ready && view.checked.evidence.as_ref().is_some_and(|evidence| evidence.model.is_some()),
            })
        }).collect();
        let preview = self.preview.as_ref().map(|preview| json!({
            "option": self.options[preview.option].checked.alternative.id,
            "title": self.options[preview.option].checked.alternative.title,
            "picture": preview.picture, "pose": [preview.camera.yaw, preview.camera.pitch, preview.camera.distance,
                preview.camera.target.x, preview.camera.target.y, preview.camera.target.z],
        }));
        json!({
            "id": self.id, "goal": self.goal.goal, "item": self.request.item, "title": self.request.title,
            "description": self.request.description, "options": options, "preview": preview,
            "loading": self.read.is_some(), "current": current, "busy": !loaded || self.choosing, "readOnly": read_only,
            "choosing": self.choosing,
            "error": error.map(|error| crate::i18n::tr_reading(error.message_key())),
        })
    }

    pub(super) fn evidence(&self, option: &str) -> Result<&intcad_project::work_items::panel::DecisionOptionEvidence, ResponseError> {
        if !self.idle() { return Err(ResponseError::Busy); }
        self.options.iter().find(|view| view.checked.alternative.id == option)
            .and_then(|view| view.checked.evidence.as_ref()).filter(|evidence| evidence.requirements_current)
            .ok_or(ResponseError::Changed)
    }

    pub(super) fn preview(&mut self, option: &str) -> Result<(), ResponseError> {
        let model = self.evidence(option)?.model.as_ref().ok_or(ResponseError::Unavailable)?;
        let camera = model.camera;
        let option = self.options.iter().position(|view| view.checked.alternative.id == option)
            .ok_or(ResponseError::Changed)?;
        self.preview = Some(Preview { option, camera, picture: self.options[option].picture.clone() });
        Ok(())
    }

    pub(super) fn move_camera(&mut self, option: &str, motion: CameraMotion) -> Result<(), ResponseError> {
        let preview = self.preview.as_mut().ok_or(ResponseError::Changed)?;
        let option_view = &self.options[preview.option];
        if option_view.checked.alternative.id != option { return Err(ResponseError::Changed); }
        let model = option_view.checked.evidence.as_ref().and_then(|evidence| evidence.model.as_ref()).ok_or(ResponseError::Unavailable)?;
        let previous = preview.camera;
        if matches!(motion, CameraMotion::Reset) {
            preview.camera = model.camera;
            preview.picture = option_view.picture.clone();
            return Ok(());
        }
        motion.apply(&mut preview.camera, model.camera);
        if preview.camera != previous && let Ok(picture) = model.picture(&preview.camera) {
            preview.picture = Some(picture);
        }
        Ok(())
    }

    pub(super) fn close_preview(&mut self, option: &str) -> Result<(), ResponseError> {
        let preview = self.preview.as_ref().ok_or(ResponseError::Changed)?;
        if self.options[preview.option].checked.alternative.id != option { return Err(ResponseError::Changed); }
        self.preview = None;
        Ok(())
    }
}
