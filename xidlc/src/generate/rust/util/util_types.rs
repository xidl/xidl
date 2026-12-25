use crate::generate::render_const_expr;
use crate::generate::rust::render::RustScopedNameResolver;
use xidl_parser::hir;

pub(crate) fn rust_scoped_name(value: &hir::ScopedName) -> String {
    let mut iter = value.name.iter();
    let mut parts = Vec::new();
    if let Some(first) = iter.next() {
        if !value.is_root && matches!(first.as_str(), "crate" | "super" | "self") {
            parts.push(first.clone());
        } else {
            parts.push(rust_ident(first));
        }
    }
    for part in iter {
        parts.push(rust_ident(part));
    }
    let mut name = parts.join("::");
    if value.is_root {
        name = "::".to_string() + &name;
    }
    name
}

pub(crate) fn rust_integer_type(value: &hir::IntegerType) -> String {
    match value {
        hir::IntegerType::Char => "i8".to_string(),
        hir::IntegerType::UChar | hir::IntegerType::Octet | hir::IntegerType::U8 => {
            "u8".to_string()
        }
        hir::IntegerType::U16 => "u16".to_string(),
        hir::IntegerType::U32 => "u32".to_string(),
        hir::IntegerType::U64 => "u64".to_string(),
        hir::IntegerType::I8 => "i8".to_string(),
        hir::IntegerType::I16 => "i16".to_string(),
        hir::IntegerType::I32 => "i32".to_string(),
        hir::IntegerType::I64 => "i64".to_string(),
    }
}

pub(crate) fn rust_ident(value: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
        "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
        "use", "where", "while", "async", "await", "dyn", "abstract", "become", "box", "do",
        "final", "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
    ];
    if KEYWORDS.contains(&value) {
        format!("r#{value}")
    } else {
        value.to_string()
    }
}

pub(crate) fn rust_const_type_with_resolver(
    ty: &hir::ConstType,
    resolver: &dyn RustScopedNameResolver,
) -> String {
    match ty {
        hir::ConstType::IntegerType(value) => rust_integer_type(value),
        hir::ConstType::FloatingPtType | hir::ConstType::FixedPtConstType => "f64".to_string(),
        hir::ConstType::CharType | hir::ConstType::WideCharType => "char".to_string(),
        hir::ConstType::BooleanType => "bool".to_string(),
        hir::ConstType::OctetType => "u8".to_string(),
        hir::ConstType::StringType(_) | hir::ConstType::WideStringType(_) => {
            "&'static str".to_string()
        }
        hir::ConstType::ScopedName(value) => resolver.resolve_type(value),
        hir::ConstType::SequenceType(_) => "*const c_void".to_string(),
    }
}

pub(crate) fn rust_switch_type_with_resolver(
    value: &hir::SwitchTypeSpec,
    resolver: &dyn RustScopedNameResolver,
) -> String {
    match value {
        hir::SwitchTypeSpec::IntegerType(ty) => rust_integer_type(ty),
        hir::SwitchTypeSpec::CharType | hir::SwitchTypeSpec::WideCharType => "char".to_string(),
        hir::SwitchTypeSpec::BooleanType => "bool".to_string(),
        hir::SwitchTypeSpec::ScopedName(value) => resolver.resolve_type(value),
        hir::SwitchTypeSpec::OctetType => "u8".to_string(),
    }
}

pub(crate) fn rust_literal(value: &hir::Literal) -> String {
    match value {
        hir::Literal::IntegerLiteral(lit) => lit.0.clone(),
        hir::Literal::FloatingPtLiteral(lit) => {
            let sign = lit
                .sign
                .as_ref()
                .map(hir::IntegerSign::as_str)
                .unwrap_or("");
            format!("{}{}.{}", sign, lit.integer.0, lit.fraction.0)
        }
        hir::Literal::CharLiteral(value) => value.clone(),
        hir::Literal::WideCharacterLiteral(value) => {
            value.strip_prefix('L').unwrap_or(value).into()
        }
        hir::Literal::StringLiteral(value) => value.clone(),
        hir::Literal::WideStringLiteral(value) => value.strip_prefix('L').unwrap_or(value).into(),
        hir::Literal::BooleanLiteral(value) => value.to_string(),
    }
}

/// Renders retained constant expressions using Rust unary syntax and `resolver`.
pub(crate) fn render_const_with_resolver(
    expr: &hir::ConstExpr,
    resolver: &dyn RustScopedNameResolver,
) -> String {
    render_const_expr(
        expr,
        &|name| resolver.resolve_const(name),
        &rust_literal,
        &|operator| match operator {
            hir::UnaryOperator::Add => "",
            hir::UnaryOperator::Sub => "-",
            hir::UnaryOperator::Not => "!",
        },
    )
}

pub(crate) fn bitfield_type(value: &hir::BitFieldType) -> String {
    match value {
        hir::BitFieldType::Bool => "bool".to_string(),
        hir::BitFieldType::Octec => "u8".to_string(),
        hir::BitFieldType::SignedInt => "i32".to_string(),
        hir::BitFieldType::UnsignedInt => "u32".to_string(),
    }
}
