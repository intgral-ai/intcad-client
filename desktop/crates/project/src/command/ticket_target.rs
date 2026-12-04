use std::{fs, io::ErrorKind, path::{Path, PathBuf}};

use serde_json::Value;
use solidcraft_engine::{DocumentStamp, Session};
use solidcraft_io::vfs::{self, PathScope};

use crate::project::{self, Project, tickets};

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
    #[error("the request's file scope does not permit the ticket store")]
    FileScope,
    #[error("this guarded route only supports creating or drafting a ticket")]
    Unsupported,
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

    /// Invoke a single creation after the host has authorized the request. A
    /// refused target or scope is reported separately from a handler failure.
    pub fn create_ticket(
        &self,
        session: &mut Session,
        host: &tickets::Host,
        scope: &PathScope,
        id: &str,
        params: &Value,
    ) -> Result<solidcraft_engine::Result<Value>, TicketTargetError> {
        let spec = super::find(id).filter(|s| matches!(s.id, "ticket.create" | "ticket.draft")).ok_or(TicketTargetError::Unsupported)?;
        // The viewport services wants_view on a later frame, outside this
        // request's scope and document pin. Do not schedule that work here.
        if params.get("view").and_then(Value::as_bool) == Some(true) {
            return Err(TicketTargetError::Unsupported);
        }
        let root = &self.project.root;
        let own_scope = PathScope::new([root.clone()]);
        let allowed = |path: &Path| check_path(path, scope, &own_scope);
        session.check_document_stamp(&self.document).map_err(|_| TicketTargetError::DocumentChanged)?;
        allowed(&self.project.design)?;
        let meta = root.join(project::FOLDER);
        allowed(&meta)?;
        for name in [project::MANIFEST, project::CI, project::CRITICAL, project::TICKETS] {
            allowed(&meta.join(name))?;
        }
        self.check(session)?;
        check_store(root, scope)?;
        if host.limit.plan == tickets::Plan::Free {
            for root in &host.limit.projects {
                check_store(root, scope)?;
            }
        }
        // The store uses std::fs, so the scope's checks above are explicit.
        // Keep the caller's scope active for any VFS-aware handler operation as well.
        let result = vfs::scoped(Some(scope.clone()), || super::execute(session, host, spec.id, params));
        result.ok_or(TicketTargetError::Unsupported)
    }
}

fn check_path(path: &Path, scope: &PathScope, own_scope: &PathScope) -> Result<(), TicketTargetError> {
    let path = path.to_str().ok_or(TicketTargetError::FileScope)?;
    scope.check(path).and_then(|_| own_scope.check(path)).map_err(|_| TicketTargetError::FileScope)
}

fn check_store(root: &Path, scope: &PathScope) -> Result<(), TicketTargetError> {
    let own_scope = PathScope::new([root.to_path_buf()]);
    let dir = tickets::folder(root);
    check_path(&dir, scope, &own_scope)?;
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(TicketTargetError::FileScope),
    };
    for entry in entries {
        let path = entry.map_err(|_| TicketTargetError::FileScope)?.path();
        if path.file_name().is_some_and(|name| name == tickets::EVENTS) || path.extension().is_some_and(|ext| ext == "json") {
            check_path(&path, scope, &own_scope)?;
            let meta = fs::symlink_metadata(&path).map_err(|_| TicketTargetError::FileScope)?;
            if !meta.is_file() {
                return Err(TicketTargetError::FileScope);
            }
            #[cfg(unix)]
            if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
                return Err(TicketTargetError::FileScope);
            }
        }
    }
    Ok(())
}
