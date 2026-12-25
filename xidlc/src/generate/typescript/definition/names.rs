use xidl_parser::hir;

/// Renders a lexically scoped TypeScript model reference.
pub(crate) fn ts_scoped_name(value: &hir::ScopedName) -> String {
    let parts = value
        .name
        .iter()
        .map(|part| ts_ident(part))
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return "unknown".to_string();
    }
    let name = parts.join(".");
    if value.is_root {
        format!("$xidl_root.{name}")
    } else {
        name
    }
}

/// Renders a lexically scoped Zod schema reference.
pub(crate) fn zod_schema_ref(value: &hir::ScopedName) -> String {
    let mut parts = value
        .name
        .iter()
        .map(|part| ts_ident(part))
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return "unknownSchema".to_string();
    }
    if let Some(last) = parts.last_mut() {
        *last = format!("{last}Schema");
    }
    let joined = parts.join(".");
    if value.is_root {
        format!("$xidl_root.{joined}")
    } else {
        joined
    }
}

/// Escapes an identifier for TypeScript declaration positions.
pub(crate) fn ts_ident(value: &str) -> String {
    let mut out = String::new();
    for (idx, ch) in value.chars().enumerate() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || ch == '_'
        };
        if valid {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || is_ts_keyword(&out) {
        format!("_{out}")
    } else {
        out
    }
}

pub(crate) fn ts_prop_name(value: &str) -> String {
    if is_valid_ts_ident(value) && !is_ts_keyword(value) {
        value.to_string()
    } else {
        format!("\"{}\"", value)
    }
}

fn is_valid_ts_ident(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn is_ts_keyword(value: &str) -> bool {
    matches!(
        value,
        "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "new"
            | "null"
            | "return"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "as"
            | "implements"
            | "interface"
            | "let"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "static"
            | "yield"
            | "any"
            | "boolean"
            | "constructor"
            | "declare"
            | "get"
            | "module"
            | "require"
            | "number"
            | "set"
            | "string"
            | "symbol"
            | "type"
            | "from"
            | "of"
    )
}

pub(crate) fn indent_block(value: &str, level: usize) -> String {
    let indent = "    ".repeat(level);
    value
        .lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{indent}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
