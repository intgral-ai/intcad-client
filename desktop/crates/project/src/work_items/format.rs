//! Version 1 of the Work Items project format.
//!
//! One definition per item lives at `.intcad/work-items/<id>/item.json`; one file per independent
//! event lives at `.intcad/work-items/<id>/events/<event-id>.json`. Both are UTF-8 JSON. Unknown
//! members are preserved so a newer writer's additions survive a round trip by an older one.

use std::fmt;

use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// The format this module writes and the newest one it can edit.
pub const SCHEMA_VERSION: u32 = 1;
/// The definition file's name inside an item directory.
pub const ITEM_FILE: &str = "item.json";
/// The event directory's name inside an item directory.
pub const EVENTS_DIR: &str = "events";
/// The directory, relative to the project root, that holds every item.
pub const ROOT: &str = "work-items";

/// The core members every item definition writes, which must appear once and which a draft's
/// extension map must not set.
pub const ITEM_MEMBERS: [&str; 7] = ["v", "id", "kind", "title", "key", "description", "links"];

/// The item kinds of version 1. A kind outside this set is preserved but not interpreted.
pub const KINDS: [&str; 4] = ["goal", "ticket", "requirement", "decision"];

/// One Work Item definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Format version. Version 1 is editable; a newer version is read-only.
    pub v: u32,
    /// Lowercase UUID, or a safe legacy identifier kept canonical during import.
    pub id: String,
    /// `goal`, `ticket`, `requirement` or `decision`; unknown values are preserved.
    pub kind: String,
    /// The human-readable title. Editing it never renames a branch.
    pub title: String,
    /// The display key, such as `T01`. It is not the identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The body of the item, including requirement or decision fields that version 1 does not
    /// interpret yet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Typed edges to other definitions, by id and never by title. A raw `null` reads as no
    /// links (a hand-written or older patch may use it).
    #[serde(default, deserialize_with = "deserialize_null_default", skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// Fields written by a newer writer, preserved on round trip.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `null` for a defaulted collection reads as empty; a missing member is handled by
/// `#[serde(default)]`, but a raw patch can write the member explicitly as null.
fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// A `{rel, id}` edge, such as `parent`, `requires` or `resolves`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The relationship: `parent`, `requires`, `resolves` or a newer name.
    pub rel: String,
    /// The target definition's id.
    pub id: String,
    /// Members written by a newer writer.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One independent record on an item, stored in its own file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Format version.
    pub v: u32,
    /// `comment`, `check`, `delivery`, `decision` and so on. Unknown types are preserved.
    #[serde(rename = "type")]
    pub kind: String,
    /// The recorded actor. Attribution is a claim unless host policy verifies identity.
    pub actor: String,
    /// The event's text, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Event-specific fields, such as check inputs or a delivery confirmation tuple.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Why a definition could not be interpreted.
#[derive(Debug)]
pub enum FormatError {
    /// The JSON is malformed.
    Json(serde_json::Error),
    /// The file is not an item definition.
    Missing(&'static str, String),
    /// A newer version is read-only in this build.
    NewerVersion { found: u32, supported: u32 },
    /// A core member appears more than once, so the decoded value cannot prove which was meant.
    Duplicate { member: &'static str, id: String },
    /// An identity is not a single safe path component.
    UnsafeId(String),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "{error}"),
            Self::Missing(member, id) => write!(f, "`{id}` has no `{member}` member"),
            Self::NewerVersion { found, supported } => {
                write!(
                    f,
                    "format version {found} is newer than the supported version {supported}; open it read-only"
                )
            }
            Self::Duplicate { member, id } => write!(
                f,
                "`{id}` repeats the `{member}` member; a definition must name it once"
            ),
            Self::UnsafeId(id) => write!(f, "`{id}` is not a safe single path component"),
        }
    }
}

impl std::error::Error for FormatError {}

impl From<serde_json::Error> for FormatError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl Item {
    /// Make an item with every required member and no extensions.
    pub fn new(id: String, kind: &str, title: String) -> Self {
        Self {
            v: SCHEMA_VERSION,
            id,
            kind: kind.into(),
            title,
            key: None,
            description: String::new(),
            links: Vec::new(),
            extra: Map::new(),
        }
    }

    /// The repository-relative path of the definition.
    pub fn path(id: &str) -> String {
        format!(".intcad/{ROOT}/{id}/{ITEM_FILE}")
    }

    /// The repository-relative directory of the item's events.
    pub fn event_dir(id: &str) -> String {
        format!(".intcad/{ROOT}/{id}/{EVENTS_DIR}")
    }

    /// The repository-relative path of one event file.
    pub fn event_path(id: &str, event_id: &str) -> String {
        format!(".intcad/{ROOT}/{id}/{EVENTS_DIR}/{event_id}.json")
    }

