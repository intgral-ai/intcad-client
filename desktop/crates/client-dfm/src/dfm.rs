//! The App-side DFM entry: native sheet facts, the pure rule crate, one structured report.
//!
//! No OCP, no network and no files. The live document is only read through [`SheetBody`]; the
//! rule crate decides on the facts and data it is given.

// The run record, profile compilation and the private worker are desktop-only: there is no
// browser worker or project folder in this Client slice.
#[cfg(not(target_arch = "wasm32"))]
pub mod compile;
#[cfg(not(target_arch = "wasm32"))]
pub mod findings;
#[cfg(not(target_arch = "wasm32"))]
pub mod run;
#[cfg(not(target_arch = "wasm32"))]
pub mod runner;
#[cfg(not(target_arch = "wasm32"))]
pub mod service;
pub mod test_sync;
#[cfg(not(target_arch = "wasm32"))]
pub mod worker;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use solidcraft_dfm_rules::{
    BendFact as RuleBend, BendGap as RuleGap, CheckInput, CountersinkFact as RuleCountersink, Declared, EdgeKind as RuleEdgeKind, Facts as RuleFacts,
    HoleFact as RuleHole, ModelRef, Override, Profile, Recognition as RuleRecognition, Report,
};
use solidcraft_doc::sheet::SheetBody;
use crate::sheet_dfm;

/// What can stop the App entry before a report exists.
#[derive(Debug, thiserror::Error)]
pub enum DfmError {
    #[error("sheet facts: {0}")]
    Facts(String),
    #[error("rule layer: {0}")]
    Rules(String),
    #[error("parameters: {0}")]
    Parameters(String),
    /// The sheet cannot be checked, but that is not an input error: the caller shows "not covered".
    #[error("{0}")]
    Unsupported(String),
}

/// The facts the App measured, kept so the caller can store them beside the report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DfmOutcome {
    pub facts: sheet_dfm::SheetFacts,
    pub report: Report,
}

/// The parameters of one `dfm.sheet` check. They are frozen in the validation profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SheetCheckParameters {
    /// The sheet's index in the evaluated model, so a renamed body cannot select another one.
    pub sheet: usize,
    /// The body name, checked against the index; a mismatch is an error, not a silent pick.
    pub body: String,
    pub declared: Declared,
    pub generic: Profile,
    #[serde(default)]
    pub shop: Option<Profile>,
    #[serde(default)]
    pub overrides: Vec<Override>,
    /// The project's declared critical hole-to-hole dimensions, frozen into this check.
    #[serde(default)]
    pub critical: Vec<solidcraft_dfm_rules::Critical>,
    #[serde(default)]
    pub model: ModelRef,
    /// The selector the App used, for the report: `native` or `converted <digest>`.
    #[serde(default)]
    pub source: String,
}

impl SheetCheckParameters {
    fn into_input(self, facts: RuleFacts) -> CheckInput {
        CheckInput {
            declared: self.declared,
            generic: self.generic,
            shop: self.shop,
            overrides: self.overrides,
            facts,
            model: ModelRef {
                model_version: self.model.model_version,
                body: self.model.body,
                source: if self.model.source.is_empty() { self.source } else { self.model.source },
            },
            critical: self.critical,
        }
    }
}

/// Parse and check the parameters before a run starts. A bad profile never reaches a report.
pub fn validate_parameters(value: &Value) -> Result<SheetCheckParameters, DfmError> {
    let parameters: SheetCheckParameters = serde_json::from_value(value.clone()).map_err(|error| DfmError::Parameters(error.to_string()))?;
    if parameters.body.trim().is_empty() {
        return Err(DfmError::Parameters("body must name the sheet metal body".into()));
    }
    if parameters.model.model_version.trim().is_empty() {
        return Err(DfmError::Parameters("the model version must be recorded".into()));
    }
    if parameters.sheet > 1024 {
        return Err(DfmError::Parameters("sheet index is out of range".into()));
    }
    let probe = parameters.clone().into_input(RuleFacts::default());
    solidcraft_dfm_rules::validate(&probe).map_err(|error| DfmError::Parameters(error.to_string()))?;
    Ok(parameters)
}

/// The parameters of the App's own flat self-overlap check (PIL-306). One check covers every
/// sheet body of the run, so the report has one place for the geometric conclusion.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlatOverlapParameters {
    pub model_version: String,
    pub sheets: Vec<FlatSheetRef>,
    /// The area tolerance in mm²; it must be the one the geometry used.
    pub tolerance_mm2: f64,
}

/// One sheet body the flat self-overlap check covers.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlatSheetRef {
    pub sheet: usize,
    pub body: String,
}

