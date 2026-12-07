//! Private Intcad project model and ticket store.
#![forbid(unsafe_code)]

pub mod command;
pub mod factory_data;
pub mod project;
pub mod work_items;

pub mod schema {
    pub use solidcraft_engine::schema::{TypedContract, output_schema_for};
    pub mod project;
    pub mod ticket;
}
