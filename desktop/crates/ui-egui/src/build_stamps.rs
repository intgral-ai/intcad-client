//! The build stamps `build.rs` hands the compiler: the commit and the build date Help › About shows
//! (`help::COMMIT`, `help::BUILD_DATE`) and the account digest of the build-info record
//! (`build_info.rs`). Pure functions of the values `build.rs` reads, so they can be tested:
//! `build.rs` and `tests/build_info.rs` include this file with `#[path]`; the library does not
//! compile it. It needs only std and sha2.

/// The account values the desktop app compiles in, in the order of macOS's account record
/// (`apps/solidcraft/build.rs`).
pub const ACCOUNT_KEYS: [&str; 3] = ["INTCAD_WORKOS_PUBLIC_CLIENT_ID", "INTCAD_AUTHKIT_VERIFICATION_ORIGIN", "INTCAD_PRODUCT_HTTPS_ORIGIN"];

/// The last second whose UTC date has a four-digit year (9999-12-31T23:59:59Z).
const LAST_FOUR_DIGIT_YEAR: u64 = 253_402_300_799;

/// `SOURCE_DATE_EPOCH` (reproducible-builds.org), read by `build_secs` in a release build only:
/// unset leaves the date to the host clock. A set value must be decimal seconds since 1970-01-01
/// UTC; anything else is an error, so a release build fails rather than quietly stamping the
/// host clock.
pub fn source_date_epoch(value: Option<&std::ffi::OsStr>) -> Result<Option<u64>, String> {
    let Some(value) = value else { return Ok(None) };
    let digits = value.to_str().filter(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()));
    match digits.and_then(|text| text.parse::<u64>().ok()).filter(|secs| *secs <= LAST_FOUR_DIGIT_YEAR) {
        Some(secs) => Ok(Some(secs)),
        None => Err(format!("SOURCE_DATE_EPOCH={value:?} is not whole seconds since 1970-01-01 UTC (at most {LAST_FOUR_DIGIT_YEAR})")),
    }
}

/// The seconds `help::BUILD_DATE` stamps. A release build (`SOLIDCRAFT_RELEASE=1`, `release`)
/// takes `SOURCE_DATE_EPOCH` when it is set, and a malformed value is an error. Every other build
/// takes the host clock and ignores the variable: a Nix shell sets it to 315532800 (1980-01-01)
/// for every build, and a stray value must not break a development build.
pub fn build_secs(release: bool, source_date_epoch: Option<&std::ffi::OsStr>) -> Result<u64, String> {
    let pinned = if release { self::source_date_epoch(source_date_epoch)? } else { None };
    Ok(pinned.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)))
}

/// The UTC date `secs` after 1970-01-01, `YYYY-MM-DD`.
pub fn build_date(secs: u64) -> String {
    let (y, m, d) = civil((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 to a civil date (proleptic Gregorian).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// A full Git revision: 40 hexadecimal digits.
pub fn is_full_revision(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `SOLIDCRAFT_GIT_REVISION_OVERRIDE` names the revision being built where the tree has no Git
/// metadata (the release sandbox). Anything but a full revision is ignored and Git decides, as the
/// Mastra runtime binding has always read it.
pub fn revision_override(value: Option<&str>) -> Option<&str> {
    value.filter(|value| is_full_revision(value))
}

/// `help::COMMIT`: the override's first 12 digits, as given; otherwise `git rev-parse --short
/// HEAD` (`unknown` without Git) and `+` when tracked files have changes.
pub fn commit_stamp(revision_override: Option<&str>, git_short: Option<&str>, dirty: bool) -> String {
    match revision_override {
        Some(revision) => revision.get(..12).unwrap_or(revision).to_string(),
        None => format!("{}{}", git_short.unwrap_or("unknown"), if dirty { "+" } else { "" }),
    }
}

/// The record's `account` field: `none` when no account value is set, else `sha256:` and the
/// lowercase hex SHA-256 of the bytes macOS's account record holds for these values,
/// `INTCAD_ACCOUNT_CONFIG_V1 NUL client NUL authkit NUL product NUL RS` (an unset value empty).
pub fn account_digest(values: [Option<&str>; 3]) -> String {
    use sha2::{Digest as _, Sha256};
    if values.iter().all(Option::is_none) {
        return "none".to_string();
    }
    let mut record = String::from("INTCAD_ACCOUNT_CONFIG_V1\0");
    for value in values {
        record.push_str(value.unwrap_or(""));
        record.push('\0');
    }
    record.push('\x1e');
    format!("sha256:{:x}", Sha256::digest(record.as_bytes()))
}
