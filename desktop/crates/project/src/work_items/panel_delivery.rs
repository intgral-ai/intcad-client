//! Read-only inventory of the frozen tree that the Tickets reviewer can confirm.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Git, format, integrate::IntegrationError, panel_preview::{ComparisonPreviewJob, is_preview_file, reopen_editor_model}};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReviewFile {
    pub(super) path: String,
    pub(super) mode: String,
    pub(super) object: Option<String>,
    pub(super) can_preview: bool,
}

/// Validate task records and *every* model in the immutable combined tree,
/// including unchanged models. This slice cannot validate external references,
/// assemblies or drawings; refuse them rather than consulting live files.
pub(super) fn validated_models(git: &Git, candidate: &str) -> Result<Vec<ReviewFile>, IntegrationError> {
    let invalid = |msg: &str| IntegrationError::Invalid(msg.into());
    let output = git.output(&["ls-tree", "-r", "-z", "--full-tree", candidate])?;
    if !output.status.success() {
        return Err(invalid("could not inspect the combined delivery tree"));
    }
    let entries = std::str::from_utf8(&output.stdout).map_err(|_| invalid("the delivery tree contains a non-UTF-8 path"))?;
    let mut models = Vec::new();
    let mut items = BTreeMap::new();
    let mut event_owners = BTreeSet::new();
    let mut record_bytes = 0usize;
    let mut records = 0usize;
    for entry in entries.split_terminator('\0') {
        let (metadata, path) = entry.split_once('\t').ok_or_else(|| invalid("invalid delivery tree entry"))?;
        let mut fields = metadata.split_whitespace();
        let (Some(mode), Some("blob"), Some(blob), None) = (fields.next(), fields.next(), fields.next(), fields.next())
        else { return Err(invalid(&format!("`{path}` is not a regular file in the delivery tree"))); };
        if !matches!(mode, "100644" | "100755") {
            return Err(invalid(&format!("`{path}` is not a regular file in the delivery tree")));
        }
        if let Some(relative) = path.strip_prefix(".intcad/work-items/") {
            records += 1;
            if records > 1024 {
                return Err(invalid("too many Work Item records for this delivery review"));
            }
            let size = git.text(&["cat-file", "-s", blob])?.parse::<usize>()
                .map_err(|_| invalid("could not verify the Work Item record size"))?;
            record_bytes = record_bytes.saturating_add(size);
            if size > 256 * 1024 || record_bytes > 8 * 1024 * 1024 {
                return Err(invalid("Work Item records exceed the delivery validation budget"));
            }
            let bytes = git.object_bytes(blob)?.ok_or_else(|| invalid(&format!("`{path}` is missing")))?;
            let bad_record = |message: String| invalid(&format!("`{path}`: {message}"));
            let (id, tail) = relative.split_once('/').unwrap_or((relative, ""));
            if tail == format::ITEM_FILE {
                let item = format::parse_item(&bytes).map_err(|error| bad_record(error.to_string()))?;
                if item.id != id || !item.editable() || !format::KINDS.contains(&item.kind.as_str()) {
                    return Err(bad_record("unsupported Work Item definition or mismatched identity".into()));
                }
                items.insert(item.id.clone(), item);
            } else if let Some(event) = format::event_id(path, id) {
                format::safe_id(id).and_then(|()| format::safe_id(&event))
                    .map_err(|error| bad_record(error.to_string()))?;
                let entry = format::parse_event(&bytes).map_err(|error| bad_record(error.to_string()))?;
                if entry.v != format::SCHEMA_VERSION {
                    return Err(bad_record("unsupported Work Item event version".into()));
                }
                event_owners.insert(id.to_owned());
            } else if relative == "legacy-read-only" || (id == "import" && tail.ends_with(".json")) {
                // Migration records remain evidence, not editable Work Item definitions.
                if relative != "legacy-read-only" {
                    serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|error| bad_record(error.to_string()))?;
                }
            } else {
                return Err(bad_record("unsupported file in Work Item records".into()));
            }
        } else if is_preview_file(path, mode) {
            let pin = ComparisonPreviewJob { git: git.operation(), revision: candidate.into(), path: path.into(),
                stage: 4, mode: mode.into(), object: blob.into() };
            let bytes = pin.checked_blob().map_err(|error| invalid(&format!("`{path}`: {error}")))?;
            if std::path::Path::new(path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                && !native_json(&bytes).map_err(|error| invalid(&format!("`{path}`: {error}")))?
            {
                continue;
            }
            if models.len() == 16 {
                return Err(invalid("too many CAD models for this delivery review"));
            }
            reopen_editor_model(&bytes).map_err(|error| invalid(&format!("`{path}`: {error}")))?;
            models.push(ReviewFile { path: path.into(), mode: mode.into(), object: Some(blob.into()), can_preview: true });
        } else if solidcraft_io::is_design_container_path(std::path::Path::new(path))
            || solidcraft_io::is_drawing_path(path)
        {
            return Err(invalid(&format!("`{path}` is outside the supported delivery model scope")));
        }
    }
    for owner in event_owners {
        if !items.contains_key(&owner) {
            return Err(invalid(&format!("Work Item `{owner}` has events but no definition in the candidate")));
        }
    }
    for item in items.values() {
        for link in &item.links {
            let peer = items.get(&link.id).ok_or_else(|| invalid(&format!("Work Item `{}` links to `{}`, which is absent from the candidate", item.id, link.id)))?;
            if (link.rel == "requires" && peer.kind != "requirement") || (link.rel == "parent" && !matches!(peer.kind.as_str(), "ticket" | "goal")) {
                return Err(invalid(&format!("Work Item `{}` has an invalid `{}` link to `{}`", item.id, link.rel, link.id)));
            }
        }
    }
    Ok(models)
}

