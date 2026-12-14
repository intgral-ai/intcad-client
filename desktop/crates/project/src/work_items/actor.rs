//! Who acted on a Work Item: the signed-in person, or an agent acting for them.
//!
//! A commit names its actor in trailers, so the history says whether a person or an agent
//! recorded the change, which agent it was, and which signed-in account it belongs to.

use crate::project::tickets::Host;

/// Which kind of actor recorded a Work Item change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    /// The signed-in person recorded the change.
    Human,
    /// An agent acting for the signed-in person recorded the change.
    Agent,
}

/// The identity a Work Items commit and its events attribute the change to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    /// Whether a person or an agent recorded the change.
    pub kind: ActorKind,
    /// The signed-in account the change belongs to.
    pub account: String,
    /// The agent's name, when an agent recorded the change.
    pub agent: Option<String>,
}

/// The longest accepted account or agent name, in bytes.
const MAX_NAME_BYTES: usize = 200;
/// The trailer naming the account a change belongs to.
const ACTOR_TRAILER: &str = "Work-Items-Actor: ";
/// The trailer naming the agent that acted for the account.
const AGENT_TRAILER: &str = "Work-Items-Agent: ";
/// The refusal for a write with no signed-in account.
const SIGN_IN_REFUSAL: &str = "sign in to record Work Items";
const ACCOUNT_REFUSAL: &str =
    "the account name must be 1–200 bytes on one line, with no control characters";
const AGENT_REFUSAL: &str =
    "the agent name must be 1–200 bytes on one line, with no control characters or colons";

impl Actor {
    /// A signed-in person, by their account name.
    pub fn human(account: &str) -> Result<Self, &'static str> {
        Ok(Self { kind: ActorKind::Human, account: account_name(account)?, agent: None })
    }

    /// An agent acting for a signed-in person, by the account name and the agent's name.
    pub fn agent(account: &str, agent: &str) -> Result<Self, &'static str> {
        Ok(Self {
            kind: ActorKind::Agent,
            account: account_name(account)?,
            agent: Some(agent_name(agent)?),
        })
    }

    /// Whether an agent, rather than a person, recorded the change.
    pub fn is_agent(&self) -> bool {
        self.kind == ActorKind::Agent
    }

    /// The actor as a reader of a commit or a panel row should see it.
    pub fn label(&self) -> String {
        match &self.agent {
            Some(agent) => format!("agent {agent} for {}", self.account),
            None => self.account.clone(),
        }
    }

    /// The commit trailers that attribute a change to this actor; always ends with a newline.
    pub fn trailers(&self) -> String {
        let mut trailers = format!("{ACTOR_TRAILER}{}\n", self.account);
        if let Some(agent) = &self.agent {
            trailers.push_str(&format!("{AGENT_TRAILER}{agent}\n"));
        }
        trailers
    }

    /// The provenance an event records: reported by the actor, not measured by the app.
    pub fn provenance(&self) -> &'static str {
        match self.kind {
            ActorKind::Human => "human_reported_unverified",
            ActorKind::Agent => "agent_reported_unverified",
        }
    }
}

/// The actor this host records: an agent when `host.agent` names one, else the signed-in person.
/// Neither exists without an account, so a write with nobody signed in refuses.
pub fn actor(host: &Host) -> Result<Actor, &'static str> {
    let account = host
        .account
        .as_ref()
        .map(|person| person.account.as_str())
        .unwrap_or_default();
    match host.agent.as_deref() {
        Some(agent) => Actor::agent(account, agent),
        None => Actor::human(account),
    }
}

/// A caller's commit message with the actor's trailers as its final paragraph.
///
/// A message may not supply its own `Work-Items-` trailer lines: only this function names who
/// acted.
pub fn attributed_message(message: &str, actor: &Actor) -> Result<String, &'static str> {
    if message.lines().any(|line| line.starts_with("Work-Items-")) {
        return Err("a commit message cannot contain Work-Items trailers");
    }
    Ok(format!("{}\n\n{}", message.trim_end(), actor.trailers()))
}

