//! The local safe-stop budget table. It ships unverified and fails closed until a bound is measured.

use std::collections::BTreeMap;
use std::time::Duration;

use super::types::{Capability, EntryCategory, Refusal, RefusalCode, UpperBound};

/// Measured safe-stop bounds per capability and entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BudgetTable {
    bounds: BTreeMap<(Capability, EntryCategory), UpperBound>,
}

impl BudgetTable {
    /// Every controlled path starts unverified. No host may admit a controlled path until it
    /// installs a measured value.
    pub fn unverified_default() -> Self {
        let mut bounds = BTreeMap::new();
        for capability in [Capability::Harness, Capability::Review, Capability::Dfm, Capability::Mcp, Capability::Control] {
            for entry in EntryCategory::CONTROLLED {
                bounds.insert((capability, entry), UpperBound::Unverified);
            }
        }
        Self { bounds }
    }

    pub fn set_bound(&mut self, capability: Capability, entry: EntryCategory, bound: UpperBound) {
        self.bounds.insert((capability, entry), bound);
    }

    /// Record a measured safe-stop bound. Callers must have evidence for the value.
    pub fn set_verified(&mut self, capability: Capability, entry: EntryCategory, bound: Duration) {
        self.set_bound(capability, entry, UpperBound::Verified(bound));
    }

    pub fn bound(&self, capability: Capability, entry: EntryCategory) -> UpperBound {
        self.bounds.get(&(capability, entry)).copied().unwrap_or(UpperBound::Unverified)
    }

    pub fn is_verified(&self, capability: Capability, entry: EntryCategory) -> bool {
        entry.is_free() || matches!(self.bound(capability, entry), UpperBound::Verified(_))
    }

    /// The safe-stop bound for one request, or a refusal.
    ///
    /// Free human entries consult neither the network nor this table. For a controlled entry, a
    /// verified bound is required and the caller's remaining local authorization must cover it.
    pub fn require(&self, capability: Capability, entry: EntryCategory, remaining: Duration) -> Result<Duration, Refusal> {
        if entry.is_free() {
            return Ok(remaining);
        }
        if entry == EntryCategory::Unknown {
            return Err(Refusal::new(RefusalCode::UnsafeToStart, "the request entry is unclassified"));
        }
        match self.bound(capability, entry) {
            UpperBound::Unverified => Err(Refusal::new(RefusalCode::UnsafeToStart, "this controlled path has no verified safe-stop bound")),
            UpperBound::Verified(bound) if remaining < bound => {
                Err(Refusal::new(RefusalCode::UnsafeToStart, "the remaining local authorization is shorter than the safe-stop bound"))
            }
            UpperBound::Verified(bound) => Ok(bound),
        }
    }
}
