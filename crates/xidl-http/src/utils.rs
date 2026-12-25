/// Normalizes a media type by stripping optional parameters and lowercasing.
pub fn canonical_media_type(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}
