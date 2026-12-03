use std::path::{Path, PathBuf};

use solidcraft_engine::{DocumentStamp, Session};

use crate::project::Project;

/// A target pinned by the trusted host during admission, not a wire credential.
/// Recheck it immediately before executing a queued ticket command. It does not
/// replace account, path-scope, cancellation, or command authorization checks.
#[derive(Clone, Debug)]
pub struct TicketTarget {
    document: DocumentStamp,
    project: ProjectTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectTarget {
    design: PathBuf,
    root: PathBuf,
    id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum TicketTargetError {
    #[error("the document changed before the ticket command could apply")]
    DocumentChanged,
    #[error("the current design does not belong to a readable project")]
    ProjectUnavailable,
    #[error("the design's project changed before the ticket command could apply")]
    ProjectChanged,
}

impl ProjectTarget {
    fn read(session: &Session) -> Option<Self> {
        let path = Path::new(session.path.as_deref()?);
        // Resolve membership from the same path as the ticket handler. Canonicalize
        // only after lookup so a symlink does not pick a different project here.
        let project = Project::of(path).ok()??;
        let root = project.root();
        let root = if root.as_os_str().is_empty() { Path::new(".") } else { root };
        Some(Self { design: path.canonicalize().ok()?, root: root.canonicalize().ok()?, id: project.manifest().id.clone() })
    }
}

impl TicketTarget {
    /// Capture the target at trusted admission. This is an identity precondition,
    /// not write authorization or a replacement for the host's filesystem scope.
    pub fn capture(session: &mut Session, expected: &DocumentStamp) -> Result<Self, TicketTargetError> {
        session.check_document_stamp(expected).map_err(|_| TicketTargetError::DocumentChanged)?;
        let project = ProjectTarget::read(session).ok_or(TicketTargetError::ProjectUnavailable)?;
        Ok(Self { document: expected.clone(), project })
    }

    pub fn check(&self, session: &mut Session) -> Result<(), TicketTargetError> {
        session.check_document_stamp(&self.document).map_err(|_| TicketTargetError::DocumentChanged)?;
        if ProjectTarget::read(session).as_ref() != Some(&self.project) {
            return Err(TicketTargetError::ProjectChanged);
        }
        Ok(())
    }
}
