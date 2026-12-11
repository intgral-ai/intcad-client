//! Paths handed to Git and shown by the page.
//!
//! Windows canonical paths carry a verbatim `\\?\` prefix. Git for Windows cannot create a lock
//! file below a `GIT_INDEX_FILE` that keeps that prefix (it fails with `Invalid argument`), so
//! every project and repository path is reduced to the ordinary spelling before it reaches Git,
//! a child process, or the page. A form that only the verbatim API can name (a volume GUID, a
//! name ending in a dot or space, a reserved device name) is refused instead of being handed on
//! in a spelling that would name something else.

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
    #[cfg(any(windows, test))]
    {
        Ok(PathBuf::from(plain_path_text(&path.to_string_lossy())?))
    }
    #[cfg(not(any(windows, test)))]
    {
        Ok(path.to_path_buf())
    }
}

/// Like [`plain_path`], for callers that can only show the path and have nothing better to do
/// with a refusal. A path that cannot be made plain is returned verbatim.
pub fn plain_path_or_self(path: &Path) -> PathBuf {
    plain_path(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The Windows rule over text, so it is testable on every platform.
#[cfg(any(windows, test))]
pub(crate) fn plain_path_text(text: &str) -> Result<String, UnsupportedFolderPath> {
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return Ok(text.to_string());
    };
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        let mut names = share.split('\\');
        let server = names.next().unwrap_or_default();
        let name = names.next().unwrap_or_default();
        if server.is_empty() || name.is_empty() {
            return Err(UnsupportedFolderPath::new(
                text,
                "a UNC share needs a server and a share name",
            ));
        }
        plain_components(text, share)?;
        return Ok(format!(r"\\{share}"));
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

/// Refuse components an ordinary Win32 spelling would interpret differently: a trailing dot or
/// space is stripped, `.` and `..` are resolved, a colon starts an alternate stream, and a
/// reserved device name opens a device. The drive or share itself is checked by the caller.
#[cfg(any(windows, test))]
fn plain_components(original: &str, relative: &str) -> Result<(), UnsupportedFolderPath> {
    for component in relative.split(['\\', '/']) {
        if component.is_empty() {
            continue;
        }
        if component == "." || component == ".." {
            return Err(UnsupportedFolderPath::new(
                original,
                "a folder or file name is `.` or `..`",
            ));
        }
        if component.ends_with('.') || component.ends_with(' ') {
            return Err(UnsupportedFolderPath::new(
                original,
                "a folder or file name ends with a dot or space",
            ));
        }
        if component.contains(':') {
            return Err(UnsupportedFolderPath::new(
                original,
                "a folder or file name contains a colon",
            ));
        }
        let stem = component
            .split('.')
            .next()
            .unwrap_or(component)
            .trim_end_matches(' ');
        let upper = stem.to_ascii_uppercase();
        let reserved = matches!(
            upper.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit()
            && upper.as_bytes()[3] != b'0');
        if reserved {
            return Err(UnsupportedFolderPath::new(
                original,
                "a folder or file name is a reserved Windows device name",
            ));
        }
    }
    Ok(())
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
    }

    #[test]
    fn ordinary_and_non_windows_paths_are_unchanged() {
        assert_eq!(plain(r"C:\Users\intcad\Bracket").unwrap(), r"C:\Users\intcad\Bracket");
        assert_eq!(plain(r"\\server\share\folder").unwrap(), r"\\server\share\folder");
        assert_eq!(plain("/tmp/intcad/project").unwrap(), "/tmp/intcad/project");
        assert_eq!(plain(r"relative\folder").unwrap(), r"relative\folder");
    }

    #[test]
    fn a_volume_or_device_path_is_refused_instead_of_passed_on() {
        for path in [
            r"\\?\Volume{4c1b02c1-0000-0000-0000-100000000000}\project",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\project",
            r"\\?\pipe\name",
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
}
