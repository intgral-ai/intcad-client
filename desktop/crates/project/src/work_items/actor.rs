//! Who acted on a Work Item: the signed-in person, or an agent acting for them.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_and_agent_trailers_round_trip() {
        let human = Actor::human("alice").unwrap();
        assert_eq!(human.kind, ActorKind::Human);
        assert!(!human.is_agent());
        assert_eq!(human.label(), "alice");
        assert_eq!(human.provenance(), "human_reported_unverified");
        assert_eq!(human.trailers(), "Work-Items-Actor: alice\n");
        assert_eq!(actor_of_commit(&human.trailers()), Some(human.clone()));
        let message = format!("Work Items: create definition\n\n{}", human.trailers());
        assert_eq!(actor_of_commit(&message), Some(human));

        let agent = Actor::agent("alice", "claude").unwrap();
        assert_eq!(agent.kind, ActorKind::Agent);
        assert!(agent.is_agent());
        assert_eq!(agent.label(), "agent claude for alice");
        assert_eq!(agent.provenance(), "agent_reported_unverified");
        assert_eq!(agent.trailers(), "Work-Items-Actor: alice\nWork-Items-Agent: claude\n");
        assert_eq!(actor_of_commit(&agent.trailers()), Some(agent.clone()));
        let message = format!("Work Items: create definition\n\n{}", agent.trailers());
        assert_eq!(actor_of_commit(&message), Some(agent));
    }

    #[test]
    fn an_agent_needs_an_account() {
        assert_eq!(Actor::agent("", "x"), Err("sign in to record Work Items"));
        assert_eq!(Actor::human(""), Err("sign in to record Work Items"));
    }

    #[test]
    fn control_characters_are_refused() {
        assert_eq!(
            Actor::human("a\nWork-Items-Agent: b"),
            Err("the account name must be 1–200 bytes on one line, with no control characters")
        );
        assert!(Actor::human("ali\tce").is_err());
        assert!(Actor::agent("ali\nce", "x").is_err());
        assert!(Actor::agent("alice", "x\ny").is_err());
    }

    #[test]
    fn a_message_without_trailers_has_no_actor() {
        assert_eq!(actor_of_commit("Work Items: create definition\n"), None);
        assert_eq!(actor_of_commit(""), None);
        assert_eq!(actor_of_commit("Work-Items-Agent: claude\n"), None);
    }

    #[test]
    fn names_are_bounded_and_an_agent_name_has_no_colon() {
        assert!(Actor::human(&"a".repeat(200)).is_ok());
        assert!(Actor::human(&"a".repeat(201)).is_err());
        assert!(Actor::agent("alice", &"a".repeat(200)).is_ok());
        assert!(Actor::agent("alice", &"a".repeat(201)).is_err());
        assert!(Actor::agent("alice", "claude:opus").is_err());
        assert_eq!(
            Actor::agent("alice", ""),
            Err("the agent name must be 1–200 bytes on one line, with no control characters or colons")
        );
    }
}