/// Parse and check the flat self-overlap parameters before a run starts.
pub fn validate_flat_parameters(value: &Value) -> Result<FlatOverlapParameters, DfmError> {
    let parameters: FlatOverlapParameters = serde_json::from_value(value.clone()).map_err(|error| DfmError::Parameters(error.to_string()))?;
    if parameters.model_version.trim().is_empty() {
        return Err(DfmError::Parameters("the model version must be recorded".into()));
    }
    if parameters.sheets.is_empty() || parameters.sheets.len() > 1024 {
        return Err(DfmError::Parameters("the flat check needs 1..=1024 sheet bodies".into()));
    }
    let mut seen = std::collections::BTreeSet::new();
    for sheet in &parameters.sheets {
        if sheet.body.trim().is_empty() {
            return Err(DfmError::Parameters(format!("sheet {} has no body name", sheet.sheet)));
        }
        if !seen.insert(sheet.sheet) {
            return Err(DfmError::Parameters(format!("sheet {} is listed twice", sheet.sheet)));
        }
    }
    if !parameters.tolerance_mm2.is_finite() || parameters.tolerance_mm2 <= 0.0 {
        return Err(DfmError::Parameters("the overlap tolerance must be a finite number above 0".into()));
    }
    if (parameters.tolerance_mm2 - sheet_dfm::OVERLAP_AREA_TOLERANCE_MM2).abs() > f64::EPSILON {
        return Err(DfmError::Parameters("the overlap tolerance must be the geometry's named tolerance".into()));
    }
    Ok(parameters)
}

/// Map an overlap's flat point back into the folded model through the panel it belongs to.
pub fn overlap_anchor(sheet: &solidcraft_doc::sheet::SheetBody, observation: &crate::dfm::FlatOverlapObservation) -> Option<solidcore_record::Vec3> {
    let flat = observation.flat?;
    let piece = observation.pieces.as_ref()?.first()?;
    let panel = match piece.as_str() {
        "base" => None,
        other => other.rsplit(' ').next()?.parse::<usize>().ok().map(Some)?,
    };
    Some(solidcraft_doc::apply_point(&sheet.world(panel), solidcore_record::Vec3::new(flat[0], flat[1], sheet.t / 2.0)))
}

/// The rule layer has no "base" sentinel: its `None` means an unknown flat, and a hole on it is
/// left out of `sm.hole_spacing`. The App's `None` means the base panel, so the adapter gives the
/// base an explicit id and shifts flange ids past it.
fn rule_flat(flat: Option<usize>, assigned: bool) -> Option<usize> {
    assigned.then(|| rule_side_flat(flat))
}

/// A panel's rule-side flat id: the base is 1, flange `i` is `i + 2`. Bends use the same ids.
fn rule_side_flat(flat: Option<usize>) -> usize {
    flat.map_or(1, |index| index.saturating_add(2))
}

