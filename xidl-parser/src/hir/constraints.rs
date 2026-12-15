//! Scalar field contracts, evaluated after selecting an API version.

use super::ConstExpr;
use crate::typed_ast::{AnnotationAppl, BuiltinAnnotation};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

/// Effective inclusive bounds and the declared wire default of a scalar field.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FieldConstraints {
    /// Tightest declared lower bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<Number>,
    /// Tightest declared upper bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<Number>,
    /// A validated JSON scalar, with enum members mapped to their wire names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    // Retain the parsed expression tree only until semantic evaluation.
    #[serde(skip)]
    pub(crate) pending: Vec<ConstraintExpression>,
}

#[derive(Debug, Clone)]
pub(crate) enum ConstraintExpression {
    Lower(ConstExpr),
    Upper(ConstExpr),
    Default(ConstExpr),
}

impl FieldConstraints {
    pub(crate) fn declared(annotations: &[AnnotationAppl]) -> Option<Box<Self>> {
        let mut constraints = Self::default();
        constraints.collect(annotations);
        (!constraints.pending.is_empty()).then(|| Box::new(constraints))
    }

    fn collect(&mut self, annotations: &[AnnotationAppl]) {
        use ConstraintExpression::{Default, Lower, Upper};
        for annotation in annotations {
            match &annotation.builtin {
                Some(BuiltinAnnotation::Range { min, max }) => {
                    self.pending.push(Lower(min.0.clone().into()));
                    self.pending.push(Upper(max.0.clone().into()));
                }
                Some(BuiltinAnnotation::Min { value }) => {
                    self.pending.push(Lower(value.0.clone().into()));
                }
                Some(BuiltinAnnotation::Max { value }) => {
                    self.pending.push(Upper(value.0.clone().into()));
                }
                Some(BuiltinAnnotation::Default { value }) => {
                    self.pending.push(Default(value.clone().into()));
                }
                _ => {}
            }
            self.collect(&annotation.extra);
        }
    }
}
