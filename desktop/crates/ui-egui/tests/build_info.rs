//! The build-info record (`src/build_info.rs`) and Help › About's commit and date stamps
//! (`build.rs`, `src/build_stamps.rs`): known inputs give the exact bytes and stamps, and this
//! build's record and stamps follow the environment it was compiled in. An integration test so it
//! runs where the library's own test modules cannot build (see Cargo.toml).
#![cfg(not(target_arch = "wasm32"))]

// The stamp logic build.rs runs, included the way build.rs includes it.
#[path = "../src/build_stamps.rs"]
mod build_stamps;

use solidcraft_ui_egui::build_info::{self, Fields, KEYS, RECORD, RELEASE_BUILD, SOLIDCRAFT_VERSION};
use solidcraft_ui_egui::{help, update};
use std::ffi::OsStr;

const REVISION: &str = "4f0c2b7d9e1a3c5b6d8e0f1a2b3c4d5e6f708192";
const MALFORMED_EPOCHS: [&str; 8] = ["", "-1", "+5", "1.5", " 1", "1e9", "253402300800", "99999999999999999999"];

/// Today's UTC date on the host clock.
fn today() -> String {
    build_stamps::build_date(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

/// The record's `key=value` fields, or `None` when it is not one well-formed V1 record. Written
/// from the layout in `src/build_info.rs`, as the release pipeline's reader is.
fn fields(record: &[u8]) -> Option<Vec<(String, String)>> {
    let body = record.strip_prefix(b"INTCAD_BUILD_INFO_V1\0")?.strip_suffix(b"\0\x1e")?;
    if body.contains(&0x1e) {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    text.split('\0').map(|field| field.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect()
}

#[test]
fn known_inputs_give_the_exact_record() {
    const RELEASE: Fields = Fields { release: true, version: "0.1.4", commit: REVISION, date: "2026-12-14", account: "none" };
    let record = build_info::encode::<{ build_info::encoded_len(&RELEASE) }>(&RELEASE);
    assert_eq!(
        record.as_slice(),
        b"INTCAD_BUILD_INFO_V1\0release=1\0version=0.1.4\0commit=4f0c2b7d9e1a3c5b6d8e0f1a2b3c4d5e6f708192\0date=2026-12-14\0account=none\0\x1e"
            .as_slice()
    );
    // A development build: no SOLIDCRAFT_VERSION and no Git, with account values set.
    const DEV: Fields = Fields {
        release: false,
        version: "",
        commit: "",
        date: "1980-01-01",
        account: "sha256:9c37039da9cf89a931969ec149b4bcaac722c42de060b0780f7b443f81dab0ab",
    };
    let record = build_info::encode::<{ build_info::encoded_len(&DEV) }>(&DEV);
    assert_eq!(
        record.as_slice(),
        b"INTCAD_BUILD_INFO_V1\0release=0\0version=\0commit=\0date=1980-01-01\0account=sha256:9c37039da9cf89a931969ec149b4bcaac722c42de060b0780f7b443f81dab0ab\0\x1e"
            .as_slice()
    );
}

#[test]
fn release_is_the_update_rule() {
    assert!(build_info::release_rule(Some("0.1.4"), false));
    assert!(!build_info::release_rule(Some("0.1.4"), true), "a debug build is never a release build");
    assert!(!build_info::release_rule(Some(""), false), "an empty SOLIDCRAFT_VERSION is unset");
    assert!(!build_info::release_rule(None, false));
    assert_eq!(update::release_build(), RELEASE_BUILD);
}

#[test]
fn known_environment_gives_the_help_stamps() {
    // SOURCE_DATE_EPOCH: the UTC date of those seconds; unset leaves the host clock.
    assert_eq!(build_stamps::source_date_epoch(Some(OsStr::new("1797292799"))), Ok(Some(1_797_292_799)));
    assert_eq!(build_stamps::build_date(1_797_292_799), "2026-12-14");
    assert_eq!(build_stamps::build_date(1_797_292_800), "2026-12-15");
    assert_eq!(build_stamps::build_date(315_532_800), "1980-01-01");
    assert_eq!(build_stamps::build_date(0), "1970-01-01");
    assert_eq!(build_stamps::build_date(253_402_300_799), "9999-12-31");
    assert_eq!(build_stamps::source_date_epoch(None), Ok(None));
    for malformed in MALFORMED_EPOCHS {
        assert!(build_stamps::source_date_epoch(Some(OsStr::new(malformed))).is_err(), "SOURCE_DATE_EPOCH={malformed:?}");
    }
    // SOURCE_DATE_EPOCH counts only in a release build (SOLIDCRAFT_RELEASE=1): there it is the date.
    let release_date = build_stamps::build_secs(true, Some(OsStr::new("1797292799"))).map(build_stamps::build_date);
    assert_eq!(release_date, Ok("2026-12-14".to_string()));
    // Not a release: today's UTC date on the host clock, whatever SOURCE_DATE_EPOCH says (a Nix
    // shell sets 315532800, 1980-01-01, for every build), and a malformed value is no error.
    for epoch in [Some("315532800"), Some("1797292799"), Some("1.5"), None] {
        let before = today();
        let date = build_stamps::build_secs(false, epoch.map(OsStr::new)).map(build_stamps::build_date);
        let after = today();
        assert!(date == Ok(before.clone()) || date == Ok(after.clone()), "SOURCE_DATE_EPOCH={epoch:?}: {date:?}, today {before}");
    }
    // A release without SOURCE_DATE_EPOCH keeps the host clock too.
    let before = today();
    let date = build_stamps::build_secs(true, None).map(build_stamps::build_date);
    assert!(date == Ok(before.clone()) || date == Ok(today()), "{date:?}");
    // A release with a malformed value: an error, on which build.rs fails the build.
    for malformed in MALFORMED_EPOCHS {
        assert!(build_stamps::build_secs(true, Some(OsStr::new(malformed))).is_err(), "SOURCE_DATE_EPOCH={malformed:?}");
    }
    // SOLIDCRAFT_GIT_REVISION_OVERRIDE: a full revision gives its first 12 digits, without `+`.
    assert_eq!(build_stamps::revision_override(Some(REVISION)), Some(REVISION));
    assert_eq!(build_stamps::commit_stamp(build_stamps::revision_override(Some(REVISION)), Some("9d647860"), true), "4f0c2b7d9e1a");
    // Anything but 40 hex digits is ignored, as the Mastra binding always did: Git decides.
    for ignored in ["", &REVISION[..39], "4f0c2b7d9e1a3c5b6d8e0f1a2b3c4d5e6f70819g", &format!("{REVISION}0")] {
        assert_eq!(build_stamps::revision_override(Some(ignored)), None, "{ignored:?}");
    }
    assert_eq!(build_stamps::revision_override(None), None);
    assert_eq!(build_stamps::commit_stamp(None, Some("9d647860"), true), "9d647860+");
    assert_eq!(build_stamps::commit_stamp(None, Some("9d647860"), false), "9d647860");
    assert_eq!(build_stamps::commit_stamp(None, None, false), "unknown");
    // The account values: `none`, or the digest of the bytes macOS's account record holds.
    assert_eq!(build_stamps::account_digest([None, None, None]), "none");
    assert_eq!(
        build_stamps::account_digest([Some("client_01EXAMPLE"), Some("https://auth.example.test"), Some("https://intcad.example.test")]),
        "sha256:9c37039da9cf89a931969ec149b4bcaac722c42de060b0780f7b443f81dab0ab"
    );
    assert_eq!(
        build_stamps::account_digest([None, Some("https://auth.example.test"), None]),
        "sha256:7ed67c20b371fbb3d3e6d35833f1e8e86d15f14dbf820d23bca8868976267009"
    );
}

/// The compiled record and About's stamps follow the environment this build ran in: `build.rs`
/// honoured SOURCE_DATE_EPOCH (in a release build only), the revision override and the account
/// values, and `release` is `update::release_build()`. Cargo compiles this test and the library
/// with the same environment.
#[test]
fn this_build_carries_its_environment() {
    let Some(fields) = fields(&RECORD) else { panic!("not one V1 record: {:?}", String::from_utf8_lossy(&RECORD)) };
    let keys: Vec<&str> = fields.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, KEYS);
    let value = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default();
    assert_eq!(value("release"), if update::release_build() { "1" } else { "0" });
    assert_eq!(value("version"), option_env!("SOLIDCRAFT_VERSION").unwrap_or(""));
    assert_eq!(SOLIDCRAFT_VERSION, option_env!("SOLIDCRAFT_VERSION"));
    assert_eq!(value("date"), help::BUILD_DATE);
    let commit = value("commit");
    assert!(commit.is_empty() || build_stamps::is_full_revision(&commit), "commit={commit}");
    match option_env!("SOURCE_DATE_EPOCH") {
        Some(epoch) if option_env!("SOLIDCRAFT_RELEASE") == Some("1") => {
            let date = build_stamps::source_date_epoch(Some(OsStr::new(epoch))).map(|secs| secs.map(build_stamps::build_date));
            assert_eq!(date, Ok(Some(help::BUILD_DATE.to_string())), "SOURCE_DATE_EPOCH={epoch}");
        }
        // The host clock when build.rs last ran: a well-formed date, not after today.
        _ => {
            let date = help::BUILD_DATE;
            assert!(date.len() == 10 && date <= today().as_str(), "BUILD_DATE={date}");
        }
    }
    if let Some(revision) = build_stamps::revision_override(option_env!("SOLIDCRAFT_GIT_REVISION_OVERRIDE")) {
        assert_eq!(help::COMMIT, &revision[..12]);
        assert_eq!(commit, revision);
    }
    // `option_env!` needs literal names: they are build.rs's, in its order.
    assert_eq!(build_stamps::ACCOUNT_KEYS, ["INTCAD_WORKOS_PUBLIC_CLIENT_ID", "INTCAD_AUTHKIT_VERIFICATION_ORIGIN", "INTCAD_PRODUCT_HTTPS_ORIGIN"]);
    let account = build_stamps::account_digest([
        option_env!("INTCAD_WORKOS_PUBLIC_CLIENT_ID"),
        option_env!("INTCAD_AUTHKIT_VERIFICATION_ORIGIN"),
        option_env!("INTCAD_PRODUCT_HTTPS_ORIGIN"),
    ]);
    assert_eq!(value("account"), account);
}