/// Convert the App's measured facts to the rule crate's data contract.
///
/// A hole with no assigned flat is marked unusable: its edge and bend facts cannot be trusted.
/// A bore is not a through hole; its count is added to the openings the rule layer says were not
/// checked, so it can never read as zero risk.
pub fn rule_facts(measured: &sheet_dfm::SheetFacts) -> RuleFacts {
    let holes = measured.holes.iter().map(|hole| RuleHole {
        diameter_mm: hole.diameter_mm,
        x_mm: hole.x_mm,
        y_mm: hole.y_mm,
        z_mm: hole.z_mm,
        depth_mm: hole.depth_mm,
        square: hole.square && hole.flat_assigned,
        edge_mm: if hole.flat_assigned { hole.edge_mm } else { None },
        edge_at_mm: if hole.flat_assigned { hole.edge_at_mm.map(|point| point.to_vec()) } else { None },
        edge_kind: hole.edge_kind.map(rule_edge_kind),
        edge_hole: hole.edge_hole,
        bend_gaps: if hole.flat_assigned { rule_gaps(&hole.bend_gaps) } else { Vec::new() },
        flat: rule_flat(hole.flat, hole.flat_assigned),
        countersink: if hole.flat_assigned { hole.countersink.as_ref().map(rule_countersink) } else { None },
    });
    RuleFacts {
        volume_mm3: None,
        size_mm: None,
        area_mm2: None,
        paired_mm: Some(measured.thickness_mm),
        plate_gap_mm: Some(measured.thickness_mm),
        holes: Some(holes.collect()),
        other_openings: measured.other_openings.saturating_add(measured.bores),
        unknown_faces: 0,
        missing: vec![],
        recognition: Some(RuleRecognition {
            bends: measured
                .bends
                .iter()
                .map(|bend| RuleBend {
                    inside_radius_mm: bend.inside_radius_mm,
                    angle_deg: bend.angle_deg,
                    length_mm: bend.length_mm,
                    x_mm: bend.x_mm,
                    y_mm: bend.y_mm,
                    z_mm: bend.z_mm,
                    flats: bend.flats.iter().map(|flat| Some(rule_side_flat(*flat))).collect(),
                    runs_mm: bend.runs_mm.clone(),
                    longest_mm: bend.longest_mm.clone(),
                    unrelieved: bend.unrelieved.iter().map(|point| point.to_vec()).collect(),
                    no_margin: bend.no_margin.iter().map(|point| point.to_vec()).collect(),
                    crossed: bend.crossed,
                    reliefs: bend
                        .reliefs
                        .iter()
                        .map(|relief| solidcraft_dfm_rules::ReliefFact {
                            at_mm: relief.at_mm.to_vec(),
                            width_mm: relief.width_mm,
                            depth_mm: relief.depth_mm,
                        })
                        .collect(),
                })
                .collect(),
            webs: measured
                .webs
                .iter()
                .map(|web| solidcraft_dfm_rules::WebFact {
                    bends: web.bends.to_vec(),
                    web_mm: web.web_mm,
                    same_side: web.same_side,
                    flanges_mm: web.flanges_mm.to_vec(),
                    x_mm: web.x_mm,
                    y_mm: web.y_mm,
                    z_mm: web.z_mm,
                })
                .collect(),
            unknown_faces: 0,
            cone_faces: 0,
            form_faces: 0,
            // Every recorded countersink counts here, whether or not it sits on a read hole: a
            // count above the holes that carry one is unread, never "no countersink".
            countersinks: measured.countersinks,
            joined: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn rule_edge_kind(kind: sheet_dfm::EdgeKind) -> RuleEdgeKind {
    match kind {
        sheet_dfm::EdgeKind::Outline => RuleEdgeKind::Outline,
        sheet_dfm::EdgeKind::Opening => RuleEdgeKind::Opening,
    }
}

fn rule_gaps(gaps: &[sheet_dfm::BendGapFact]) -> Vec<RuleGap> {
    gaps.iter().map(|gap| RuleGap { bend: gap.bend, gap_mm: gap.gap_mm, inside_radius_mm: gap.inside_radius_mm }).collect()
}

/// A measured countersink as the rule layer reads it. The App does not yet own a hole wall with
/// its own countersink, so `edge_hole` and `edge_rim` stay empty and false.
fn rule_countersink(sink: &sheet_dfm::CountersinkFact) -> RuleCountersink {
    RuleCountersink {
        major_diameter_mm: sink.major_diameter_mm,
        depth_mm: sink.depth_mm,
        angle_deg: sink.angle_deg,
        land_mm: sink.land_mm,
        x_mm: sink.x_mm,
        y_mm: sink.y_mm,
        z_mm: sink.z_mm,
        edge_mm: sink.edge_mm,
        edge_at_mm: sink.edge_at_mm.map(|point| point.to_vec()),
        edge_kind: sink.edge_kind.map(rule_edge_kind),
        edge_hole: None,
        edge_rim: false,
        bend_gaps: rule_gaps(&sink.bend_gaps),
    }
}

/// Compare two INTdfm-shaped reports with the migrated recheck layer. This is the production
/// entry for a later automatic-recheck caller; it does not need OCP or a file.
pub fn recheck_reports(
    earlier: &solidcraft_dfm_rules::intdfm_report::Report,
    later: &solidcraft_dfm_rules::intdfm_report::Report,
) -> Result<solidcraft_dfm_rules::intdfm_report::Recheck, DfmError> {
    solidcraft_dfm_rules::recheck::compare(earlier, later).map_err(|error| DfmError::Rules(error.to_string()))
}

/// Measure one native sheet body and run the rule layer on it.
pub fn check_sheet(sheet: &SheetBody, parameters: SheetCheckParameters) -> Result<DfmOutcome, DfmError> {
    let facts = sheet_dfm::facts(sheet).map_err(|error| DfmError::Facts(error.to_string()))?;
    if let Some(feature) = &facts.altered_by {
        return Err(DfmError::Unsupported(format!(
            "the sheet metal body was changed after its sheet-metal features by {feature}, so it cannot be unfolded and the hole rules were not run"
        )));
    }
    if sheet.body != parameters.body {
        return Err(DfmError::Parameters(format!("sheet {} is `{}`, not `{}`", parameters.sheet, sheet.body, parameters.body)));
    }
    let rules = rule_facts(&facts);
    let report = solidcraft_dfm_rules::check_catalog(&parameters.into_input(rules)).map_err(|error| DfmError::Rules(error.to_string()))?;
    Ok(DfmOutcome { facts, report })
}

/// The App's flat self-overlap rule id ([`CONTRACT.md`] §2). C's run layer calls
/// [`flat_no_overlap`] for one sheet and turns each observation into a finding with
/// `from = App` and `rules = ["app.flat_no_overlap"]`.
pub const FLAT_NO_OVERLAP_RULE: &str = "app.flat_no_overlap";

/// How `app.flat_no_overlap` decided one sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlatOverlapState {
    /// The flat pieces do not overlap.
    Passed,
    /// A pair of flat pieces shares more than the area tolerance.
    Failed,
    /// The flat pattern could not be measured; nothing is claimed.
    Unsupported,
}

/// One finding-shaped observation of `app.flat_no_overlap` for C's run layer.
///
/// The fields match what CONTRACT.md §2's `Finding` needs: the rule id, the App state, an optional
/// reason code, the measured area in mm², `feature.kind = "region"`, the pair of structural
/// pieces, a flat locate point, and the overlap outline.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlatOverlapObservation {
    pub rule: &'static str,
    pub state: FlatOverlapState,
    pub code: Option<String>,
    pub message: String,
    /// The intersection area in mm², set only for a failure.
    pub measured_mm2: Option<f64>,
    /// Always `"region"` when there is a measured area.
    pub feature_kind: Option<&'static str>,
    /// The area tolerance the check used, in mm².
    pub tolerance_mm2: f64,
    /// The two structural pieces, e.g. `["base", "panel 0"]`.
    pub pieces: Option<[String; 2]>,
    /// A point inside the overlap in flat coordinates, to locate it.
    pub flat: Option<[f64; 2]>,
    /// The overlap's largest loop in flat coordinates, as `[x, y, 0]`. Empty when there is none.
    pub outline: Vec<[f64; 3]>,
}

/// Run the App's flat self-overlap check on one sheet body, as finding-shaped observations.
///
/// A clear sheet gives one `Passed` observation, an overlapping sheet gives one `Failed`
/// observation per overlapping pair, and a sheet that cannot be measured gives one `Unsupported`
/// observation with a typed reason code. The check needs no factory data.
pub fn flat_no_overlap(sheet: &SheetBody) -> Result<Vec<FlatOverlapObservation>, DfmError> {
    let outcome = sheet_dfm::flat_overlap(sheet).map_err(|error| DfmError::Facts(error.to_string()))?;
    let base = FlatOverlapObservation {
        rule: FLAT_NO_OVERLAP_RULE,
        state: FlatOverlapState::Passed,
        code: None,
        message: String::new(),
        measured_mm2: None,
        feature_kind: None,
        tolerance_mm2: sheet_dfm::OVERLAP_AREA_TOLERANCE_MM2,
        pieces: None,
        flat: None,
        outline: Vec::new(),
    };
    match outcome {
        sheet_dfm::Overlap::Clear => Ok(vec![FlatOverlapObservation { message: "the flat panels and bend zones do not overlap".into(), ..base }]),
        sheet_dfm::Overlap::NotCovered { reason } => Ok(vec![FlatOverlapObservation {
            state: FlatOverlapState::Unsupported,
            code: Some(reason.code().to_string()),
            message: match reason {
                sheet_dfm::OverlapNotCovered::CannotUnfold => "the sheet has no flat pattern that matches the part".into(),
                sheet_dfm::OverlapNotCovered::CannotIntersect => "the flat panels and bend zones could not be intersected".into(),
            },
            ..base
        }]),
        sheet_dfm::Overlap::Overlapping { pairs } => Ok(pairs
            .iter()
            .map(|pair| {
                let pieces = pair.pieces.map(sheet_dfm::FlatPiece::label);
                let outline = pair.outline.first().map(|points| points.iter().map(|point| [point[0], point[1], 0.0]).collect()).unwrap_or_default();
                let flat = pair.outline.first().and_then(|points| points.first()).copied();
                FlatOverlapObservation {
                    state: FlatOverlapState::Failed,
                    code: Some("FLAT_OVERLAP".into()),
                    message: format!(
                        "{} and {} share {:.3} mm² after unfolding, above the {:.3} mm² overlap tolerance",
                        pieces[0],
                        pieces[1],
                        pair.area_mm2,
                        sheet_dfm::OVERLAP_AREA_TOLERANCE_MM2
                    ),
                    measured_mm2: Some(pair.area_mm2),
                    feature_kind: Some("region"),
                    pieces: Some(pieces),
                    flat,
                    outline,
                    ..base.clone()
                }
            })
            .collect()),
    }
}
