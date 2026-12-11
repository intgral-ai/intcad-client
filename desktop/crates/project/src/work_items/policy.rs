#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::actor::Actor;
    use crate::work_items::format::{self, Item, Link};
    use crate::work_items::kinds::{
        self, Alternative, Choice, Constraint, DecisionSpec, GoalSpec, RequirementSpec,
        RequirementState,
    };
    use serde_json::{Map, json};

    const ID: &str = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
    const OTHER_ID: &str = "reqa";
    const THIRD_ID: &str = "reqb";

    fn human() -> Actor {
        Actor::human("alice").unwrap()
    }

    fn agent() -> Actor {
        Actor::agent("alice", "claude").unwrap()
    }

    fn item_bytes(kind: &str, configure: impl FnOnce(&mut Item)) -> Vec<u8> {
        let mut item = Item::new(ID.into(), kind, "Policy".into());
        configure(&mut item);
        format::item_bytes(&item).unwrap()
    }

    fn with_title(bytes: &[u8], title: &str) -> Vec<u8> {
        let mut item = format::parse_item(bytes).unwrap();
        item.title = title.into();
        format::item_bytes(&item).unwrap()
    }

    fn requirement(state: RequirementState, confirmed_by: Option<&str>) -> Vec<u8> {
        item_bytes("requirement", |item| {
            kinds::set_requirement(
                item,
                &RequirementSpec {
                    state,
                    constraint: Constraint::Manual,
                    source: None,
                    proposed_by: None,
                    confirmed_by: confirmed_by.map(str::to_owned),
                },
            );
        })
    }

    fn choice() -> Choice {
        Choice {
            alternative: "a1".into(),
            by: "alice".into(),
            reason: "it is enough".into(),
            waiver: None,
        }
    }

    fn decision(choice: Option<Choice>) -> Vec<u8> {
        item_bytes("decision", |item| {
            kinds::set_decision(
                item,
                &DecisionSpec {
                    alternatives: vec![Alternative {
                        id: "a1".into(),
                        title: "Thin bracket".into(),
                        candidate: None,
                        note: String::new(),
                    }],
                    choice,
                },
            );
        })
    }

    fn goal(target: Option<&str>, requires: &[&str]) -> Vec<u8> {
        item_bytes("goal", |item| {
            kinds::set_goal(
                item,
                &GoalSpec {
                    delivery_target: target.map(str::to_owned),
                },
            );
            item.links = requires
                .iter()
                .map(|id| Link {
                    rel: "requires".into(),
                    id: (*id).into(),
                    extra: Map::new(),
                })
                .collect();
        })
    }

    fn malformed_requirement() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "v": 1,
            "id": ID,
            "kind": "requirement",
            "title": "Bad state",
            "state": 3
        }))
        .unwrap()
    }

    fn refused(result: Result<(), Refusal>) -> String {
        match result {
            Err(Refusal(text)) => text,
            Ok(()) => panic!("expected a refusal"),
        }
    }

    fn allowed(result: Result<(), Refusal>) {
        if let Err(Refusal(text)) = result {
            panic!("expected permission, refused with `{text}`");
        }
    }

    #[test]
    fn an_agent_can_only_propose_a_requirement() {
        let text = "an agent can only propose a requirement; a person confirms it";
        let confirmed = requirement(RequirementState::Confirmed, None);
        let confirmed_by_someone = requirement(RequirementState::Pending, Some("alice"));
        let pending = requirement(RequirementState::Pending, None);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "requirement",
                    after: &confirmed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "requirement",
                    after: &confirmed_by_someone
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "requirement",
                after: &pending,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Create {
                kind: "requirement",
                after: &confirmed,
            },
        ));
    }

    #[test]
    fn an_agent_cannot_confirm_a_pending_requirement_by_editing_it() {
        let text = "an agent can only propose a requirement; a person confirms it";
        let pending = requirement(RequirementState::Pending, None);
        let confirmed = requirement(RequirementState::Confirmed, None);
        let confirmed_by_someone = requirement(RequirementState::Pending, Some("alice"));

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &pending,
                    after: &confirmed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &pending,
                    after: &confirmed_by_someone
                }
            )),
            text
        );
    }

    #[test]
    fn only_a_person_sets_a_goals_delivery_target() {
        let text = "only a person sets a goal's delivery target";
        let untargeted = goal(None, &[]);
        let targeted = goal(Some("refs/heads/main"), &[]);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "goal",
                    after: &targeted
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "goal",
                after: &untargeted,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Create {
                kind: "goal",
                after: &targeted,
            },
        ));
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &untargeted,
                    after: &targeted
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &targeted,
                    after: &untargeted
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &untargeted,
                after: &untargeted,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &untargeted,
                after: &targeted,
            },
        ));
    }

    #[test]
    fn only_a_person_chooses_in_a_decision() {
        let text = "only a person chooses in a decision";
        let open = decision(None);
        let resolved = decision(Some(choice()));

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "decision",
                    after: &resolved
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "decision",
                after: &open,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Create {
                kind: "decision",
                after: &resolved,
            },
        ));
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &open,
                    after: &resolved
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &open,
                after: &open,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &open,
                after: &resolved,
            },
        ));
    }

    #[test]
    fn an_agent_cannot_change_a_confirmed_requirement() {
        let text = "an agent cannot change a confirmed requirement; open a decision";
        let confirmed = requirement(RequirementState::Confirmed, None);
        let changed = with_title(&confirmed, "Changed");
        let pending = requirement(RequirementState::Pending, None);
        let refined = with_title(&pending, "Refined");

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &confirmed,
                    after: &changed
                }
            )),
            text
        );
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &confirmed,
                after: &changed,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &pending,
                after: &refined,
            },
        ));
    }

    #[test]
    fn only_a_person_can_remove_a_goals_requirement() {
        let text = "only a person can remove a goal's requirement";
        let none = goal(None, &[]);
        let one = goal(None, &[OTHER_ID]);
        let two = goal(None, &[OTHER_ID, THIRD_ID]);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &one,
                    after: &none
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &two,
                    after: &one
                }
            )),
            text
        );
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &none,
                after: &one,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &one,
                after: &two,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &one,
                after: &none,
            },
        ));
    }

    #[test]
    fn a_resolved_decision_is_refused() {
        let text = "this decision is resolved; open a new one";
        let resolved = decision(Some(choice()));

        for actor in [human(), agent()] {
            assert_eq!(
                refused(authorize(
                    &actor,
                    &Change::Edit {
                        before: &resolved,
                        after: &resolved
                    }
                )),
                text
            );
        }
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::ChooseDecision { before: &resolved }
            )),
            text
        );
    }

    #[test]
    fn only_a_person_can_do_this() {
        let text = "only a person can do this";
        let requirement = requirement(RequirementState::Pending, None);
        let decision = decision(None);
        let changes = [
            Change::ConfirmRequirement {
                before: &requirement,
            },
            Change::ChooseDecision { before: &decision },
            Change::SetDeliveryTarget,
            Change::UndoDelivery,
            Change::RestoreFile,
            Change::ResolveRecovery,
        ];

        for change in &changes {
            assert_eq!(refused(authorize(&agent(), change)), text);
        }
        for change in &changes {
            allowed(authorize(&human(), change));
        }
    }

    #[test]
    fn an_agent_cannot_close_or_deliver_without_evidence() {
        let text = "the evidence gate is not satisfied; open a decision";
        let unsatisfied = GateSummary {
            satisfied: false,
            confirmed_requirements: 1,
        };
        let unconfirmed = GateSummary {
            satisfied: true,
            confirmed_requirements: 0,
        };
        let ready = GateSummary {
            satisfied: true,
            confirmed_requirements: 1,
        };

        for gate in [&unsatisfied, &unconfirmed] {
            assert_eq!(
                refused(authorize(&agent(), &Change::CloseGoal { gate })),
                text
            );
            assert_eq!(refused(authorize(&agent(), &Change::Deliver { gate })), text);
        }
        allowed(authorize(&agent(), &Change::CloseGoal { gate: &ready }));
        allowed(authorize(&agent(), &Change::Deliver { gate: &ready }));
        allowed(authorize(
            &human(),
            &Change::CloseGoal {
                gate: &unsatisfied,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Deliver {
                gate: &unsatisfied,
            },
        ));
    }

    #[test]
    fn an_agent_must_not_touch_a_malformed_item() {
        let text = "this item has a malformed state member; a person must repair it";
        let malformed = malformed_requirement();
        let valid = requirement(RequirementState::Pending, None);

        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Create {
                    kind: "requirement",
                    after: &malformed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &malformed,
                    after: &valid
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: &valid,
                    after: &malformed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &agent(),
                &Change::Edit {
                    before: b"{",
                    after: &valid
                }
            )),
            "this item has a malformed item member; a person must repair it"
        );
    }

    #[test]
    fn an_edit_must_not_leave_a_malformed_member() {
        let malformed = malformed_requirement();
        let valid = requirement(RequirementState::Pending, None);

        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &malformed,
                after: &valid,
            },
        ));
        let text = "the edit would leave a malformed state member";
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::Edit {
                    before: &valid,
                    after: &malformed
                }
            )),
            text
        );
        assert_eq!(
            refused(authorize(
                &human(),
                &Change::Create {
                    kind: "requirement",
                    after: &malformed
                }
            )),
            text
        );
    }

    #[test]
    fn a_ticket_has_no_typed_restrictions() {
        let ticket = item_bytes("ticket", |_| {});
        let linked = item_bytes("ticket", |item| {
            item.links.push(Link {
                rel: "parent".into(),
                id: OTHER_ID.into(),
                extra: Map::new(),
            });
        });

        allowed(authorize(
            &agent(),
            &Change::Create {
                kind: "ticket",
                after: &ticket,
            },
        ));
        allowed(authorize(
            &agent(),
            &Change::Edit {
                before: &ticket,
                after: &linked,
            },
        ));
        allowed(authorize(
            &human(),
            &Change::Edit {
                before: &linked,
                after: &ticket,
            },
        ));
    }
}
