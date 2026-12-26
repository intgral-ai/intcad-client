//! Pure local authorization primitives: capability and entry classification, measured safe-stop
//! budgets, and conservative local deadlines. No credit, billing, hold, ledger or network state.

mod budget;
mod clock;
mod types;

pub use budget::BudgetTable;
#[cfg(test)]
pub use clock::FakeMonotonicClock;
pub use clock::{ConservativeDeadline, MonotonicClock, MonotonicInstant};
pub use types::*;
