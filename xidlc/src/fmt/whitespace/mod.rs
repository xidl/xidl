//! Shared blank-line whitespace formatter for generated output files.

#[cfg(test)]
mod tests;

/// Strips spaces and tabs from lines that contain only horizontal whitespace.
pub struct WhitespaceFormatter;

impl WhitespaceFormatter {
    /// Removes spaces and tabs from whitespace-only lines while preserving line endings.
    pub fn format(source: &str) -> String {
        let mut formatted = String::with_capacity(source.len());
        for line in source.split_inclusive('\n') {
            let (content, ending) = Self::split_line_ending(line);
            if Self::is_blank_line(content) {
                formatted.push_str(ending);
            } else {
                formatted.push_str(line);
            }
        }
        formatted
    }

    fn split_line_ending(line: &str) -> (&str, &str) {
        if let Some(content) = line.strip_suffix("\r\n") {
            (content, "\r\n")
        } else if let Some(content) = line.strip_suffix('\n') {
            (content, "\n")
        } else {
            (line, "")
        }
    }

    fn is_blank_line(content: &str) -> bool {
        content.bytes().all(|byte| matches!(byte, b' ' | b'\t'))
    }
}
