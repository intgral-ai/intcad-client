//! The Windows installer update (`src/update/install.rs`): the PowerShell that waits for `msiexec`
//! leaves its exit code in a report, and the next start reads it, so a failed installer is told
//! to the user instead of looking like an update. An integration test so it runs where the
//! library's own test modules cannot build (see `tests/build_info.rs`).
#![cfg(not(target_arch = "wasm32"))]

use solidcraft_ui_egui::update::install::{self, Error, InstallerExit};
use std::path::{Path, PathBuf};

/// The copy that tried to update to 0.1.5 and is still running.
const RUNNING: &str = "0.1.4";

/// A folder of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("intcad-update-installer-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What PowerShell's tokenizer counts as a single quote: ASCII `'` and U+2018–U+201B.
fn single_quote(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}'..='\u{201b}')
}

/// The PowerShell single-quoted literal that starts at `from` in `script`, unquoted as
/// PowerShell reads it: any single quote ends it unless another single quote follows, which
/// stands for the second one.
fn literal_at(script: &str, from: usize) -> (String, usize) {
    let rest = script.get(from..).unwrap();
    assert!(rest.starts_with('\''), "expected a quoted literal at {from}: {rest}");
    let mut value = String::new();
    let mut chars = rest.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if single_quote(c) {
            if let Some(&(_, next)) = chars.peek().filter(|(_, next)| single_quote(*next)) {
                chars.next();
                value.push(next);
                continue;
            }
            return (value, from + i + c.len_utf8());
        }
        value.push(c);
    }
    panic!("unterminated literal in {rest}");
}

/// The literal that follows `marker` in `script`.
fn literal_after(script: &str, marker: &str) -> String {
    let at = script.find(marker).unwrap_or_else(|| panic!("{marker:?} is not in {script}"));
    literal_at(script, at + marker.len()).0
}

/// A fake runner: does what the waiting PowerShell does once `msiexec` ends with `code`, reading
/// the file, report text and program from the script itself. Returns the program it starts next.
fn run_script(script: &str, code: i64) -> Option<PathBuf> {
    let report = literal_after(script, "Set-Content -LiteralPath ");
    let head = literal_after(script, "-Value (");
    let tail = {
        let at = script.find("-Value (").unwrap() + "-Value (".len();
        let (_, end) = literal_at(script, at);
        let rest = script.get(end..).unwrap();
        let rest = rest.strip_prefix(" + $c + ").expect("the code follows the head");
        literal_at(rest, 0).0
    };
    std::fs::write(&report, format!("{head}{code}{tail}\r\n")).unwrap();
    let guard = "if ($c -ne 1641) { Start-Process -FilePath ";
    assert!(script.contains(guard), "the program is started unless Windows is restarting: {script}");
    (code != 1641).then(|| PathBuf::from(literal_after(script, guard)))
}

#[test]
fn windows_installer_codes_follow_microsofts_list() {
    // https://learn.microsoft.com/en-us/windows/win32/msi/error-codes: ERROR_SUCCESS,
    // ERROR_SUCCESS_REBOOT_REQUIRED (3010) and ERROR_SUCCESS_REBOOT_INITIATED (1641) succeed.
    assert_eq!(install::installer_exit(0), InstallerExit::Installed);
    assert_eq!(install::installer_exit(3010), InstallerExit::Installed);
    assert_eq!(install::installer_exit(1641), InstallerExit::Restarting);
    // Everything else failed and was rolled back: a launch condition (1603), user exit (1602),
    // another install running (1618), policy (1625), and the script's own "not started" (-1).
    for code in [1, 1602, 1603, 1618, 1625, 1638, -1] {
        assert_eq!(install::installer_exit(code), InstallerExit::Failed, "{code}");
    }
}

