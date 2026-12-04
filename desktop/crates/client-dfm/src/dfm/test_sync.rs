//! Deterministic observation barriers used only by the private Client tests.
//!
//! A barrier pauses a real production worker at a named point so a test can call the real
//! `dfm.cancel` dispatch before the flow continues. It never substitutes for the production
//! settlement or runner.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

/// A test-visible gate: `pass` announces it is entered, then waits for `release`.
#[doc(hidden)]
pub struct TestGate {
    entered: (Mutex<bool>, Condvar),
    release: (Mutex<bool>, Condvar),
}

impl TestGate {
    #[doc(hidden)]
    pub fn new() -> Self {
        Self { entered: (Mutex::new(false), Condvar::new()), release: (Mutex::new(false), Condvar::new()) }
    }

    /// Wait until the production worker reaches the gate.
    #[doc(hidden)]
    pub fn wait_entered(&self) {
        let (lock, cv) = &self.entered;
        let mut open = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while !*open {
            open = cv.wait(open).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Let the production worker continue.
    #[doc(hidden)]
    pub fn release(&self) {
        let (lock, cv) = &self.release;
        *lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
        cv.notify_all();
    }

    fn pass(&self) {
        let (lock, cv) = &self.entered;
        *lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
        cv.notify_all();
        let (lock, cv) = &self.release;
        let mut open = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        while !*open {
            open = cv.wait(open).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

impl Default for TestGate {
    fn default() -> Self {
        Self::new()
    }
}

static GATES: Mutex<Option<HashMap<&'static str, Arc<TestGate>>>> = Mutex::new(None);

#[doc(hidden)]
pub fn set_gate(point: &'static str, gate: Arc<TestGate>) {
    let mut gates = GATES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    gates.get_or_insert_with(HashMap::new).insert(point, gate);
}

#[doc(hidden)]
pub fn clear_gates() {
    if let Ok(mut gates) = GATES.lock() {
        *gates = None;
    }
}

/// Release every currently blocked barrier, then forget them. Used when a fixture unwinds so a
/// panicking test cannot leave the production worker waiting forever.
pub(crate) fn release_all() {
    if let Ok(mut gates) = GATES.lock() {
        if let Some(gates) = gates.as_ref() {
            for gate in gates.values() {
                gate.release();
            }
        }
        *gates = None;
    }
}

pub(crate) fn pass(point: &'static str) {
    let gate = GATES.lock().ok().and_then(|gates| gates.as_ref().and_then(|gates| gates.get(point).cloned()));
    if let Some(gate) = gate {
        gate.pass();
    }
}
