//! Paths handed to Git and shown by the page.
//!
//! Windows canonical paths carry a verbatim `\\?\` prefix. Git for Windows cannot create a lock
//! file below a `GIT_INDEX_FILE` that keeps that prefix (it fails with `Invalid argument`), so
//! every project and repository path is reduced to the ordinary spelling before it reaches Git,
//! a child process, or the page. A form that only the verbatim API can name (a volume GUID, a
//! device namespace, a name ending in a dot or space, a reserved device name) is refused instead
//! of being handed on in a spelling that would name something else.

#[cfg(any(windows, test))]
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};

/// A project path that cannot be written without the Windows verbatim prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsupportedFolderPath {
    path: String,
    reason: &'static str,
}

#[cfg(any(windows, test))]
impl UnsupportedFolderPath {
    fn new(path: &str, reason: &'static str) -> Self {
        Self { path: path.to_string(), reason }
    }
}

impl fmt::Display for UnsupportedFolderPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unsupported folder path `{}`: {}", self.path, self.reason)
    }
}

impl std::error::Error for UnsupportedFolderPath {}

/// The ordinary spelling of `path`: `\\?\C:\…` becomes `C:\…` and `\\?\UNC\server\share\…`
/// becomes `\\server\share\…`. Other paths are unchanged. On non-Windows releases this is a
/// no-op; tests exercise the Windows rule on every platform.
pub fn plain_path(path: &Path) -> Result<PathBuf, UnsupportedFolderPath> {
    #[cfg(windows)]
    {
        plain_path_os(path.as_os_str())
    }
    #[cfg(all(not(windows), test))]
    {
        // A Windows spelling is exercised by the tests from ordinary UTF-8 strings. Bytes that
        // are not Unicode stay untouched, exactly like the non-Windows release no-op.
        match path.to_str() {
            Some(text) => Ok(PathBuf::from(plain_path_text(text)?)),
            None => Ok(path.to_path_buf()),
        }
    }
    #[cfg(all(not(windows), not(test)))]
    {
        Ok(path.to_path_buf())
    }
}

/// The Windows rule over `OsStr`, refusing a path that is not Unicode instead of replacing the
/// bad bytes (which `to_string_lossy` would turn into U+FFFD and name a different path).
#[cfg(any(windows, test))]
pub(crate) fn plain_path_os(path: &OsStr) -> Result<PathBuf, UnsupportedFolderPath> {
    let Some(text) = path.to_str() else {
        return Err(UnsupportedFolderPath::new(
            &path.to_string_lossy(),
            "the path is not valid Unicode and cannot be named without the Windows verbatim prefix",
        ));
    };
    Ok(PathBuf::from(plain_path_text(text)?))
}

/// Like [`plain_path`], for callers that can only show the path and have nothing better to do
/// with a refusal. A path that cannot be made plain is returned unchanged.
pub fn plain_path_or_self(path: &Path) -> PathBuf {
    plain_path(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A `git` command whose working directory is the ordinary spelling. Every production Git spawn
/// that needs a working directory starts here. This helper reduces only `directory`; each
/// argument that is itself a path is reduced by the caller where it is built. The version probe
/// has no working directory and starts Git directly.
///
/// The command also disables hook execution centrally. The neutral hook path is the worktree's
/// `HEAD` file: Git appends `/<hook-name>` to it, and no path beneath a regular file can resolve
/// to a hook. That is the same file-based rule `Git::no_hooks_option` uses, and it works for a
/// linked worktree (where `.git` is a file) and for a folder `git init` is about to create.
pub(crate) fn git_command_in(directory: &Path) -> Result<std::process::Command, UnsupportedFolderPath> {
    let directory = plain_path(directory)?;
    let mut command = git_program();
    command.current_dir(&directory);
    let mut no_hooks = std::ffi::OsString::from("core.hooksPath=");
    no_hooks.push(directory.join(".git").join("HEAD"));
    command.arg("-c").arg(no_hooks);
    Ok(command)
}

/// `CREATE_NO_WINDOW`: a console child of the GUI app gets a hidden console instead of a new one.
#[cfg(any(windows, test))]
pub(crate) const GIT_CREATION_FLAGS: u32 = 0x0800_0000;

/// Every Git process the app starts. On Windows `git` resolves to Git for Windows' `cmd\git.exe`
/// launcher. Started from the GUI app without `CREATE_NO_WINDOW`, the launcher gets a console of its
/// own and is killed with `0xC000013A` (STATUS_CONTROL_C_EXIT) while that console closes, after the
/// real Git has already exited 0; the app then saw a failure (#99, Windows 11, Git 2.56.1).
/// A hidden console has no window to close. Children that set their own flags (the bounded history
/// process) must include `GIT_CREATION_FLAGS`, because `creation_flags` replaces earlier flags.
///
/// `core.fsmonitor=false` is app-wide: a monitor configured by the person is trusted, but the
/// window's own Git commands must never run it. `-c` options precede the subcommand appended by
/// each caller.
///
/// The line-ending overrides are app-wide too. The app compares and hashes work-tree bytes with
/// Git blobs, and installs its own checkout with two-tree `read-tree`, so a system or global
/// `core.autocrlf` (Git for Windows ships `true`) or `core.eol` must never rewrite those bytes.
/// `core.safecrlf=false` keeps the override from turning a harmless mixed-ending file into a
/// refusal inside commands whose output the app never publishes. A repository's own
/// `.gitattributes`/`.git/info/attributes` outrank these overrides; the delivery and recovery
/// paths check the converted blob with `cat-file --filters` and refuse before writing.
pub(crate) fn git_program() -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(GIT_CREATION_FLAGS);
    }
    command.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.autocrlf=false",
        "-c",
        "core.eol=lf",
        "-c",
        "core.safecrlf=false",
    ]);
    command
}

