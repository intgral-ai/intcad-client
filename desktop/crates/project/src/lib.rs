//! Private Intcad project model and ticket store.
#![forbid(unsafe_code)]
// Test fixtures compare owned commit ids with one-element slices; the clone is the clearest
// spelling there and is compiled only for tests.
#![allow(clippy::cloned_ref_to_slice_refs)]

pub mod command;
pub mod factory_data;
pub mod path;
pub mod project;
pub mod work_items;

pub mod schema {
    pub use solidcraft_engine::schema::{TypedContract, output_schema_for};
    pub mod project;
    pub mod ticket;
}
