//! Read-only inventory of the frozen tree that the Tickets reviewer can confirm.

use serde::Serialize;

use super::{Git, integrate::IntegrationError, panel_preview::is_preview_file};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReviewFile {
    pub(super) path: String,
    pub(super) mode: String,
    pub(super) object: Option<String>,
    pub(super) can_preview: bool,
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