/// The Windows rule over text, so it is testable on every platform.
#[cfg(any(windows, test))]
pub(crate) fn plain_path_text(text: &str) -> Result<String, UnsupportedFolderPath> {
    // A forward-slash verbatim prefix is the same spelling as `\\?\`; normalize it before the
    // drive/UNC rule. The forward-slash device namespace `//./` stays refused like `\\.\`.
    let normalized;
    let text = if let Some(rest) = text.strip_prefix("//?/") {
        normalized = format!(r"\\?\{rest}");
        normalized.as_str()
    } else {
        text
    };
    if text.starts_with(r"\\.\") || text.starts_with("//./") {
        return Err(UnsupportedFolderPath::new(
            text,
            "the Windows device namespace (`\\.\\`) cannot be passed to Git",
        ));
    }
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return Ok(text.to_string());
    };
    if rest
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("UNC"))
        && rest.as_bytes().get(3).is_some_and(|byte| matches!(byte, b'\\' | b'/'))
    {
        let share = &rest[4..];
        let (server, after) = match share.find(['\\', '/']) {
            Some(at) => (&share[..at], &share[at + 1..]),
            None => (share, ""),
        };
        let name = after.split(['\\', '/']).next().unwrap_or_default();
        if server.is_empty() || name.is_empty() {
            return Err(UnsupportedFolderPath::new(
                text,
                "a UNC share needs a server and a share name",
            ));
        }
        plain_unc_server(text, server)?;
        plain_components(text, after)?;
        // The ordinary UNC spelling uses one kind of separator.
        return Ok(format!(r"\\{}", share.replace('/', "\\")));
    }
    let bytes = rest.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
    {
        plain_components(text, &rest[3..])?;
        return Ok(rest.to_string());
    }
    Err(UnsupportedFolderPath::new(
        text,
        "only a drive or UNC path can be passed on without the Windows verbatim prefix",
    ))
}

/// Why a folder or file name cannot be used on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    Dot,
    TrailingDotOrSpace,
    Colon,
    Reserved,
}

impl NameProblem {
    /// A refusal that says why, for a person choosing a folder or design name.
    pub fn refusal(self, name: &str) -> String {
        match self {
            Self::Empty => "Windows cannot use an empty file or folder name".into(),
            Self::Dot => format!("Windows cannot use `{name}` as a file or folder name: `.` and `..` are not names"),
            Self::TrailingDotOrSpace => format!("Windows cannot use `{name}` as a file or folder name: a name cannot end with a dot or space"),
            Self::Colon => format!("Windows cannot use `{name}` as a file or folder name: a name cannot contain a colon"),
            Self::Reserved => format!("Windows cannot use `{name}` as a file or folder name"),
        }
    }

