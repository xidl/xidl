use crate::annotations::RawArguments;
use crate::typed_ast as ast;

pub(super) struct AstExpr;

impl AstExpr {
    fn primary(expr: &ast::ConstExpr) -> Option<&ast::PrimaryExpr> {
        let ast::OrExpr::XorExpr(xor) = &expr.0 else {
            return None;
        };
        let ast::XorExpr::AndExpr(and) = xor else {
            return None;
        };
        let ast::AndExpr::ShiftExpr(shift) = and else {
            return None;
        };
        let ast::ShiftExpr::AddExpr(add) = shift else {
            return None;
        };
        let ast::AddExpr::MultExpr(mult) = add else {
            return None;
        };
        let ast::MultExpr::UnaryExpr(unary) = mult else {
            return None;
        };
        let ast::UnaryExpr::PrimaryExpr(primary) = unary else {
            return None;
        };
        match primary {
            ast::PrimaryExpr::ConstExpr(inner) => Self::primary(inner),
            other => Some(other),
        }
    }

    pub(super) fn is_string_literal(expr: &ast::ConstExpr) -> bool {
        matches!(
            Self::primary(expr),
            Some(ast::PrimaryExpr::Literal(ast::Literal::StringLiteral(_)))
        )
    }

    pub(super) fn is_scoped_name(expr: &ast::ConstExpr) -> bool {
        matches!(Self::primary(expr), Some(ast::PrimaryExpr::ScopedName(_)))
    }

    pub(super) fn scalar_value(expr: &ast::ConstExpr) -> String {
        let rendered = Self::render_or(&expr.0);
        RawArguments::trim_quotes(&rendered).unwrap_or(rendered)
    }

    fn render_or(expr: &ast::OrExpr) -> String {
        match expr {
            ast::OrExpr::XorExpr(value) => Self::render_xor(value),
            ast::OrExpr::OrExpr(left, right) => {
                format!("({} | {})", Self::render_or(left), Self::render_xor(right))
            }
        }
    }

    fn render_xor(expr: &ast::XorExpr) -> String {
        match expr {
            ast::XorExpr::AndExpr(value) => Self::render_and(value),
            ast::XorExpr::XorExpr(left, right) => {
                format!("({} ^ {})", Self::render_xor(left), Self::render_and(right))
            }
        }
    }

    fn render_and(expr: &ast::AndExpr) -> String {
        match expr {
            ast::AndExpr::ShiftExpr(value) => Self::render_shift(value),
            ast::AndExpr::AndExpr(left, right) => {
                format!(
                    "({} & {})",
                    Self::render_and(left),
                    Self::render_shift(right)
                )
            }
        }
    }

    fn render_shift(expr: &ast::ShiftExpr) -> String {
        match expr {
            ast::ShiftExpr::AddExpr(value) => Self::render_add(value),
            ast::ShiftExpr::LeftShiftExpr(left, right) => {
                format!(
                    "({} << {})",
                    Self::render_shift(left),
                    Self::render_add(right)
                )
            }
            ast::ShiftExpr::RightShiftExpr(left, right) => {
                format!(
                    "({} >> {})",
                    Self::render_shift(left),
                    Self::render_add(right)
                )
            }
        }
    }

    fn render_add(expr: &ast::AddExpr) -> String {
        match expr {
            ast::AddExpr::MultExpr(value) => Self::render_mult(value),
            ast::AddExpr::AddExpr(left, right) => {
                format!(
                    "({} + {})",
                    Self::render_add(left),
                    Self::render_mult(right)
                )
            }
            ast::AddExpr::SubExpr(left, right) => {
                format!(
                    "({} - {})",
                    Self::render_add(left),
                    Self::render_mult(right)
                )
            }
        }
    }

    fn render_mult(expr: &ast::MultExpr) -> String {
        match expr {
            ast::MultExpr::UnaryExpr(value) => Self::render_unary(value),
            ast::MultExpr::MultExpr(left, right) => {
                format!(
                    "({} * {})",
                    Self::render_mult(left),
                    Self::render_unary(right)
                )
            }
            ast::MultExpr::DivExpr(left, right) => {
                format!(
                    "({} / {})",
                    Self::render_mult(left),
                    Self::render_unary(right)
                )
            }
            ast::MultExpr::ModExpr(left, right) => {
                format!(
                    "({} % {})",
                    Self::render_mult(left),
                    Self::render_unary(right)
                )
            }
        }
    }

    fn render_unary(expr: &ast::UnaryExpr) -> String {
        match expr {
            ast::UnaryExpr::PrimaryExpr(value) => Self::render_primary(value),
            ast::UnaryExpr::UnaryExpr(op, value) => {
                let op = match op {
                    ast::UnaryOperator::Add => "+",
                    ast::UnaryOperator::Sub => "-",
                    ast::UnaryOperator::Not => "~",
                };
                format!("({op}{})", Self::render_primary(value))
            }
        }
    }

    fn render_primary(expr: &ast::PrimaryExpr) -> String {
        match expr {
            ast::PrimaryExpr::ScopedName(name) => name.node_text.trim().to_string(),
            ast::PrimaryExpr::Literal(literal) => Self::render_literal(literal),
            ast::PrimaryExpr::ConstExpr(inner) => Self::render_or(&inner.0),
        }
    }

    fn render_literal(literal: &ast::Literal) -> String {
        match literal {
            ast::Literal::IntegerLiteral(value) => match value {
                ast::IntegerLiteral::BinNumber(text)
                | ast::IntegerLiteral::OctNumber(text)
                | ast::IntegerLiteral::DecNumber(text)
                | ast::IntegerLiteral::HexNumber(text) => text.clone(),
            },
            ast::Literal::FloatingPtLiteral(value) => {
                let sign = value
                    .sign
                    .as_ref()
                    .map(ast::IntegerSign::as_str)
                    .unwrap_or("");
                format!("{sign}{}.{}", value.integer.0, value.fraction.0)
            }
            ast::Literal::CharLiteral(text)
            | ast::Literal::WideCharacterLiteral(text)
            | ast::Literal::StringLiteral(text)
            | ast::Literal::WideStringLiteral(text) => text.clone(),
            ast::Literal::BooleanLiteral(value) => value.as_bool().to_string(),
        }
    }
}
