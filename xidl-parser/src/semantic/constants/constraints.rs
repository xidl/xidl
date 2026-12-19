//! Evaluate scalar contracts in the same declaration scope as collection bounds.

use super::IntegerConstants;
use super::imports::IntegerScope;
use crate::error::{ParseError, ParserResult};
use crate::hir::{
    BinaryOperator, ConstExpr, ConstType, ConstraintExpression, FieldConstraints, IntegerKind,
    Literal, ScopedName, TypeSpec, UnaryOperator,
};
use serde_json::{Number, Value};

#[derive(PartialEq)]
enum Target {
    Integer(IntegerKind),
    Float,
    Boolean,
    String,
    Enum(IntegerScope),
    Other,
}

impl IntegerConstants {
    /// Consumes the parsed expressions once, before inherited fields are copied.
    pub(in crate::semantic) fn constrain(
        &mut self,
        field: &mut FieldConstraints,
        ty: &TypeSpec,
        scope: &[String],
    ) -> ParserResult<()> {
        use ConstraintExpression::{Default, Lower, Upper};
        if field.pending.is_empty() {
            return Ok(());
        }
        let scope = IntegerScope::local(scope);
        let target = self.target(ty, &scope)?;
        let mut default = None;
        for expression in std::mem::take(&mut field.pending) {
            let (value, limit, lower) = match expression {
                Lower(expr) => (expr, &mut field.minimum, true),
                Upper(expr) => (expr, &mut field.maximum, false),
                Default(expr) => {
                    if default.replace(expr).is_some() {
                        return Err(ParseError::Message("duplicate @default".into()));
                    }
                    continue;
                }
            };
            let bound = self
                .number(&target, &value, &scope)
                .map_err(|err| ParseError::Message(format!("@range/@min/@max: {err}")))?;
            if limit.as_ref().is_none_or(|old| {
                if lower {
                    Self::less(old, &bound)
                } else {
                    Self::less(&bound, old)
                }
            }) {
                *limit = Some(bound);
            }
        }
        if let (Some(min), Some(max)) = (&field.minimum, &field.maximum)
            && Self::less(max, min)
        {
            return Err(ParseError::Message(format!(
                "@range/@min/@max: minimum {min} exceeds maximum {max}"
            )));
        }
        if let Some(value) = default {
            let scalar = self
                .scalar(&target, &value, &scope)
                .map_err(|err| ParseError::Message(format!("@default: {err}")))?;
            if let Value::Number(number) = &scalar {
                if let Some(min) = &field.minimum
                    && Self::less(number, min)
                {
                    return Err(ParseError::Message(format!(
                        "@default {number} is below minimum {min}"
                    )));
                }
                if let Some(max) = &field.maximum
                    && Self::less(max, number)
                {
                    return Err(ParseError::Message(format!(
                        "@default {number} exceeds maximum {max}"
                    )));
                }
            } else if let Value::String(text) = &scalar
                && let Some(max) = self.string_bound(ty, &scope)?
                && text.chars().count() > max
            {
                return Err(ParseError::Message(format!(
                    "@default string length {} exceeds maximum {max}",
                    text.chars().count()
                )));
            }
            field.default = Some(scalar);
        }
        Ok(())
    }

    // Never round a wide integer through f64 to compare it with its own bounds.
    fn less(left: &Number, right: &Number) -> bool {
        match (left.as_i128(), right.as_i128()) {
            (Some(left), Some(right)) => left < right,
            _ => left.as_f64() < right.as_f64(),
        }
    }

    fn string_bound(&mut self, ty: &TypeSpec, scope: &IntegerScope) -> ParserResult<Option<usize>> {
        match ty {
            TypeSpec::StringType(string) => string
                .bound
                .as_ref()
                .map(|bound| {
                    let size = self.evaluate(&bound.0, scope, None)?.dimension()?;
                    if size <= 0 {
                        return Err(ParseError::Message(format!(
                            "string bound must be positive, got {size}"
                        )));
                    }
                    usize::try_from(size).map_err(|_| {
                        ParseError::Message(format!("string bound must be positive, got {size}"))
                    })
                })
                .transpose(),
            TypeSpec::WideStringType(string) => string
                .bound
                .as_ref()
                .map(|bound| {
                    let size = self.evaluate(&bound.0, scope, None)?.dimension()?;
                    if size <= 0 {
                        return Err(ParseError::Message(format!(
                            "wstring bound must be positive, got {size}"
                        )));
                    }
                    usize::try_from(size).map_err(|_| {
                        ParseError::Message(format!("wstring bound must be positive, got {size}"))
                    })
                })
                .transpose(),
            TypeSpec::ScopedName(name) => {
                let resolved = self.resolve(name, scope)?;
                let key = resolved.path.join("::");
                let index = self.index(&resolved)?;
                if let Some(alias) = index.aliases.get(&key).cloned() {
                    self.enter(&resolved)?;
                    let bound = self.string_bound(&alias, &resolved.parent());
                    self.active.remove(&resolved);
                    bound
                } else {
                    Ok(None)
                }
            }
            _ => Ok(None),
        }
    }

