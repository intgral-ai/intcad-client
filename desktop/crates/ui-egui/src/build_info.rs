//! The build-info record: one byte string in the shipped `intcad` binary that says which release
//! inputs this build was compiled with, so the release pipeline can check the file it publishes
//! rather than the build log. Help › About cannot show this: it shows the crate version whether
//! or not `SOLIDCRAFT_VERSION` reached the compiler.
//!
//! # Layout, version 1
//!
//! ASCII bytes, with no length prefix, padding or alignment requirement:
//!
//! ```text
//! INTCAD_BUILD_INFO_V1 NUL
//! release=<value> NUL
//! version=<value> NUL
//! commit=<value> NUL
//! date=<value> NUL
//! account=<value> NUL
//! RS
//! ```
//!
//! NUL is the byte 0x00 and RS (record separator) 0x1e. The five fields come once each, in this
//! order. A value never holds NUL or RS (one that would fails the build) and may be empty:
//!
//! - `release`: `1` exactly when [`RELEASE_BUILD`] holds, which `update::release_build()` returns:
//!   `SOLIDCRAFT_VERSION` was set and not empty when this crate compiled, and this crate compiled
//!   without debug assertions (the release profile). Otherwise `0`.
//! - `version`: `SOLIDCRAFT_VERSION` as this crate compiled it, verbatim; empty when unset. Not
//!   the crate version: empty means the variable never reached the compiler.
//! - `commit`: the source revision, 40 hex digits as given: `SOLIDCRAFT_GIT_REVISION_OVERRIDE`
//!   when it is 40 hex digits, else `git rev-parse HEAD`; empty with neither. It says nothing about
//!   uncommitted changes.
//! - `date`: the build date About shows (`help::BUILD_DATE`), `YYYY-MM-DD`: with
//!   `SOLIDCRAFT_RELEASE=1` and `SOURCE_DATE_EPOCH` set, the UTC date of `SOURCE_DATE_EPOCH`;
//!   otherwise of the build host's clock (any `SOURCE_DATE_EPOCH` is ignored).
//! - `account`: `none` when none of `INTCAD_WORKOS_PUBLIC_CLIENT_ID`,
//!   `INTCAD_AUTHKIT_VERIFICATION_ORIGIN` and `INTCAD_PRODUCT_HTTPS_ORIGIN` was set in the build
//!   environment. Otherwise `sha256:` and 64 lowercase hex digits: the SHA-256 of
//!   `INTCAD_ACCOUNT_CONFIG_V1 NUL <client id> NUL <AuthKit origin> NUL <product origin> NUL RS`
//!   (the bytes of macOS's account record, an unset value empty).
//!
//! A change to the fields is a new marker (`INTCAD_BUILD_INFO_V2`), never an edit of V1.
//!
//! # Reading it
//!
//! Find the 21 bytes `INTCAD_BUILD_INFO_V1` NUL in the file. Each architecture's executable holds
//! them once, so a single-architecture binary has one record and a universal (fat) Mach-O has one
//! per architecture slice; read and check each slice's record. The record ends at the first RS after them, and the byte before that RS is NUL. Drop that NUL
//! and split what lies between the marker and it on NUL: five pieces, each a key and a value split
//! at the first `=`, keys in the order above.
//!
//! # Where it lives
//!
//! [`RECORD`] is defined here so `release` is the same constant `update::release_build()` returns.
//! Of the shipped programs only the desktop app (`intcad`) links this crate; `intcad-cli` reads no
//! `SOLIDCRAFT_VERSION` and carries no record. The app's `main` passes the record through
//! `std::hint::black_box`, so linker section GC and LTO keep its bytes whole, and stripping removes
//! symbols, not data. `build.rs` (with `build_stamps.rs`) supplies `commit`, `date` and `account`.

/// `SOLIDCRAFT_VERSION` as this crate was compiled: the release workflow sets it.
pub const SOLIDCRAFT_VERSION: Option<&str> = option_env!("SOLIDCRAFT_VERSION");

/// The release rule: a non-empty `SOLIDCRAFT_VERSION` in a build without debug assertions.
pub const fn release_rule(version: Option<&str>, debug_assertions: bool) -> bool {
    match version {
        Some(version) => !version.is_empty() && !debug_assertions,
        None => false,
    }
}

/// This is a release build: `update::release_build()` and the record's `release` field.
pub const RELEASE_BUILD: bool = release_rule(SOLIDCRAFT_VERSION, cfg!(debug_assertions));

/// The record's values (`release` as a flag).
pub struct Fields<'a> {
    pub release: bool,
    pub version: &'a str,
    pub commit: &'a str,
    pub date: &'a str,
    pub account: &'a str,
}

/// The record's keys, in order.
pub const KEYS: [&str; 5] = ["release", "version", "commit", "date", "account"];
// Only `encode` reads the marker, at compile time, so its bytes are in no other constant.
const MARKER: &str = "INTCAD_BUILD_INFO_V1";
const FIXED_LEN: usize = MARKER.len() + 2; // the marker, its NUL and the closing RS

const fn values<'a>(fields: &Fields<'a>) -> [&'a str; 5] {
    [if fields.release { "1" } else { "0" }, fields.version, fields.commit, fields.date, fields.account]
}

/// The length of `fields`' record: `encode`'s `N`.
pub const fn encoded_len(fields: &Fields) -> usize {
    let values = values(fields);
    let mut len = FIXED_LEN;
    let mut i = 0;
    while i < KEYS.len() {
        len += KEYS[i].len() + 1 + values[i].len() + 1;
        i += 1;
    }
    len
}

/// The record of `fields`, laid out as the module documentation says. `N` must be
/// `encoded_len(fields)`, and no value may hold NUL or RS: either mistake fails compilation of a
/// constant and panics at run time.
pub const fn encode<const N: usize>(fields: &Fields) -> [u8; N] {
    let values = values(fields);
    let mut out = [0; N];
    let mut at = copy(&mut out, 0, MARKER.as_bytes());
    at = copy(&mut out, at, b"\0");
    let mut i = 0;
    while i < KEYS.len() {
        let value = values[i].as_bytes();
        let mut j = 0;
        while j < value.len() {
            assert!(value[j] != 0 && value[j] != 0x1e, "a build-info value holds NUL or RS");
            j += 1;
        }
        at = copy(&mut out, at, KEYS[i].as_bytes());
        at = copy(&mut out, at, b"=");
        at = copy(&mut out, at, value);
        at = copy(&mut out, at, b"\0");
        i += 1;
    }
    at = copy(&mut out, at, b"\x1e");
    assert!(at == N, "the build-info length is not encoded_len");
    out
}

const fn copy<const N: usize>(out: &mut [u8; N], mut at: usize, bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() {
        out[at] = bytes[i];
        at += 1;
        i += 1;
    }
    at
}

const THIS_BUILD: Fields<'static> = Fields {
    release: RELEASE_BUILD,
    version: match SOLIDCRAFT_VERSION {
        Some(version) => version,
        None => "",
    },
    commit: env!("SOLIDCRAFT_SOURCE_REVISION"),
    date: crate::help::BUILD_DATE,
    account: env!("SOLIDCRAFT_ACCOUNT_DIGEST"),
};

/// This build's record. Only the desktop app's `main` must reference it (see the module docs).
pub static RECORD: [u8; encoded_len(&THIS_BUILD)] = encode(&THIS_BUILD);
