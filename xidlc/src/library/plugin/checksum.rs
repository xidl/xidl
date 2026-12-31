use crate::library::command::{CommandRunner, argument};
use crate::library::error::LibraryError;
use std::path::Path;

/// SHA-256 check of a downloaded plugin archive.
pub(crate) struct Checksum;

impl Checksum {
    /// Checks `archive` against a `.sha256` sidecar and returns its digest.
    ///
    /// The sidecar may be `<hex>` or `<hex>  <filename>`.
    pub(crate) fn verify(
        plugin: &str,
        archive: &Path,
        sidecar: &str,
        label: &str,
    ) -> Result<String, LibraryError> {
        let expected = Self::parse_sidecar_digest(plugin, sidecar, label)?;
        let actual = Self::of_file(plugin, archive)?;
        if actual == expected {
            Ok(actual)
        } else {
            Err(LibraryError::plugin(
                plugin,
                format!("checksum mismatch for `{label}`: expected {expected}, got {actual}"),
            ))
        }
    }

    /// Parses and validates a `.sha256` sidecar for `label`.
    ///
    /// The sidecar may be `<hex>` or `<hex>  <filename>`.
    pub(crate) fn parse_sidecar_digest(
        plugin: &str,
        sidecar: &str,
        label: &str,
    ) -> Result<String, LibraryError> {
        Self::parse_sidecar(sidecar, label).ok_or_else(|| {
            LibraryError::plugin(
                plugin,
                format!("checksum file for `{label}` is not a SHA-256 digest"),
            )
        })
    }

    /// Reports whether `token` is a 64-character hexadecimal SHA-256 digest.
    pub(crate) fn is_valid_digest(token: &str) -> bool {
        Self::is_digest(token)
    }

    /// SHA-256 digest in `sidecar` matching `label`, or a bare digest when the
    /// sidecar does not name files.
    fn parse_sidecar(sidecar: &str, label: &str) -> Option<String> {
        let mut saw_named_entry = false;
        for line in sidecar.lines() {
            let mut parts = line.split_whitespace();
            let Some(token) = parts.next() else {
                continue;
            };
            if !Self::is_digest(token) {
                continue;
            }
            if let Some(target) = parts.next() {
                saw_named_entry = true;
                let file_name = target
                    .trim_start_matches('*')
                    .rsplit(['/', '\\'])
                    .next()
                    .filter(|name| !name.is_empty());
                if file_name == Some(label) {
                    return Some(token.to_ascii_lowercase());
                }
            }
        }
        if saw_named_entry {
            return None;
        }
        Self::parse_digest(sidecar)
    }

    /// First SHA-256 digest in `text`, if one is present.
    fn parse_digest(text: &str) -> Option<String> {
        for line in text.lines() {
            if let Some(token) = line.split_whitespace().next()
                && Self::is_digest(token)
            {
                return Some(token.to_ascii_lowercase());
            }
            let compact = line
                .chars()
                .filter(|ch| !ch.is_ascii_whitespace())
                .collect::<String>();
            if Self::is_digest(&compact) {
                return Some(compact.to_ascii_lowercase());
            }
        }
        None
    }

    /// SHA-256 of `path` from the platform checksum tool.
    fn of_file(plugin: &str, path: &Path) -> Result<String, LibraryError> {
        let output = Self::command(path).map_err(|err| {
            LibraryError::plugin(plugin, format!("cannot checksum {}: {err}", path.display()))
        })?;
        Self::parse_digest(&output).ok_or_else(|| {
            LibraryError::plugin(
                plugin,
                format!(
                    "checksum tool returned no SHA-256 digest for {}",
                    path.display()
                ),
            )
        })
    }

    /// Runs `sha256sum`, `shasum`, or `certutil` for this platform.
    fn command(path: &Path) -> Result<String, LibraryError> {
        let file = argument(path);
        if cfg!(windows) {
            return CommandRunner::output(
                "certutil",
                &["-hashfile".to_string(), file, "SHA256".to_string()],
            );
        }
        if cfg!(target_os = "macos") || cfg!(target_os = "ios") {
            return CommandRunner::output("shasum", &["-a".to_string(), "256".to_string(), file]);
        }
        match CommandRunner::output("sha256sum", std::slice::from_ref(&file)) {
            Ok(output) => Ok(output),
            Err(_) => CommandRunner::output("shasum", &["-a".to_string(), "256".to_string(), file]),
        }
    }

    /// Reports whether `token` is 64 hexadecimal digits.
    fn is_digest(token: &str) -> bool {
        token.len() == 64 && token.chars().all(|ch| ch.is_ascii_hexdigit())
    }
}