/// A JSON extension is only a hint. Classify the bounded frozen bytes,
/// and keep declared-but-unreadable native formats on the validation path.
fn native_json(bytes: &[u8]) -> Result<bool, serde_json::Error> {
    if solidcraft_io::is_design_container(bytes) {
        return Ok(true);
    }
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let Some(object) = value.as_object() else { return Ok(false) };
    // The typed header also rejects ambiguous duplicate format declarations.
    #[derive(Deserialize)]
    struct Header { format: Option<serde_json::Value> }
    let header: Header = serde_json::from_slice(bytes)?;
    let declared = header.format.as_ref().and_then(serde_json::Value::as_str)
        .is_some_and(|tag| tag.starts_with("solidcraft/")
            || tag.starts_with(solidcraft_doc::format::LEGACY_FORMAT_PREFIX)
            || tag.starts_with("solidcraft-drawing/"));
    let legacy_shape = !object.contains_key("format")
        && ["name", "params", "features"].into_iter().all(|key| object.contains_key(key));
    Ok(declared || legacy_shape)
}

pub(super) fn changes(git: &Git, previous: &str, candidate: &str) -> Result<Vec<ReviewFile>, IntegrationError> {
    let invalid = || IntegrationError::Invalid("could not verify the frozen delivery's changed paths".into());
    let output = git.output(&["diff-tree", "-r", "-z", "--raw", "--no-abbrev", "--no-renames",
        "--no-commit-id", previous, candidate])?;
    if !output.status.success() {
        return Err(invalid());
    }
    let text = std::str::from_utf8(&output.stdout).map_err(|_| invalid())?;
    let mut records = text.split_terminator('\0');
    let mut files = Vec::new();
    while let Some(header) = records.next() {
        if files.len() == 256 {
            return Err(IntegrationError::Invalid("too many changed paths for the Tickets delivery review".into()));
        }
        let path = records.next().ok_or_else(invalid)?;
        let mut fields = header.strip_prefix(':').ok_or_else(invalid)?.split_whitespace();
        let [Some(_), Some(mode), Some(_), Some(blob), Some(_), None] =
            [fields.next(), fields.next(), fields.next(), fields.next(), fields.next(), fields.next()]
        else { return Err(invalid()) };
        let object = (mode != "000000").then(|| blob.to_owned());
        files.push(ReviewFile { path: path.into(), mode: mode.into(), object, can_preview: is_preview_file(path, mode) });
    }
    Ok(files)
}