/// Append the actor's trailers to a message that already ends with its own trailer line, such as
/// `Work-Items-Reverts`.
pub fn append_trailers(message: &str, actor: &Actor) -> String {
    format!("{}\n{}", message.trim_end(), actor.trailers())
}

/// The actor a Work Items commit names in its trailers, if it names one. A final trailer
/// paragraph with a repeated actor or agent line, or an agent before its actor, names nobody.
pub fn actor_of_commit(message: &str) -> Option<Actor> {
    let mut trailers = message
        .lines()
        .rev()
        .take_while(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    trailers.reverse();
    let mut account = None;
    let mut agent = None;
    for line in trailers {
        if let Some(found) = line.strip_prefix(ACTOR_TRAILER) {
            if account.is_some() {
                return None;
            }
            account = Some(found);
        } else if let Some(found) = line.strip_prefix(AGENT_TRAILER) {
            if agent.is_some() || account.is_none() {
                return None;
            }
            agent = Some(found);
        }
    }
    match agent {
        Some(agent) => Actor::agent(account?, agent).ok(),
        None => Actor::human(account?).ok(),
    }
}

/// Read an actor claim without treating a malformed trailer as an absent one.
pub fn read_recorded_actor(message: &str) -> Result<Option<Actor>, &'static str> {
    let actor = actor_of_commit(message);
    if actor.is_none() && message.lines().rev().take_while(|line| !line.trim().is_empty()).any(|line| {
        line.starts_with(ACTOR_TRAILER.trim_end()) || line.starts_with(AGENT_TRAILER.trim_end())
    }) {
        return Err("the recorded actor trailers cannot be read");
    }
    Ok(actor)
}

/// One account name: the signed-in person, or a refusal when nobody is signed in.
fn account_name(account: &str) -> Result<String, &'static str> {
    if account.is_empty() {
        return Err(SIGN_IN_REFUSAL);
    }
    clean_name(account).ok_or(ACCOUNT_REFUSAL)
}

/// One agent name: bounded, one line, and never containing the trailer's colon.
fn agent_name(agent: &str) -> Result<String, &'static str> {
    match clean_name(agent) {
        Some(agent) if !agent.contains(':') => Ok(agent),
        _ => Err(AGENT_REFUSAL),
    }
}

/// A name that fits on one trailer line: not blank, at most 200 bytes, no control characters.
fn clean_name(name: &str) -> Option<String> {
    (!name.is_empty()
        && !name.trim().is_empty()
        && name.len() <= MAX_NAME_BYTES
        && !name.chars().any(char::is_control))
    .then(|| name.to_owned())
}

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
    fn repeated_or_misordered_trailers_have_no_actor() {
        let duplicate_actor =
            "Work Items: create definition\n\nWork-Items-Actor: alice\nWork-Items-Actor: bob\n";
        assert_eq!(actor_of_commit(duplicate_actor), None);
        let duplicate_agent = "Work Items: create definition\n\nWork-Items-Actor: alice\n\
            Work-Items-Agent: claude\nWork-Items-Agent: opus\n";
        assert_eq!(actor_of_commit(duplicate_agent), None);
        let agent_before_actor = "Work Items: create definition\n\nWork-Items-Agent: claude\n\
            Work-Items-Actor: alice\n";
        assert_eq!(actor_of_commit(agent_before_actor), None);
        let agent_before_a_later_actor =
            "Work Items: create definition\n\nWork-Items-Agent: claude\nWork-Items-Actor: alice\nWork-Items-Actor: bob\n";
        assert_eq!(actor_of_commit(agent_before_a_later_actor), None);
    }

    #[test]
    fn whitespace_only_names_are_refused() {
        assert!(Actor::human("   ").is_err());
        assert!(Actor::agent("   ", "claude").is_err());
        assert!(Actor::agent("alice", "   ").is_err());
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