    fn target(&mut self, ty: &TypeSpec, scope: &IntegerScope) -> ParserResult<Target> {
        Ok(match ty {
            TypeSpec::IntegerType(kind) => Target::Integer(IntegerKind::from_hir(kind)),
            TypeSpec::FloatingPtType => Target::Float,
            TypeSpec::StringType(_) | TypeSpec::WideStringType(_) => Target::String,
            TypeSpec::Boolean => Target::Boolean,
            TypeSpec::ScopedName(name) => {
                let resolved = self.resolve(name, scope)?;
                let key = resolved.path.join("::");
                let index = self.index(&resolved)?;
                if let Some(alias) = index.aliases.get(&key).cloned() {
                    self.enter(&resolved)?;
                    let target = self.target(&alias, &resolved.parent());
                    self.active.remove(&resolved);
                    target?
                } else if index.enums.contains_key(&key) {
                    Target::Enum(resolved)
                } else {
                    Target::Other
                }
            }
            _ => Target::Other,
        })
    }

    fn constant_target(&mut self, ty: &ConstType, scope: &IntegerScope) -> ParserResult<Target> {
        Ok(match ty {
            ConstType::FloatingPtType => Target::Float,
            ConstType::BooleanType => Target::Boolean,
            ConstType::StringType(_) | ConstType::WideStringType(_) => Target::String,
            ConstType::ScopedName(name) => {
                self.target(&TypeSpec::ScopedName(name.clone()), scope)?
            }
            _ => Target::Other,
        })
    }

    fn number(
        &mut self,
        target: &Target,
        expr: &ConstExpr,
        scope: &IntegerScope,
    ) -> ParserResult<Number> {
        match target {
            Target::Integer(kind) => {
                let value = self.evaluate(expr, scope, Some(kind.precision()))?.value;
                let (min, max) = kind.bounds();
                if !(min..=max).contains(&value) {
                    return Err(ParseError::Message(format!(
                        "{value} is outside the integer range [{min}, {max}]"
                    )));
                }
                Number::from_i128(value).ok_or_else(|| {
                    ParseError::Message(format!("integer {value} is not representable"))
                })
            }
            Target::Float => Number::from_f64(self.float(expr, scope)?)
                .ok_or_else(|| ParseError::Message("expected a finite number".into())),
            _ => Err(ParseError::Message(
                "expected a numeric field or parameter".into(),
            )),
        }
    }

    fn float(&mut self, expr: &ConstExpr, scope: &IntegerScope) -> ParserResult<f64> {
        let value = match expr {
            ConstExpr::Literal(lit @ Literal::FloatingPtLiteral(_)) => lit
                .render_lexical()
                .parse::<f64>()
                .map_err(|_| ParseError::Message("invalid floating-point literal".into()))?,
            ConstExpr::UnaryExpr(UnaryOperator::Sub, value) => -self.float(value, scope)?,
            ConstExpr::UnaryExpr(UnaryOperator::Add, value) => self.float(value, scope)?,
            ConstExpr::BinaryExpr(operator, left, right) => {
                let left = self.float(left, scope)?;
                let right = self.float(right, scope)?;
                match operator {
                    BinaryOperator::Add => left + right,
                    BinaryOperator::Sub => left - right,
                    BinaryOperator::Mult => left * right,
                    BinaryOperator::Div => left / right,
                    _ => {
                        return Err(ParseError::Message(
                            "invalid floating-point operator".into(),
                        ));
                    }
                }
            }
            ConstExpr::ScopedName(name) => {
                let resolved = self.resolve(name, scope)?;
                let key = resolved.path.join("::");
                let parent = resolved.parent();
                if let Some(constant) = self.index(&resolved)?.declarations.get(&key).cloned()
                    && self.constant_target(&constant.ty, &parent)? == Target::Float
                {
                    self.enter(&resolved)?;
                    let result = self.float(&constant.value, &parent);
                    self.active.remove(&resolved);
                    result?
                } else {
                    self.evaluate(expr, scope, None)?.value as f64
                }
            }
            _ => self.evaluate(expr, scope, None)?.value as f64,
        };
        if !value.is_finite() {
            return Err(ParseError::Message("expected a finite number".into()));
        }
        Ok(value)
    }

