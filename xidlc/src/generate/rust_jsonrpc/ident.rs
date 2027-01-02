const RAW_FORBIDDEN: &[&str] = &["crate", "self", "Self", "super"];

const STRICT_AND_RESERVED_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum", "extern", "false",
    "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "static", "struct", "trait", "true", "type", "unsafe", "use", "where",
    "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv", "try",
    "typeof", "unsized", "virtual", "yield",
];

/// Escapes and inspects Rust Edition 2024 identifiers for JSON-RPC code generation.
pub(crate) struct RustIdent;

impl RustIdent {
    /// Escapes a raw IDL identifier into a valid Rust Edition 2024 identifier.
    pub(crate) fn escape(value: &str) -> String {
        let raw = Self::stem(value);
        if RAW_FORBIDDEN.contains(&raw) {
            format!("{raw}_")
        } else if STRICT_AND_RESERVED_KEYWORDS.contains(&raw) {
            format!("r#{raw}")
        } else {
            raw.to_string()
        }
    }

    /// Strips any leading `r#` raw-identifier prefix for suffixed wrapper names.
    pub(crate) fn stem(value: &str) -> &str {
        value.strip_prefix("r#").unwrap_or(value)
    }

    /// Reports whether `value` needs `#[allow(non_camel_case_types)]` in type position.
    pub(crate) fn needs_camel_allow(value: &str) -> bool {
        let stem = Self::stem(value);
        let mut chars = stem.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        !first.is_ascii_uppercase() || stem.contains('_')
    }
}
