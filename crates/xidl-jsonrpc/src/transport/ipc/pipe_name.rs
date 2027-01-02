/// Normalized Windows named-pipe path (`\\.\pipe\<name>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WindowsPipeName(String);

impl WindowsPipeName {
    const PREFIX: &'static str = r"\\.\pipe\";
    const VERBATIM_PREFIX: &'static str = r"\\?\pipe\";
    const MAX_WIDE_LEN: usize = 256;

    pub(super) fn parse(raw: &str) -> std::io::Result<Self> {
        if raw.contains('\0') {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "ipc pipe name must not contain nul bytes",
            ));
        }
        if let Some(prefix_len) = Self::local_pipe_prefix_len(raw) {
            let suffix = &raw[prefix_len..];
            if suffix.trim().is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "ipc pipe name suffix must not be empty",
                ));
            }
            if suffix.contains(['\\', '/']) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "ipc pipe name suffix must not contain path separators",
                ));
            }
            return Self::validated(format!("{}{suffix}", Self::PREFIX));
        }
        if raw.starts_with(r"\\") {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                r"windows ipc only supports local `\\.\pipe\` endpoints",
            ));
        }
        let trimmed = raw.trim_matches(['/', '\\']);
        if trimmed.trim().is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "ipc pipe name must not be empty",
            ));
        }
        let sanitized: String = trimmed
            .chars()
            .map(|ch| match ch {
                '\\' | '/' | ':' => '-',
                other => other,
            })
            .collect();
        Self::validated(format!("{}{sanitized}", Self::PREFIX))
    }

    fn validated(full_name: String) -> std::io::Result<Self> {
        if full_name.encode_utf16().count() > Self::MAX_WIDE_LEN {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "windows ipc pipe name exceeds Win32 limit of {} UTF-16 code units",
                    Self::MAX_WIDE_LEN
                ),
            ));
        }
        Ok(Self(full_name))
    }

    fn local_pipe_prefix_len(raw: &str) -> Option<usize> {
        for prefix in [Self::PREFIX, Self::VERBATIM_PREFIX] {
            if raw.len() >= prefix.len()
                && raw.is_char_boundary(prefix.len())
                && raw[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                return Some(prefix.len());
            }
        }
        None
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    pub(super) fn endpoint(&self) -> String {
        format!("ipc://{}", self.0)
    }
}
