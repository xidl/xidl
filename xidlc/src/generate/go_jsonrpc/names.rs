//! Identifier sanitization and deduplication for Go JSON-RPC code generation.

use std::collections::BTreeSet;

use convert_case::{Case, Casing};

/// Sanitizes IDL operation and parameter identifiers into collision-free Go names.
pub(crate) struct GoIdentSanitizer;

impl GoIdentSanitizer {
    /// Converts an IDL operation name into an exported PascalCase Go method name.
    pub(crate) fn exported_method(raw: &str) -> String {
        let pascal = raw.trim().to_case(Case::Pascal);
        if pascal.is_empty() {
            "Method".to_string()
        } else if pascal.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
            format!("M{pascal}")
        } else {
            pascal
        }
    }

    /// Converts an IDL parameter name into a safe Go parameter variable identifier.
    pub(crate) fn param_arg(raw: &str) -> String {
        let camel = raw.trim().to_case(Case::Camel);
        let candidate = if camel.is_empty() {
            "arg".to_string()
        } else if camel.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
            format!("arg{camel}")
        } else {
            camel
        };
        if Self::is_reserved_local(&candidate) {
            format!("{candidate}_")
        } else {
            candidate
        }
    }

    /// Deduplicates `base` against `used`, appending a numeric suffix when needed.
    pub(crate) fn dedup(base: &str, used: &mut BTreeSet<String>) -> String {
        if used.insert(base.to_string()) {
            return base.to_string();
        }
        let mut idx = 2usize;
        loop {
            let candidate = format!("{base}{idx}");
            if used.insert(candidate.clone()) {
                return candidate;
            }
            idx += 1;
        }
    }

    fn is_reserved_local(ident: &str) -> bool {
        matches!(
            ident,
            "break"
                | "default"
                | "func"
                | "interface"
                | "select"
                | "case"
                | "defer"
                | "go"
                | "map"
                | "struct"
                | "chan"
                | "else"
                | "goto"
                | "package"
                | "switch"
                | "const"
                | "fallthrough"
                | "if"
                | "range"
                | "type"
                | "continue"
                | "for"
                | "import"
                | "return"
                | "var"
                | "any"
                | "bool"
                | "byte"
                | "comparable"
                | "complex64"
                | "complex128"
                | "error"
                | "float32"
                | "float64"
                | "int"
                | "int8"
                | "int16"
                | "int32"
                | "int64"
                | "iota"
                | "len"
                | "make"
                | "new"
                | "nil"
                | "panic"
                | "print"
                | "println"
                | "real"
                | "recover"
                | "rune"
                | "string"
                | "true"
                | "false"
                | "uint"
                | "uint8"
                | "uint16"
                | "uint32"
                | "uint64"
                | "uintptr"
                | "bufio"
                | "bytes"
                | "context"
                | "json"
                | "errors"
                | "fmt"
                | "io"
                | "net"
                | "http"
                | "strings"
                | "sync"
                | "atomic"
                | "time"
                | "xidlgo"
                | "c"
                | "h"
                | "ctx"
                | "reqParams"
                | "wire"
                | "conn"
                | "rw"
                | "stopCancel"
                | "stream"
                | "err"
                | "res"
                | "zero"
        )
    }
}