    /// Check that the identity is a safe path component and that the definition is internally
    /// consistent.
    pub fn validate(&self) -> Result<(), FormatError> {
        safe_id(&self.id)?;
        if self.v > SCHEMA_VERSION {
            return Err(FormatError::NewerVersion {
                found: self.v,
                supported: SCHEMA_VERSION,
            });
        }
        if self.title.trim().is_empty() {
            return Err(FormatError::Missing("title", self.id.clone()));
        }
        if self.kind.trim().is_empty() {
            return Err(FormatError::Missing("kind", self.id.clone()));
        }
        for link in &self.links {
            if link.rel.trim().is_empty() {
                return Err(FormatError::Missing("rel", self.id.clone()));
            }
            safe_id(&link.id)?;
        }
        Ok(())
    }

    /// Whether this build may edit the item.
    pub fn editable(&self) -> bool {
        self.v == SCHEMA_VERSION
    }
}

impl Event {
    /// Make an event with the required members.
    pub fn new(kind: &str, actor: String, text: Option<String>) -> Self {
        Self {
            v: SCHEMA_VERSION,
            kind: kind.into(),
            actor,
            text,
            extra: Map::new(),
        }
    }
}

/// Parse an item definition. Unknown members survive in `extra`.
pub fn parse_item(bytes: &[u8]) -> Result<Item, FormatError> {
    let item: Item = serde_json::from_slice(bytes)?;
    if item.v > SCHEMA_VERSION {
        return Err(FormatError::NewerVersion {
            found: item.v,
            supported: SCHEMA_VERSION,
        });
    }
    if let Some(member) = duplicate_member(bytes, &ITEM_MEMBERS)? {
        return Err(FormatError::Duplicate {
            member,
            id: item.id,
        });
    }
    item.validate()?;
    Ok(item)
}

/// Refuse a core member that appears more than once in the raw object. `serde_json` keeps the
/// last duplicate silently, so the decoded value alone cannot prove which one was written.
fn duplicate_member(
    bytes: &[u8],
    members: &'static [&'static str],
) -> Result<Option<&'static str>, FormatError> {
    struct Scan {
        members: &'static [&'static str],
    }

    impl<'de> Visitor<'de> for Scan {
        type Value = Option<&'static str>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a Work Item definition object")
        }

        fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut seen: Vec<&'static str> = Vec::new();
            let mut duplicate = None;
            while let Some(key) = map.next_key::<String>()? {
                if let Some(member) = self
                    .members
                    .iter()
                    .copied()
                    .find(|member| *member == key.as_str())
                {
                    if seen.contains(&member) && duplicate.is_none() {
                        duplicate = Some(member);
                    }
                    seen.push(member);
                }
                map.next_value::<IgnoredAny>()?;
            }
            Ok(duplicate)
        }
    }

    serde_json::Deserializer::from_slice(bytes)
        .deserialize_map(Scan { members })
        .map_err(FormatError::Json)
}

/// Parse one event file. The directory, not the file, identifies its item.
pub fn parse_event(bytes: &[u8]) -> Result<Event, FormatError> {
    let event: Event = serde_json::from_slice(bytes)?;
    if event.v > SCHEMA_VERSION {
        return Err(FormatError::NewerVersion {
            found: event.v,
            supported: SCHEMA_VERSION,
        });
    }
    if event.kind.trim().is_empty() {
        return Err(FormatError::Missing("type", "event".into()));
    }
    Ok(event)
}