    #[cfg(any(windows, test))]
    fn reason(self) -> &'static str {
        match self {
            Self::Empty => "a folder or file name is empty",
            Self::Dot => "a folder or file name is `.` or `..`",
            Self::TrailingDotOrSpace => "a folder or file name ends with a dot or space",
            Self::Colon => "a folder or file name contains a colon",
            Self::Reserved => "a folder or file name is a reserved Windows device name",
        }
    }
}

/// Refuse a single folder or file name an ordinary Win32 spelling would interpret differently: a
/// trailing dot or space is stripped, `.` and `..` are resolved, a colon starts an alternate
/// stream, and a reserved device name opens a device. This is the pure rule shared by Windows
/// folder checks, committed design file names and the verbatim path conversion.
pub fn component_problem(component: &str) -> Option<NameProblem> {
    if component.is_empty() {
        return Some(NameProblem::Empty);
    }
    if component == "." || component == ".." {
        return Some(NameProblem::Dot);
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return Some(NameProblem::TrailingDotOrSpace);
    }
    if component.contains(':') {
        return Some(NameProblem::Colon);
    }
    let stem = component.split('.').next().unwrap_or(component).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (upper.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.as_bytes()[3].is_ascii_digit()
        && upper.as_bytes()[3] != b'0');
    reserved.then_some(NameProblem::Reserved)
}

/// Refuse components an ordinary Win32 spelling would interpret differently. The drive or share
/// itself is checked by the caller.
#[cfg(any(windows, test))]
fn plain_components(original: &str, relative: &str) -> Result<(), UnsupportedFolderPath> {
    for component in relative.split(['\\', '/']) {
        if component.is_empty() {
            continue;
        }
        if let Some(problem) = component_problem(component) {
            return Err(UnsupportedFolderPath::new(original, problem.reason()));
        }
    }
    Ok(())
}

/// A UNC server is either a DNS/NetBIOS name (the ordinary component rule) or an IPv6 literal in
/// brackets, whose colons are part of the address rather than an alternate stream.
#[cfg(any(windows, test))]
fn plain_unc_server(original: &str, server: &str) -> Result<(), UnsupportedFolderPath> {
    if let Some(inside) = server.strip_prefix('[') {
        let Some(address) = inside.strip_suffix(']') else {
            return Err(UnsupportedFolderPath::new(
                original,
                "an IPv6-literal UNC server name must be enclosed in `[...]`",
            ));
        };
        if address.is_empty() || address.contains(['\\', '/', '[', ']']) {
            return Err(UnsupportedFolderPath::new(
                original,
                "an IPv6-literal UNC server name is not a bracketed address",
            ));
        }
        return Ok(());
    }
    if let Some(problem) = component_problem(server) {
        return Err(UnsupportedFolderPath::new(original, problem.reason()));
    }
    Ok(())
}

/// `candidate` relative to `root`, using the same plain and case-insensitive Windows rule as the
/// other Work Items path comparisons. `None` when it is not below the root.
pub fn relative_within(candidate: &Path, root: &Path) -> Option<PathBuf> {
    // Resolve a relative spelling below the root, then both through symlinks. A missing file
    // keeps its unresolved suffix, so a design that the delivery removes is still compared.
    let candidate = if candidate.is_absolute() { candidate.to_path_buf() } else { root.join(candidate) };
    let candidate = canonical_with_missing(&candidate)?;
    let root = canonical_with_missing(root)?;
    #[cfg(windows)]
    {
        windows_relative_text(&candidate.to_string_lossy(), &root.to_string_lossy()).map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        candidate.strip_prefix(&root).ok().map(Path::to_path_buf)
    }
}

/// The ordinary spelling of `path` with every existing ancestor resolved through symlinks.
/// Components below the deepest existing ancestor stay as written.
pub fn canonical_with_missing(path: &Path) -> Option<PathBuf> {
    let mut suffix = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        match std::fs::canonicalize(&current) {
            Ok(real) => {
                let mut out = plain_path(&real).ok()?;
                for part in suffix.iter().rev() {
                    out.push(part);
                }
                return Some(out);
            }
            Err(_) => {
                let name = current.file_name()?.to_os_string();
                suffix.push(name);
                if !current.pop() {
                    return None;
                }
            }
        }
    }
}

