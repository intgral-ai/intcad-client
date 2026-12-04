//! DFM check functions used by the private Client runner.

use serde_json::{Value, json};

use solidcraft_engine::Session;
use solidcraft_engine::validation::{CheckOutcome, CheckRequirement, CheckState, EvidenceBytes, ValidationError};

/// Validate every native sheet index/body binding before any optional rule report can publish.
pub fn dfm_input_identity_check(session: Option<&Session>, check: &CheckRequirement) -> CheckOutcome {
    let Some(session) = session else {
        return not_run(check, "native.rebuild did not produce a session");
    };
    let sheets = check.parameters.get("sheets").and_then(Value::as_array).cloned().unwrap_or_default();
    let state = session.model.state();
    let mut verified = Vec::with_capacity(sheets.len());
    for entry in &sheets {
        let index = entry.get("sheet").and_then(Value::as_u64).and_then(|value| usize::try_from(value).ok());
        let body = entry.get("body").and_then(Value::as_str).unwrap_or_default();
        let Some(index) = index else {
            let actual = json!({"error": "the identity check has no sheet index"});
            return identity_error(check, actual);
        };
        if state.sheets.get(index).is_none_or(|sheet| sheet.body != body) {
            let error = format!("sheet {index} is not `{body}` in the evaluated model");
            return identity_error(check, json!({"error": error, "sheet": index, "body": body}));
        }
        verified.push(json!({"sheet": index, "body": body}));
    }
    let actual = json!({"sheets": verified, "verified": true});
    CheckOutcome {
        check_id: check.check_id.clone(),
        state: CheckState::Passed,
        expected: check.parameters.clone(),
        actual: actual.clone(),
        evidence: vec![evidence_json(&actual)],
    }
}

fn identity_error(check: &CheckRequirement, actual: Value) -> CheckOutcome {
    CheckOutcome {
        check_id: check.check_id.clone(),
        state: CheckState::Error,
        expected: check.parameters.clone(),
        actual: actual.clone(),
        evidence: vec![evidence_json(&actual)],
    }
}

/// One native sheet body through the pure rule crate. The check's evidence is the measured
/// facts and the whole rule report, so a later review can recompute the decision.
pub fn dfm_sheet_check(session: Option<&Session>, check: &CheckRequirement) -> CheckOutcome {
    let parameters = match crate::dfm::validate_parameters(&check.parameters) {
        Ok(parameters) => parameters,
        Err(error) => return error_check(check, ValidationError::invalid_request(error.to_string())),
    };
    let Some(session) = session else {
        return not_run(check, "native.rebuild did not produce a session");
    };
    let state = session.model.state();
    let sheet = state.sheets.get(parameters.sheet).filter(|sheet| sheet.body == parameters.body);
    let Some(sheet) = sheet else {
        return error_check(
            check,
            ValidationError::invalid_request(format!("sheet {} is not `{}` in the evaluated model", parameters.sheet, parameters.body)),
        );
    };
    let expected = json!({
        "rulesVersion": solidcraft_dfm_rules::VERSION,
        "generic": {"name": parameters.generic.name, "version": parameters.generic.version},
        "shop": parameters.shop.as_ref().map(|shop| json!({"name": shop.name, "version": shop.version})),
    });
    match crate::dfm::check_sheet(sheet, parameters) {
        Ok(outcome) => {
            let actual = json!({
                "rulesVersion": solidcraft_dfm_rules::VERSION,
                "modelVersion": outcome.report.model.model_version,
                "clean": outcome.report.clean,
                "counts": outcome.report.counts,
                "rules": outcome.report.rules,
            });
            let check_state = if outcome.report.counts.failed > 0 {
                CheckState::Failed
            } else if outcome.report.clean && outcome.report.counts.passed > 0 {
                CheckState::Passed
            } else {
                CheckState::Unsupported
            };
            let facts = serde_json::to_value(&outcome.facts).unwrap_or(Value::Null);
            let report = serde_json::to_value(&outcome.report).unwrap_or(Value::Null);
            CheckOutcome {
                check_id: check.check_id.clone(),
                state: check_state,
                expected,
                actual,
                evidence: vec![evidence_json(&facts), evidence_json(&report)],
            }
        }
        Err(crate::dfm::DfmError::Unsupported(reason)) => CheckOutcome {
            check_id: check.check_id.clone(),
            state: CheckState::Unsupported,
            expected: expected.clone(),
            actual: json!({"reason": reason}),
            evidence: vec![evidence_json(&json!({"reason": reason}))],
        },
        Err(error) => error_check(check, ValidationError::invalid_request(error.to_string())),
    }
}

