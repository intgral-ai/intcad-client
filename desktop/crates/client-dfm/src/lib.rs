//! Private IntCAD DFM slice: commands, facts projection, rules, worker and report store.
//!
//! The generic Platform owns the Session, the model state, the captured candidate and the
//! generic validation port. This crate owns every DFM decision and its project-side report;
//! none of it is registered in the Platform command registry.

pub mod dfm;
pub mod dispatch;
pub use intcad_project::{factory_data, project};
pub mod schema;
pub mod sheet_dfm;
mod sheet_bool;

pub use dfm::{DfmError, DfmOutcome, SheetCheckParameters, check_sheet, flat_no_overlap, validate_flat_parameters, validate_parameters};
pub use project::Project;

/// The source revision of this private slice (the script reports the exact commit).
pub const CLIENT_SLICE: &str = "intcad-client-dfm/0.1.3";
