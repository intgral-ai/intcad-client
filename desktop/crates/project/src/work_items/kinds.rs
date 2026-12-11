#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::format::{self, Item};
    use serde_json::json;

    const ID: &str = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    const CANDIDATE: &str = "b";

    fn definition(kind: &str, extra: Value) -> Vec<u8> {
        let mut item = Item::new(ID.into(), kind, "Typed members".into());
        if let Value::Object(extra) = extra {
            item.extra = extra.into_iter().collect();
        }
        format::item_bytes(&item).unwrap()
    }

    fn malformed(error: KindError) -> (&'static str, String) {
        match error {
            KindError::Malformed { member, reason } => (member, reason),
            KindError::WrongKind => panic!("expected a malformed member, got the wrong kind"),
        }
    }

    #[test]
    fn a_legacy_volume_requirement_reads_as_confirmed() {
        let bytes = definition(
            "requirement",
            json!({"volume_limit": {"path": "designs/Bracket.sc", "max_mm3": 25.0}}),
        );
        let spec = requirement(&bytes).unwrap();
        assert_eq!(spec.state, RequirementState::Confirmed);
        assert_eq!(
            spec.constraint,
            Constraint::VolumeLimit {
                path: "designs/Bracket.sc".into(),
                max_mm3: 25.0
            }
        );
        assert_eq!(spec.source, None);
        assert_eq!(spec.proposed_by, None);
        assert_eq!(spec.confirmed_by, None);
    }

    #[test]
    fn a_pending_envelope_requirement_round_trips() {
        let spec = RequirementSpec {
            state: RequirementState::Pending,
            constraint: Constraint::Envelope {
                path: "designs/Enclosure.sc".into(),
                max_mm: [120.0, 80.5, 60.0],
            },
            source: Some(Source {
                kind: SourceKind::ProjectFile,
                path: Some("requirements.md".into()),
                locator: Some("line 12".into()),
                quote: Some("fits inside the enclosure".into()),
            }),
            proposed_by: Some("agent claude for alice".into()),
            confirmed_by: None,
        };
        let mut item = Item::new(ID.into(), "requirement", "Fits the enclosure".into());
        set_requirement(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(requirement(&bytes).unwrap(), spec);
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(parsed.extra["state"], json!("pending"));
        assert_eq!(
            parsed.extra["envelope"],
            json!({"path": "designs/Enclosure.sc", "max_mm": [120.0, 80.5, 60.0]})
        );
        assert_eq!(
            parsed.extra["source"],
            json!({
                "kind": "project_file",
                "path": "requirements.md",
                "locator": "line 12",
                "quote": "fits inside the enclosure"
            })
        );
        assert!(parsed.extra.get("volume_limit").is_none());
    }

    #[test]
    fn two_constraints_are_malformed() {
        let bytes = definition(
            "requirement",
            json!({
                "volume_limit": {"path": "designs/Bracket.sc", "max_mm3": 25.0},
                "envelope": {"path": "designs/Bracket.sc", "max_mm": [10.0, 10.0, 10.0]}
            }),
        );
        assert_eq!(malformed(requirement(&bytes).unwrap_err()).0, "volume_limit");
    }

    #[test]
    fn a_duplicate_state_key_is_refused() {
        let bytes = br#"{
            "v": 1,
            "id": "aa9994ea-90ae-44e2-ba69-2189ecab382d",
            "kind": "requirement",
            "title": "Duplicate state",
            "state": "pending",
            "state": "confirmed"
        }"#;
        assert_eq!(malformed(requirement(bytes).unwrap_err()).0, "state");
    }

    #[test]
    fn a_wrong_shape_is_malformed_not_absent() {
        let bytes = definition("requirement", json!({"state": 3}));
        let (member, reason) = malformed(requirement(&bytes).unwrap_err());
        assert_eq!(member, "state");
        assert!(!reason.is_empty());
    }

    #[test]
    fn a_decision_with_a_waiver_round_trips() {
        let candidate = CANDIDATE.repeat(40);
        let tree = CANDIDATE.repeat(64);
        let spec = DecisionSpec {
            alternatives: vec![
                Alternative {
                    id: "a1".into(),
                    title: "Thin bracket".into(),
                    candidate: Some(candidate.clone()),
                    note: "uses less material".into(),
                },
                Alternative {
                    id: "a2".into(),
                    title: "Thick bracket".into(),
                    candidate: None,
                    note: "stronger".into(),
                },
            ],
            choice: Some(Choice {
                alternative: "a1".into(),
                by: "alice".into(),
                reason: "the goal only needs stiffness".into(),
                waiver: Some(Waiver {
                    candidate_tree: tree.clone(),
                    requirements: vec!["r1".into(), "r2".into()],
                }),
            }),
        };
        let mut item = Item::new(ID.into(), "decision", "Which bracket".into());
        set_decision(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        assert_eq!(decision(&bytes).unwrap(), spec);
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(
            parsed.extra["alternatives"][0],
            json!({
                "id": "a1",
                "title": "Thin bracket",
                "candidate": candidate,
                "note": "uses less material"
            })
        );
        assert_eq!(
            parsed.extra["choice"]["waiver"],
            json!({"candidate_tree": tree, "requirements": ["r1", "r2"]})
        );
    }

    #[test]
    fn a_goal_target_under_task_is_malformed() {
        for target in ["refs/heads/task/aa9994ea", "refs/heads/work/aa9994ea"] {
            let bytes = definition("goal", json!({"delivery_target": target}));
            assert_eq!(
                malformed(goal(&bytes).unwrap_err()).0,
                "delivery_target",
                "{target} must be refused"
            );
        }
        let bytes = definition("goal", json!({"delivery_target": "refs/heads/main"}));
        assert_eq!(
            goal(&bytes).unwrap(),
            GoalSpec {
                delivery_target: Some("refs/heads/main".into())
            }
        );
    }

    #[test]
    fn unknown_members_survive_set_requirement() {
        let bytes = definition(
            "requirement",
            json!({
                "volume_limit": {"path": "designs/Old.sc", "max_mm3": 5.0},
                "future": {"nested": [1, 2, 3]}
            }),
        );
        let mut item = format::parse_item(&bytes).unwrap();
        let spec = RequirementSpec {
            state: RequirementState::Pending,
            constraint: Constraint::Manual,
            source: None,
            proposed_by: Some("bob".into()),
            confirmed_by: None,
        };
        set_requirement(&mut item, &spec);
        let bytes = format::item_bytes(&item).unwrap();
        let parsed = format::parse_item(&bytes).unwrap();
        assert_eq!(parsed.extra["future"], json!({"nested": [1, 2, 3]}));
        assert_eq!(requirement(&bytes).unwrap(), spec);
        assert!(parsed.extra.get("volume_limit").is_none());
        assert_eq!(parsed.extra["proposed_by"], json!("bob"));
    }

    #[test]
    fn a_reader_refuses_another_kind() {
        let goal_bytes = definition("goal", json!({}));
        assert!(matches!(requirement(&goal_bytes), Err(KindError::WrongKind)));
        assert!(matches!(decision(&goal_bytes), Err(KindError::WrongKind)));
        let requirement_bytes = definition("requirement", json!({}));
        assert!(matches!(goal(&requirement_bytes), Err(KindError::WrongKind)));
        let decision_bytes = definition("decision", json!({}));
        assert!(matches!(requirement(&decision_bytes), Err(KindError::WrongKind)));
    }

    #[test]
    fn set_requirement_removes_default_members() {
        let mut item = Item::new(ID.into(), "requirement", "Confirmed".into());
        set_requirement(
            &mut item,
            &RequirementSpec {
                state: RequirementState::Pending,
                constraint: Constraint::Envelope {
                    path: "designs/Box.sc".into(),
                    max_mm: [1.0, 2.0, 3.0],
                },
                source: Some(Source {
                    kind: SourceKind::Person,
                    path: None,
                    locator: None,
                    quote: Some("make it small".into()),
                }),
                proposed_by: Some("alice".into()),
                confirmed_by: Some("alice".into()),
            },
        );
        set_requirement(
            &mut item,
            &RequirementSpec {
                state: RequirementState::Confirmed,
                constraint: Constraint::Manual,
                source: None,
                proposed_by: None,
                confirmed_by: None,
            },
        );
        assert!(item.extra.is_empty(), "{:?}", item.extra);
    }

    #[test]
    fn a_decision_is_bounded_to_sixteen_alternatives() {
        let alternatives = |count: usize| {
            (0..count)
                .map(|index| json!({"id": format!("a{index}"), "title": "Option", "note": ""}))
                .collect::<Vec<_>>()
        };
        let sixteen = definition("decision", json!({"alternatives": alternatives(16)}));
        assert_eq!(decision(&sixteen).unwrap().alternatives.len(), 16);
        let seventeen = definition("decision", json!({"alternatives": alternatives(17)}));
        assert_eq!(
            malformed(decision(&seventeen).unwrap_err()).0,
            "alternatives"
        );
    }

    #[test]
    fn measured_bounds_are_finite_positive_and_bounded() {
        for max_mm in [
            json!([0.0, 10.0, 10.0]),
            json!([-1.0, 10.0, 10.0]),
            json!([1.0e6 + 1.0, 10.0, 10.0]),
        ] {
            let bytes = definition(
                "requirement",
                json!({"envelope": {"path": "designs/Box.sc", "max_mm": max_mm}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "envelope",
                "{max_mm} must be refused"
            );
        }
        for max_mm3 in [0.0, -1.0, 1.0e12 + 1.0] {
            let bytes = definition(
                "requirement",
                json!({"volume_limit": {"path": "designs/Box.sc", "max_mm3": max_mm3}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "volume_limit",
                "{max_mm3} must be refused"
            );
        }
        let bytes = definition(
            "requirement",
            json!({"envelope": {"path": "designs/Box.sc", "max_mm": [1.0e6, 1.0, 1.0]}}),
        );
        assert!(requirement(&bytes).is_ok());
        let bytes = definition(
            "requirement",
            json!({"volume_limit": {"path": "designs/Box.sc", "max_mm3": 1.0e12}}),
        );
        assert!(requirement(&bytes).is_ok());
    }

    #[test]
    fn candidate_ids_are_exact_lowercase_hex() {
        for candidate in ["A".repeat(40), "b".repeat(39), "g".repeat(40), "c".repeat(41)] {
            let bytes = definition(
                "decision",
                json!({"alternatives": [{"id": "a1", "title": "T", "candidate": candidate, "note": ""}]}),
            );
            assert_eq!(
                malformed(decision(&bytes).unwrap_err()).0,
                "alternatives",
                "{candidate} must be refused"
            );
        }
        let bytes = definition(
            "decision",
            json!({"choice": {
                "alternative": "a1",
                "by": "alice",
                "reason": "because",
                "waiver": {"candidate_tree": "C".repeat(40), "requirements": []}
            }}),
        );
        assert_eq!(malformed(decision(&bytes).unwrap_err()).0, "choice");
    }

    #[test]
    fn a_constraint_path_is_a_canonical_project_path() {
        for path in ["", "/designs/Box.sc", "../Box.sc", "designs//Box.sc", "C:/Box.sc", "designs/./Box.sc"] {
            let bytes = definition(
                "requirement",
                json!({"envelope": {"path": path, "max_mm": [1.0, 1.0, 1.0]}}),
            );
            assert_eq!(
                malformed(requirement(&bytes).unwrap_err()).0,
                "envelope",
                "{path:?} must be refused"
            );
        }
        let bytes = definition(
            "requirement",
            json!({"volume_limit": {"path": "designs//Box.sc", "max_mm3": 1.0}}),
        );
        assert_eq!(
            malformed(requirement(&bytes).unwrap_err()).0,
            "volume_limit"
        );
    }
}