/// The Client-owned flat self-overlap check over every sheet of the run.
pub fn dfm_flat_overlap_check(session: Option<&Session>, check: &CheckRequirement) -> CheckOutcome {
    let parameters = match crate::dfm::validate_flat_parameters(&check.parameters) {
        Ok(parameters) => parameters,
        Err(error) => return error_check(check, ValidationError::invalid_request(error.to_string())),
    };
    let Some(session) = session else {
        return not_run(check, "native.rebuild did not produce a session");
    };
    let state = session.model.state();
    let mut sheets = Vec::new();
    let mut failed = false;
    let mut unsupported = false;
    for reference in &parameters.sheets {
        let Some(sheet) = state.sheets.get(reference.sheet).filter(|sheet| sheet.body == reference.body) else {
            return error_check(
                check,
                ValidationError::invalid_request(format!("sheet {} is not `{}` in the evaluated model", reference.sheet, reference.body)),
            );
        };
        let observations = match crate::dfm::flat_no_overlap(sheet) {
            Ok(observations) => observations,
            Err(error) => return error_check(check, ValidationError::invalid_request(error.to_string())),
        };
        let mut values = Vec::with_capacity(observations.len());
        for observation in &observations {
            failed |= observation.state == crate::dfm::FlatOverlapState::Failed;
            unsupported |= observation.state == crate::dfm::FlatOverlapState::Unsupported;
            let mut value = serde_json::to_value(observation).unwrap_or(Value::Null);
            if let Some(anchor) = crate::dfm::overlap_anchor(sheet, observation) {
                value["anchor"] = json!([anchor.x, anchor.y, anchor.z]);
            }
            values.push(value);
        }
        sheets.push(json!({
            "sheet": reference.sheet,
            "body": reference.body,
            "observations": values,
        }));
    }
    let actual = json!({
        "toleranceMm2": parameters.tolerance_mm2,
        "sheets": sheets,
    });
    let check_state = if failed {
        CheckState::Failed
    } else if unsupported {
        CheckState::Unsupported
    } else {
        CheckState::Passed
    };
    CheckOutcome {
        check_id: check.check_id.clone(),
        state: check_state,
        expected: json!({
            "rule": crate::dfm::FLAT_NO_OVERLAP_RULE,
            "toleranceMm2": parameters.tolerance_mm2,
        }),
        actual: actual.clone(),
        evidence: vec![evidence_json(&actual)],
    }
}

fn error_check(check: &CheckRequirement, error: ValidationError) -> CheckOutcome {
    let actual = json!({"error": error.to_string()});
    CheckOutcome {
        check_id: check.check_id.clone(),
        state: CheckState::Error,
        expected: check.parameters.clone(),
        actual: actual.clone(),
        evidence: vec![evidence_json(&actual)],
    }
}

fn not_run(check: &CheckRequirement, why: &str) -> CheckOutcome {
    CheckOutcome {
        check_id: check.check_id.clone(),
        state: CheckState::NotRun,
        expected: check.parameters.clone(),
        actual: json!({"reason": why}),
        evidence: Vec::new(),
    }
}

fn evidence_json(value: &Value) -> EvidenceBytes {
    EvidenceBytes { media_type: "application/json".into(), bytes: serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec()) }
}
