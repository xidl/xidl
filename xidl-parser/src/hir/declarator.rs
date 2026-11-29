use super::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Declarator {
    SimpleDeclarator(SimpleDeclarator),
    ArrayDeclarator(ArrayDeclarator),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ArrayDeclarator {
    pub ident: String,
    pub len: Vec<PositiveIntConst>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SimpleDeclarator(pub String);

impl Declarator {
    /// Returns the identifier introduced by this declarator.
    pub fn name(&self) -> &str {
        match self {
            Self::SimpleDeclarator(simple) => &simple.0,
            Self::ArrayDeclarator(array) => &array.ident,
        }
    }
}

impl From<crate::typed_ast::Declarator> for Declarator {
    fn from(value: crate::typed_ast::Declarator) -> Self {
        match value {
            crate::typed_ast::Declarator::SimpleDeclarator(value) => {
                Declarator::SimpleDeclarator(value.into())
            }
            crate::typed_ast::Declarator::ArrayDeclarator(value) => {
                Declarator::ArrayDeclarator(value.into())
            }
        }
    }
}

impl From<crate::typed_ast::SimpleDeclarator> for SimpleDeclarator {
    fn from(value: crate::typed_ast::SimpleDeclarator) -> Self {
        Self(value.0.0)
    }
}

impl From<crate::typed_ast::ArrayDeclarator> for ArrayDeclarator {
    fn from(value: crate::typed_ast::ArrayDeclarator) -> Self {
        Self {
            ident: value.ident.0,
            len: value.len.into_iter().map(Into::into).collect(),
        }
    }
}
