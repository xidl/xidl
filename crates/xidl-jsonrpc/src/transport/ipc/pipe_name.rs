/// Normalized Windows named-pipe path (`\\.\pipe\<name>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WindowsPipeName(String);

impl WindowsPipeName {
    const PREFIX: &'static str = r"\\.\pipe\";

    pub(super) fn parse(raw: &str) -> std::io::Result<Self> {
        if raw.contains('\0') {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "ipc pipe name must not contain nul bytes",
            ));
        }
        if Self::has_pipe_prefix(raw) {
            let suffix = &raw[Self::PREFIX.len()..];
            if suffix.trim().is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "ipc pipe name suffix must not be empty",
                ));
            }
            return Ok(Self(format!("{}{suffix}", Self::PREFIX)));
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
        Ok(Self(format!("{}{sanitized}", Self::PREFIX)))
    }

    fn has_pipe_prefix(raw: &str) -> bool {
        raw.len() >= Self::PREFIX.len()
            && raw.is_char_boundary(Self::PREFIX.len())
            && raw[..Self::PREFIX.len()].eq_ignore_ascii_case(Self::PREFIX)
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }

    pub(super) fn endpoint(&self) -> String {
        format!("ipc://{}", self.0)
    }
}
