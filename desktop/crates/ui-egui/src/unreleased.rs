//! The release switch for entries whose function is not accepted yet, or does not exist yet.
//!
//! One stored preference, `unreleased_features`, is off by default and has no Preferences
//! control. Every entry hidden for the v0.1.4 trial build asks this module whether it is shown,
//! so the entries cannot drift apart. Turning the stored preference on brings them back without
//! restoring any deleted code or stored value.

use crate::SolveApp;

/// Whether entries held back for a later version are shown. Off by default; see
/// [`crate::prefs::Prefs::unreleased_features`]. No UI writes this value.
pub(crate) fn shown(app: &SolveApp) -> bool {
    app.preferences.unreleased_features
}