/// Serialize a definition for storage. The trailing newline keeps textual diffs readable.
pub fn item_bytes(item: &Item) -> Result<Vec<u8>, FormatError> {
    let mut bytes = serde_json::to_vec_pretty(item)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Serialize an event for storage.
pub fn event_bytes(event: &Event) -> Result<Vec<u8>, FormatError> {
    let mut bytes = serde_json::to_vec_pretty(event)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// The id of a definition path, when it is exactly `.intcad/work-items/<id>/item.json`.
pub fn definition_id(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(&format!(".intcad/{ROOT}/"))?;
    let id = rest.strip_suffix(&format!("/{ITEM_FILE}"))?;
    (!id.is_empty() && !id.contains('/')).then_some(id)
}

/// The id of an event file path, when it is under the item's event directory.
pub fn event_id(path: &str, item_id: &str) -> Option<String> {
    let prefix = Item::event_dir(item_id);
    let file = path.strip_prefix(&prefix)?.strip_prefix('/')?;
    let id = file.strip_suffix(".json")?;
    if id.is_empty() || id.contains('/') {
        None
    } else {
        Some(id.to_string())
    }
}

/// Accept only a lowercase-or-legacy identity that is one path component.
pub fn safe_id(id: &str) -> Result<(), FormatError> {
    if id.is_empty() || id.len() > 128 {
        return Err(FormatError::UnsafeId(id.into()));
    }
    if id.trim() != id || id == "." || id == ".." {
        return Err(FormatError::UnsafeId(id.into()));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(FormatError::UnsafeId(id.into()));
    }
    Ok(())
}

/// A display key such as `T01` or `G01`, from the kind and the next free number.
pub fn next_key(item_kind: &str, taken: &[String]) -> String {
    let prefix = match item_kind {
        "goal" => "G",
        "ticket" => "T",
        "requirement" => "R",
        "decision" => "D",
        _ => "W",
    };
    let mut next = 1_u32;
    for key in taken {
        if let Some(number) = key
            .strip_prefix(prefix)
            .and_then(|number| number.parse::<u32>().ok())
        {
            next = next.max(number.saturating_add(1));
        }
    }
    format!("{prefix}{next:02}")
}

/// A lowercase version 4 UUID-shaped identity, from a randomly seeded hasher plus the clock and
/// process id. It is an identity, never a secret.
pub fn new_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let mut first = RandomState::new().build_hasher();
    first.write_u128(nanos);
    first.write_u64(pid);
    let mut second = RandomState::new().build_hasher();
    second.write_u128(nanos.rotate_left(64));
    second.write_u64(pid);
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&first.finish().to_be_bytes());
    bytes[8..].copy_from_slice(&second.finish().to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_members_survive_a_round_trip() {
        let bytes = br#"{
            "v": 1,
            "id": "aa9994ea-90ae-44e2-ba69-2189ecab382d",
            "kind": "ticket",
            "key": "T01",
            "title": "Revise the bracket",
            "description": "Move the mounting hole and add a rib.",
            "links": [{"rel": "parent", "id": "bb9994ea-90ae-44e2-ba69-2189ecab382d"}],
            "future": {"nested": [1, 2, 3]}
        }"#;
        let item = parse_item(bytes).unwrap();
        assert_eq!(item.title, "Revise the bracket");
        assert_eq!(item.extra["future"]["nested"], json!([1, 2, 3]));
        let written = item_bytes(&item).unwrap();
        let again = parse_item(&written).unwrap();
        assert_eq!(again, item, "a round trip must preserve unknown fields");
    }

    #[test]
    fn a_newer_definition_is_read_only() {
        let bytes = br#"{"v": 2, "id": "aa9994ea-90ae-44e2-ba69-2189ecab382d", "kind": "ticket", "title": "Later"}"#;
        let error = parse_item(bytes).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("newer than the supported version")
        );
    }

    #[test]
    fn ids_are_one_safe_path_component() {
        for bad in ["", "../x", "a/b", " ", "T 1", ".."] {
            assert!(safe_id(bad).is_err(), "{bad:?} must be refused as an id");
        }
        assert!(safe_id("aa9994ea-90ae-44e2-ba69-2189ecab382d").is_ok());
        assert!(safe_id("T-1").is_ok());
    }

    #[test]
    fn keys_follow_the_kind_and_skip_taken_numbers() {
        assert_eq!(next_key("ticket", &[]), "T01");
        assert_eq!(next_key("ticket", &["T01".into(), "T03".into()]), "T04");
        assert_eq!(next_key("goal", &["G02".into()]), "G03");
    }

    #[test]
    fn definition_paths_are_identified_by_the_item_directory() {
        let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
        assert_eq!(definition_id(&Item::path(id)), Some(id));
        assert_eq!(definition_id(&Item::event_path(id, "e1")), None);
        assert_eq!(definition_id(".intcad/work-items/import/x.json"), None);
        assert_eq!(definition_id(&format!(".intcad/work-items/{id}/events/notes/item.json")), None);
    }

    #[test]
    fn event_paths_are_identified_by_the_directory() {
        let id = "aa9994ea-90ae-44e2-ba69-2189ecab382d";
        assert_eq!(
            Item::event_path(id, "38317e48-1620-41f3-9488-5ae9efe4722a"),
            format!(".intcad/work-items/{id}/events/38317e48-1620-41f3-9488-5ae9efe4722a.json")
        );
        assert_eq!(
            event_id(&Item::event_path(id, "e1"), id).as_deref(),
            Some("e1")
        );
        assert_eq!(event_id(&Item::path(id), id), None);
    }

    #[test]
    fn generated_ids_are_lowercase_uuid_shaped() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_eq!(id, id.to_lowercase());
        assert_eq!(id.as_bytes()[14], b'4');
        assert!(safe_id(&id).is_ok());
    }
}