    fn string_value(literal: &str) -> ParserResult<String> {
        let text = literal
            .strip_prefix('L')
            .unwrap_or(literal)
            .strip_prefix('"')
            .and_then(|text| text.strip_suffix('"'))
            .ok_or_else(|| ParseError::Message("expected a quoted IDL string literal".into()))?;
        let value = unescape_zero_copy::unescape(
            |escape| {
                // IDL also permits escaping a question mark.
                if let Some(rest) = escape.strip_prefix('?') {
                    return Ok(('?', rest));
                }
                unescape_zero_copy::default_escape_sequence(escape)
            },
            text,
        )
        .map_err(|err| ParseError::Message(format!("invalid IDL string literal: {err}")))?;
        if value.contains('\0') {
            return Err(ParseError::Message(
                "IDL strings cannot contain a null character".into(),
            ));
        }
        Ok(value.into_owned())
    }

    fn scalar(
        &mut self,
        target: &Target,
        expr: &ConstExpr,
        scope: &IntegerScope,
    ) -> ParserResult<Value> {
        if let ConstExpr::ScopedName(name) = expr
            && matches!(target, Target::Boolean | Target::String | Target::Enum(_))
            && let Some(resolved) = self.binding(name, scope)?
            && let Some(constant) = self
                .index(&resolved)?
                .declarations
                .get(&resolved.path.join("::"))
                .cloned()
        {
            let parent = resolved.parent();
            if &self.constant_target(&constant.ty, &parent)? != target {
                return Err(ParseError::Message(format!(
                    "constant '{}' has incompatible type",
                    resolved.qualified()
                )));
            }
            self.enter(&resolved)?;
            let result = self.scalar(target, &constant.value, &parent);
            self.active.remove(&resolved);
            return result;
        }
        match (target, expr) {
            (Target::Integer(_) | Target::Float, _) => {
                self.number(target, expr, scope).map(Value::Number)
            }
            // The grammar emits scoped names for the lowercase boolean spellings.
            (Target::Boolean, ConstExpr::ScopedName(name))
                if !name.is_root && name.name.len() == 1 =>
            {
                name.name[0]
                    .parse::<bool>()
                    .map(Value::Bool)
                    .map_err(|_| ParseError::Message("expected a boolean literal".into()))
            }
            (Target::Boolean, ConstExpr::Literal(Literal::BooleanLiteral(value))) => {
                Ok(Value::Bool(*value))
            }
            (
                Target::String,
                ConstExpr::Literal(
                    Literal::StringLiteral(value) | Literal::WideStringLiteral(value),
                ),
            ) => Self::string_value(value).map(Value::String),
            (Target::Enum(owner), ConstExpr::ScopedName(name)) => {
                let Some((member, qualifier)) = name.name.split_last() else {
                    return Err(ParseError::Message("empty enum member name".into()));
                };
                if !qualifier.is_empty() || name.is_root {
                    let enum_name = ScopedName {
                        name: qualifier.to_vec(),
                        is_root: name.is_root,
                    };
                    if self.resolve(&enum_name, scope)? != *owner {
                        return Err(ParseError::Message(format!(
                            "{} does not belong to {}",
                            name.idl_name(),
                            owner.qualified()
                        )));
                    }
                }
                self.index(owner)?
                    .enums
                    .get(&owner.path.join("::"))
                    .and_then(|members| members.get(member))
                    .cloned()
                    .map(Value::String)
                    .ok_or_else(|| {
                        ParseError::Message(format!(
                            "unknown enumerator {}::{}",
                            owner.qualified(),
                            member
                        ))
                    })
            }
            (Target::Boolean, _) => Err(ParseError::Message("expected a boolean literal".into())),
            (Target::String, _) => Err(ParseError::Message("expected a string literal".into())),
            (Target::Enum(_), _) => Err(ParseError::Message("expected an enum member".into())),
            (Target::Other, _) => Err(ParseError::Message(
                "expected a scalar field or parameter".into(),
            )),
        }
    }
}
