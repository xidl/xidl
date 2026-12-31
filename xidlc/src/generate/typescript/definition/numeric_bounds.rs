//! Numeric constraint intersection and IEEE-754 boundary rendering for Zod schemas.

use serde::Serialize;
use xidl_parser::hir;

/// One numeric comparison boundary rendered into a Zod number check.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct ZodNumericBound {
    pub(crate) value: String,
    pub(crate) exclusive: bool,
}

/// Optional lower and upper numeric bounds for a Zod number schema.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ZodNumericBounds {
    pub(crate) minimum: Option<ZodNumericBound>,
    pub(crate) maximum: Option<ZodNumericBound>,
}

impl ZodNumericBound {
    /// Projects an exact integer lower bound (`x >= bound`) onto JS `number` (`f64`).
    pub(crate) fn integer_lower(bound: i128) -> Self {
        let rounded = (bound as f64) as i128;
        Self {
            value: rounded.to_string(),
            exclusive: rounded < bound,
        }
    }

    /// Projects an exact integer upper bound (`x <= bound`) onto JS `number` (`f64`).
    pub(crate) fn integer_upper(bound: i128) -> Self {
        let rounded = (bound as f64) as i128;
        Self {
            value: rounded.to_string(),
            exclusive: rounded > bound,
        }
    }

    /// Formats a finite floating-point bound as an exact JS numeric literal.
    pub(crate) fn float(value: f64) -> Self {
        Self {
            value: Self::format_float(value),
            exclusive: false,
        }
    }

    fn lower_from_number(value: &serde_json::Number) -> Option<Self> {
        if let Some(int) = value.as_i128() {
            Some(Self::integer_lower(int))
        } else {
            value.as_f64().map(Self::float)
        }
    }

    fn upper_from_number(value: &serde_json::Number) -> Option<Self> {
        if let Some(int) = value.as_i128() {
            Some(Self::integer_upper(int))
        } else {
            value.as_f64().map(Self::float)
        }
    }

    fn format_float(value: f64) -> String {
        let normalized = if value == 0.0 { 0.0 } else { value };
        let rendered = serde_json::Number::from_f64(normalized)
            .map(|num| num.to_string())
            .unwrap_or_else(|| normalized.to_string());
        rendered.strip_suffix(".0").unwrap_or(&rendered).to_string()
    }
}

impl ZodNumericBounds {
    /// Returns `true` when neither a lower nor an upper bound is declared.
    pub(crate) fn is_empty(&self) -> bool {
        self.minimum.is_none() && self.maximum.is_none()
    }

    /// Intersects an IDL integer type's intrinsic domain with optional field constraints.
    pub(crate) fn for_integer(
        kind: hir::IntegerKind,
        constraints: Option<&hir::FieldConstraints>,
    ) -> (ZodNumericBound, ZodNumericBound) {
        let (mut min, mut max) = kind.bounds();
        if let Some(constraints) = constraints {
            if let Some(declared_min) = constraints
                .minimum
                .as_ref()
                .and_then(serde_json::Number::as_i128)
            {
                min = min.max(declared_min);
            }
            if let Some(declared_max) = constraints
                .maximum
                .as_ref()
                .and_then(serde_json::Number::as_i128)
            {
                max = max.min(declared_max);
            }
        }
        (
            ZodNumericBound::integer_lower(min),
            ZodNumericBound::integer_upper(max),
        )
    }

    /// Builds optional numeric bounds for an IDL floating-point type.
    pub(crate) fn for_float(constraints: Option<&hir::FieldConstraints>) -> Self {
        let Some(constraints) = constraints else {
            return Self::default();
        };
        Self {
            minimum: constraints
                .minimum
                .as_ref()
                .and_then(serde_json::Number::as_f64)
                .map(ZodNumericBound::float),
            maximum: constraints
                .maximum
                .as_ref()
                .and_then(serde_json::Number::as_f64)
                .map(ZodNumericBound::float),
        }
    }

    /// Builds declared numeric bounds to intersect with an existing schema reference.
    pub(crate) fn from_constraints(constraints: Option<&hir::FieldConstraints>) -> Self {
        let Some(constraints) = constraints else {
            return Self::default();
        };
        Self {
            minimum: constraints
                .minimum
                .as_ref()
                .and_then(ZodNumericBound::lower_from_number),
            maximum: constraints
                .maximum
                .as_ref()
                .and_then(ZodNumericBound::upper_from_number),
        }
    }
}
