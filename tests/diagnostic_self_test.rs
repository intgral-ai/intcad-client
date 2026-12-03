//! End-to-end tests of the real diagnostic binary.
//!
//! The behavioural save/reopen assertions live in the binary itself
//! (`src/save_reopen.rs`), so these tests prove that the executable shipped in the
//! package actually runs them: it must print the exact success record, and it must
//! fail without that record when its scratch destination is unusable.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_intcad-client-diagnostic");
const SUCCESS_RECORD: &str = "PASS design_save_formats_reopen_and_preserve_atomic_backups";
const SCRATCH_DIR_ENV: &str = "INTCAD_CLIENT_DIAGNOSTIC_SCRATCH_DIR";

fn unique_path(name: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock after 1970").as_nanos();
    std::env::temp_dir().join(format!("intcad-client-diag-test-{}-{nanos}-{name}", std::process::id()))
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("diagnostic stdout is UTF-8")
}

#[test]
fn default_smoke_mode_is_unchanged_and_does_not_claim_the_self_test() {
    let output = Command::new(BIN).env_remove(SCRATCH_DIR_ENV).output().expect("run diagnostic binary");
    assert!(output.status.success(), "default smoke failed: {}", String::from_utf8_lossy(&output.stderr));
    let text = stdout(&output);
    assert!(text.starts_with("client diagnostic ok: features="), "smoke output changed: {text:?}");
    assert!(text.contains("bytes="), "smoke output lost its byte count: {text:?}");
    assert!(!text.contains(SUCCESS_RECORD), "default smoke claimed the self-test: {text:?}");
}

#[test]
fn explicit_save_reopen_self_test_prints_exact_success_record() {
    let output = Command::new(BIN).arg("--self-test-save-reopen").env_remove(SCRATCH_DIR_ENV).output().expect("run diagnostic binary");
    assert!(output.status.success(), "self-test failed: {}", String::from_utf8_lossy(&output.stderr));
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines, [SUCCESS_RECORD], "the binary must print the exact self-test record and nothing else: {text:?}");
    assert!(!text.contains("features=1"), "the default smoke line is not a self-test result: {text:?}");
}

#[test]
fn unusable_scratch_destination_fails_without_success_record() {
    // A regular file cannot be the scratch directory, so the self-test must fail
    // rather than silently pass (or fall back to a shared location).
    let unusable = unique_path("unusable-scratch");
    fs::write(&unusable, b"not a directory").expect("write blocker file");
    let output = Command::new(BIN).arg("--self-test-save-reopen").env(SCRATCH_DIR_ENV, &unusable).output().expect("run diagnostic binary");
    let text = stdout(&output);
    let result = fs::remove_file(&unusable);
    assert!(result.is_ok(), "clean up blocker file: {result:?}");
    assert!(!output.status.success(), "an unusable scratch destination must fail; stdout: {text:?}");
    assert!(!text.contains(SUCCESS_RECORD), "a failed self-test must not print the success record; stdout: {text:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains(SUCCESS_RECORD), "a failed self-test must not print the success record; stderr: {stderr:?}");
}
