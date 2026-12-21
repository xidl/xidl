mod annotation;
mod annotation_builtin;
mod annotation_dcl;
pub(crate) mod builtin;
mod compound;
mod const_dcl;
mod constraints;
mod declarations;
mod declarator;
mod enum_dcl;
mod exception_dcl;
mod expr;
mod include;
mod integer;
mod interface;
mod pragma;
pub mod printer;
mod references;
mod scoped_name;
mod spec;
mod struct_dcl;
mod type_dcl;
mod types;
mod version;

pub(crate) use annotation::trim_annotation_quotes;
pub use annotation::*;
pub use annotation_dcl::*;
pub use compound::*;
pub use const_dcl::*;
pub use constraints::*;
pub(crate) use declarations::Declaration;
pub use declarations::{DeclarationKind, DeclarationNames};
pub use declarator::*;
pub use enum_dcl::*;
pub use exception_dcl::*;
pub use expr::*;
pub(crate) use include::{NoopVersionedIncludes, VersionedIncludeExpander};
pub use integer::*;
pub use interface::*;
pub use pragma::*;
pub use references::VisitScopedNames;
pub use scoped_name::*;
pub use struct_dcl::*;
pub use type_dcl::*;
pub use types::*;
pub use version::VersionDef;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Specification(pub Vec<Definition>);

pub type ParserProperties = HashMap<String, Value>;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Definition {
    ModuleDcl(ModuleDcl),
    Pragma(Pragma),
    ConstrTypeDcl(ConstrTypeDcl),
    TypeDcl(TypeDcl),
    ConstDcl(ConstDcl),
    ExceptDcl(ExceptDcl),
    InterfaceDcl(InterfaceDcl),
    AnnotationDcl(AnnotationDcl),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ModuleDcl {
    pub annotations: Vec<Annotation>,
    pub ident: String,
    pub definition: Vec<Definition>,
}