/// A path below `root` with `/` between names, compared with the Windows case-insensitive rule.
/// `None` when the candidate is not below the root. Pure, so the Windows rule is testable on
/// every platform.
#[cfg(any(windows, test))]
pub(crate) fn windows_relative_text(candidate: &str, root: &str) -> Option<String> {
    let candidate = plain_path_text(candidate).ok()?;
    let root = plain_path_text(root).ok()?;
    let split = |text: &str| text.split(['\\', '/']).filter(|part| !part.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let candidate = split(&candidate);
    let root = split(&root);
    if root.is_empty() || candidate.len() <= root.len() {
        return None;
    }
    if !root.iter().zip(&candidate).all(|(left, right)| left.to_lowercase() == right.to_lowercase()) {
        return None;
    }
    Some(candidate[root.len()..].join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Result<String, UnsupportedFolderPath> {
        plain_path_text(text)
    }

    #[test]
    fn a_drive_path_loses_only_the_verbatim_prefix() {
        assert_eq!(plain(r"\\?\C:\Users\intcad\wi99\Bracket").unwrap(), r"C:\Users\intcad\wi99\Bracket");
        assert_eq!(plain(r"\\?\C:\").unwrap(), r"C:\");
        assert_eq!(plain(r"\\?\D:\a b\c d.sc").unwrap(), r"D:\a b\c d.sc");
    }

    #[test]
    fn a_unc_path_becomes_an_ordinary_share_path() {
        assert_eq!(plain(r"\\?\UNC\server\share\folder\file.sc").unwrap(), r"\\server\share\folder\file.sc");
        assert_eq!(plain(r"\\?\UNC\server\share").unwrap(), r"\\server\share");
        assert_eq!(plain(r"\\?\unc\server\share\file.sc").unwrap(), r"\\server\share\file.sc");
    }

    #[test]
    fn an_ipv6_literal_unc_server_keeps_its_colons() {
        assert_eq!(plain(r"\\?\UNC\[fe80::1]\share\folder\file.sc").unwrap(), r"\\[fe80::1]\share\folder\file.sc");
        assert_eq!(plain(r"\\?\UNC\[fe80::1]\share").unwrap(), r"\\[fe80::1]\share");
        assert!(plain(r"\\?\UNC\[fe80::1\share").is_err(), "the bracket must close");
        assert!(plain(r"\\?\UNC\bad:name\share").is_err(), "a DNS server has no colon");
        assert!(plain(r"\\?\UNC\server\bad:share").is_err(), "a share has no colon");
    }

    #[test]
    fn forward_slash_verbatim_and_device_spellings_follow_the_backslash_rules() {
        assert!(plain(r"//./C:/Repo").is_err(), "a forward-slash device namespace is refused");
        assert_eq!(plain(r"//?/C:/Repo").unwrap(), r"C:/Repo");
        assert_eq!(plain(r"\\?\UNC/server/share").unwrap(), r"\\server\share");
        assert_eq!(plain(r"\\?\UNC\server/share").unwrap(), r"\\server\share");
        assert_eq!(plain(r"//?/UNC/server/share").unwrap(), r"\\server\share");
    }

    #[cfg(unix)]
    #[test]
    fn relative_within_resolves_symlinks_and_relative_spellings() {
        let root = std::env::temp_dir().join(format!(
            "intcad-path-within-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::fs::write(root.join("real").join("Box.sc"), b"x").unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        assert!(
            relative_within(&root.join("link").join("Box.sc"), &root).is_some(),
            "a symlinked spelling stays inside the root"
        );
        std::os::unix::fs::symlink(root.join("real"), root.join("root-link")).unwrap();
        assert_eq!(
            relative_within(&root.join("real").join("Box.sc"), &root.join("root-link")),
            Some(PathBuf::from("Box.sc")),
            "a symlinked root and a real candidate are the same checkout"
        );
        assert_eq!(
            relative_within(Path::new("Box.sc"), &root),
            Some(PathBuf::from("Box.sc")),
            "a relative spelling is taken below the root"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ordinary_and_non_windows_paths_are_unchanged() {
        assert_eq!(plain(r"C:\Users\intcad\Bracket").unwrap(), r"C:\Users\intcad\Bracket");
        assert_eq!(plain(r"\\server\share\folder").unwrap(), r"\\server\share\folder");
        assert_eq!(plain("/tmp/intcad/project").unwrap(), "/tmp/intcad/project");
        assert_eq!(plain(r"relative\folder").unwrap(), r"relative\folder");
    }

    #[test]
    fn a_volume_or_device_namespace_path_is_refused_instead_of_passed_on() {
        for path in [
            r"\\?\Volume{4c1b02c1-0000-0000-0000-100000000000}\project",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\project",
            r"\\?\pipe\name",
            r"\\.\C:\Repo",
            r"\\.\pipe\name",
        ] {
            let error = plain(path).unwrap_err();
            assert!(error.to_string().starts_with("unsupported folder path"), "{error}");
        }
    }

    #[test]
    fn a_name_that_needs_verbatim_is_refused() {
        for path in [
            r"\\?\C:\Repo\trailing.",
            r"\\?\C:\Repo\trailing ",
            r"\\?\C:\Repo\CON",
            r"\\?\C:\Repo\com1.txt",
            r"\\?\C:\Repo\..\outside",
            r"\\?\C:\Repo\name:stream",
        ] {
            assert!(plain(path).is_err(), "{path} must not be handed to Git");
        }
    }

    #[test]
    fn a_drive_path_with_a_dot_in_the_middle_is_kept() {
        assert_eq!(plain(r"\\?\C:\Repo.v1\Bracket.sc").unwrap(), r"C:\Repo.v1\Bracket.sc");
    }

    #[cfg(unix)]
    #[test]
    fn a_non_unicode_path_is_untouched_on_linux_and_refused_by_the_windows_rule() {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(OsStr::from_bytes(b"/tmp/intcad-\xff/Bracket.sc"));
        assert_eq!(plain_path(path).unwrap().as_os_str(), path.as_os_str(), "the non-Windows release is a no-op");
        let lossy = path.to_string_lossy();
        assert!(lossy.contains('\u{fffd}'), "lossy conversion would replace the bad byte: {lossy}");
        let error = plain_path_os(path.as_os_str()).unwrap_err();
        assert!(error.to_string().contains("not valid Unicode"), "{error}");
        // A real U+FFFD character is Unicode and stays part of the name; only bad bytes are refused.
        assert_eq!(plain(r"\\?\C:\Repo\real-�.sc").unwrap(), r"C:\Repo\real-�.sc");
    }

    #[test]
    fn component_problems_are_shared_by_paths_and_new_folder_names() {
        for name in ["trailing.", "trailing ", "CON", "com1.txt", "name:stream", ".", ".."] {
            assert!(component_problem(name).is_some(), "{name}");
        }
        assert!(component_problem("Bracket").is_none());
        assert!(component_problem("Repo.v1").is_none());
    }

    #[test]
    fn windows_relative_uses_case_insensitive_components() {
        assert_eq!(windows_relative_text(r"C:\Repo\A.sc", r"c:\repo").as_deref(), Some("A.sc"));
        assert_eq!(windows_relative_text(r"\\?\C:\Repo\Nested\A.sc", r"C:\Repo").as_deref(), Some("Nested/A.sc"));
        assert_eq!(windows_relative_text(r"\\server\share\A.sc", r"\\SERVER\Share").as_deref(), Some("A.sc"));
        assert_eq!(windows_relative_text(r"C:\Repository\A.sc", r"C:\Repo"), None);
        assert_eq!(windows_relative_text(r"D:\Repo\A.sc", r"C:\Repo"), None);
        assert_eq!(windows_relative_text(r"C:\Repo", r"C:\Repo"), None);
    }

    #[test]
    fn git_starts_with_a_hidden_console_on_windows() {
        // windows-sys `CREATE_NO_WINDOW`; the history crate passes the same flag with CREATE_SUSPENDED.
        assert_eq!(GIT_CREATION_FLAGS, 0x0800_0000);
        // Every Git command still starts plain `git` in the plain working directory, with the
        // app-wide monitor and hook overrides in front of the subcommand.
        let command = git_command_in(Path::new("/tmp")).unwrap();
        assert_eq!(command.get_program(), "git");
        assert_eq!(command.get_current_dir(), Some(Path::new("/tmp")));
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["-c", "core.fsmonitor=false"]),
            "{args:?}"
        );
        let expected = Path::new("/tmp").join(".git").join("HEAD");
        let expected = format!("core.hooksPath={}", expected.display());
        assert!(args.iter().any(|arg| arg == &expected), "{args:?}");
        let program = git_program();
        let args: Vec<_> = program
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["-c", "core.fsmonitor=false"]),
            "{args:?}"
        );
    }
}