#[test]
fn the_waiting_script_keeps_the_installers_exit_code_for_the_next_start() {
    let dir = scratch("script");
    let report = dir.join("a 'quoted' report.json");
    let package = r"C:\Users\Ann O'Neil\AppData\Local\Temp\solidcraft-update-1-0\intcad-0.1.5-windows-x86_64.msi";
    let exe = PathBuf::from(r"C:\Program Files\Intcad\intcad.exe");
    let args = vec!["/i".to_string(), package.to_string(), "/passive".to_string()];
    let (program, argv) = install::relaunch_after(Path::new("msiexec"), &args, &exe, "0.1.5", &report);
    assert_eq!(program, PathBuf::from("powershell"));
    assert_eq!(argv.get(..5).unwrap(), ["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command"]);
    let script = argv.last().unwrap();
    // msiexec splits its own command line: the package path with a space keeps its double quotes,
    // inside PowerShell single quotes with `'` doubled. The installer is waited for and its
    // process returned, so its exit code can be read.
    assert!(
        script.contains(
            r#"Start-Process -FilePath 'msiexec' -ArgumentList '/i','"C:\Users\Ann O''Neil\AppData\Local\Temp\solidcraft-update-1-0\intcad-0.1.5-windows-x86_64.msi"','/passive' -Wait -PassThru"#
        ),
        "{script}"
    );

    // A failed installer: the report names it and the old program comes back to say so.
    assert_eq!(run_script(script, 1603), Some(exe.clone()));
    let failure = install::take_installer_report(&report, RUNNING).expect("a failed installer is reported");
    assert!(matches!(&failure, Error::Installer { version, code: 1603 } if version == "0.1.5"), "{failure:?}");
    assert!(!report.exists(), "the report is read once");
    assert_eq!(install::take_installer_report(&report, RUNNING).map(|e| e.to_string()), None, "and not again");

    // Success, with or without a restart still to come: the new version starts and nothing is said.
    for code in [0, 3010] {
        assert_eq!(run_script(script, code), Some(exe.clone()), "{code}");
        assert_eq!(install::take_installer_report(&report, RUNNING).map(|e| e.to_string()), None, "{code}");
        assert!(!report.exists());
    }
    // Windows is restarting itself: nothing is started now, and the next start says nothing.
    assert_eq!(run_script(script, 1641), None);
    assert_eq!(install::take_installer_report(&report, RUNNING).map(|e| e.to_string()), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_installer_is_told_in_words_with_its_code() {
    let dir = scratch("words");
    let report = dir.join("report.json");
    for (code, words) in [
        (1603, "a fatal error occurred during installation"),
        (1602, "the installation was cancelled"),
        (1618, "another installation was already in progress"),
        (1638, "Windows Installer reported an error; exit code 1638"),
    ] {
        std::fs::write(&report, format!("{{\"version\":\"0.1.5\",\"code\":{code}}}\r\n")).unwrap();
        let text = install::take_installer_report(&report, RUNNING).unwrap().to_string();
        assert!(text.starts_with("the Intcad 0.1.5 installer stopped (") && text.contains(words), "{code}: {text}");
        assert!(text.ends_with(&format!("exit code {code})")), "{code}: {text}");
    }
    // msiexec could not be started at all: the script's own code, not a Windows Installer one.
    std::fs::write(&report, format!("{{\"version\":\"0.1.5\",\"code\":{}}}", install::INSTALLER_NOT_STARTED)).unwrap();
    assert_eq!(install::take_installer_report(&report, RUNNING).unwrap().to_string(), "the Intcad 0.1.5 installer could not be started");
    // Windows PowerShell may write a byte order mark; the report still reads.
    std::fs::write(&report, "\u{feff}{\"version\":\"0.1.5\",\"code\":1603}\r\n").unwrap();
    assert!(matches!(install::take_installer_report(&report, RUNNING), Some(Error::Installer { code: 1603, .. })));
    // A report that cannot be read is dropped rather than reported as something it does not say.
    std::fs::write(&report, "{\"version\":\"0.1.5\",\"code\":}\r\n").unwrap();
    assert_eq!(install::take_installer_report(&report, RUNNING).map(|e| e.to_string()), None);
    assert!(!report.exists());
    // No report at all: nothing to say.
    assert_eq!(install::take_installer_report(&report, RUNNING).map(|e| e.to_string()), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_report_for_a_version_this_copy_already_has_is_dropped() {
    let dir = scratch("stale");
    let report = dir.join("report.json");
    let write = |body: &str| std::fs::write(&report, body).unwrap();
    let failed = "{\"version\":\"0.1.5\",\"code\":1603}\r\n";
    // The copy the failed installer left in place is still older than 0.1.5: it says why.
    write(failed);
    assert!(matches!(install::take_installer_report(&report, RUNNING), Some(Error::Installer { code: 1603, .. })));
    // 0.1.5 was installed by hand with the full MSI since: the failure is over, and stale.
    write(failed);
    assert_eq!(install::take_installer_report(&report, "0.1.5").map(|e| e.to_string()), None);
    assert!(!report.exists(), "a stale report is deleted");
    // Another copy, already beyond it: a portable 0.1.6, or a nightly built after 0.1.5.
    for running in ["0.1.6", "0.1.5-nightly.20261215.1.1"] {
        write(failed);
        assert_eq!(install::take_installer_report(&report, running).map(|e| e.to_string()), None, "{running}");
        assert!(!report.exists(), "{running}");
    }
    // A report that names no version can't be matched to this copy.
    write("{\"code\":1603}");
    assert_eq!(install::take_installer_report(&report, RUNNING).map(|e| e.to_string()), None);
    assert!(!report.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_powershell_single_quote_is_doubled() {
    // PowerShell ends a single-quoted string at U+2018–U+201B as well as at `'`, so a path with
    // `’` (a typographic apostrophe in a user name) must double it like `'`.
    let dir = scratch("typographic");
    let report = dir.join("Ann O’Neil ‘report’ ‚x‛.json");
    let package = r"C:\Users\Ann O’Neil\AppData\Local\Temp\solidcraft-update-1-0\intcad-0.1.5-windows-x86_64.msi";
    let exe = PathBuf::from(r"C:\Users\Ann O’Neil\Intcad\intcad.exe");
    let args = vec!["/i".to_string(), package.to_string(), "/passive".to_string()];
    let (_, argv) = install::relaunch_after(Path::new("msiexec"), &args, &exe, "0.1.5", &report);
    let script = argv.last().unwrap();
    assert!(
        script.contains(r#"-ArgumentList '/i','"C:\Users\Ann O’’Neil\AppData\Local\Temp\solidcraft-update-1-0\intcad-0.1.5-windows-x86_64.msi"','/passive'"#),
        "{script}"
    );
    assert_eq!(run_script(script, 1603), Some(exe));
    assert!(matches!(install::take_installer_report(&report, RUNNING), Some(Error::Installer { code: 1603, .. })));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_report_lives_in_the_users_temporary_folder() {
    assert_eq!(install::installer_report_path(), std::env::temp_dir().join(install::INSTALLER_REPORT));
}
