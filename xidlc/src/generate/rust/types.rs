//! Map model types using the selected target runtime's collection primitives.

use super::{RustRenderScope, RustRenderer, RustScopedNameResolver, util};
use crate::error::{IdlcError, IdlcResult};
use crate::generate::utils::positive_bound;
use serde::Serialize;
use xidl_parser::hir;

/// An IDL collection's corresponding Rust container family.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CollectionKind {
    Sequence,
    Map,
}

impl RustRenderer {
    /// Selects the runtime crate providing JSON values and bounded model containers.
    pub fn with_runtime(mut self, runtime: impl Into<String>) -> Self {
        let runtime = runtime.into();
        self.runtime = Some(runtime.clone());
        self.bounded_runtime = runtime;
        self
    }

    /// Renders one type, resolving scoped names through `resolver`.
    pub(crate) fn type_name_with_resolver(
        &self,
        ty: &hir::TypeSpec,
        resolver: &dyn RustScopedNameResolver,
    ) -> IdlcResult<String> {
        match ty {
            hir::TypeSpec::IntegerType(value) => Ok(util::rust_integer_type(value)),
            hir::TypeSpec::FloatingPtType | hir::TypeSpec::FixedPtType(_) => Ok("f64".to_string()),
            hir::TypeSpec::CharType | hir::TypeSpec::WideCharType => Ok("char".to_string()),
            hir::TypeSpec::Boolean => Ok("bool".to_string()),
            hir::TypeSpec::StringType(value) => self.string_type(value.bound.as_ref()),
            hir::TypeSpec::WideStringType(value) => self.string_type(value.bound.as_ref()),
            hir::TypeSpec::SequenceType(value) => self.collection_type(
                CollectionKind::Sequence,
                &[self.type_name_with_resolver(&value.ty, resolver)?],
                value.len.as_ref(),
            ),
            hir::TypeSpec::MapType(value) => self.collection_type(
                CollectionKind::Map,
                &[
                    self.type_name_with_resolver(&value.key, resolver)?,
                    self.type_name_with_resolver(&value.value, resolver)?,
                ],
                value.len.as_ref(),
            ),
            hir::TypeSpec::TemplateType(value) => Ok(format!(
                "{}<{}>",
                util::rust_ident(&value.ident),
                value
                    .args
                    .iter()
                    .map(|ty| self.type_name_with_resolver(ty, resolver))
                    .collect::<IdlcResult<Vec<_>>>()?
                    .join(", "),
            )),
            hir::TypeSpec::AnyType | hir::TypeSpec::ObjectType | hir::TypeSpec::ValueBaseType => {
                self.render_template(
                    "json_value.rs.j2",
                    &serde_json::json!({ "runtime": self.runtime }),
                )
            }
            hir::TypeSpec::ScopedName(value) => Ok(resolver.resolve_type(value)),
        }
    }

    /// Wraps a base type in its exact fixed-array dimensions using `scope`.
    pub(crate) fn declared_type_in_scope(
        &self,
        ty: &hir::TypeSpec,
        decl: &hir::Declarator,
        scope: RustRenderScope<'_>,
    ) -> IdlcResult<String> {
        Ok(util::array_type(
            &self.type_name_with_resolver(ty, scope.resolver)?,
            &util::declarator_dims_with_resolver(decl, scope.resolver),
        ))
    }

    /// Renders a string type with its normalized Unicode scalar value limit.
    pub(crate) fn string_type(&self, bound: Option<&hir::PositiveIntConst>) -> IdlcResult<String> {
        let maximum = Self::normalized_bound(bound, "string")?;
        self.render_template(
            "string.rs.j2",
            &serde_json::json!({
                "maximum": maximum,
                "runtime": self.bounded_runtime,
            }),
        )
    }

    /// Renders a collection using already mapped elements and normalized bounds.
    pub(crate) fn collection_type(
        &self,
        kind: CollectionKind,
        elements: &[String],
        bound: Option<&hir::PositiveIntConst>,
    ) -> IdlcResult<String> {
        let maximum = Self::normalized_bound(bound, "collection")?;
        self.render_template(
            "collection.rs.j2",
            &serde_json::json!({
                "kind": kind,
                "elements": elements,
                "maximum": maximum,
                "runtime": self.bounded_runtime,
            }),
        )
    }

    fn normalized_bound(
        bound: Option<&hir::PositiveIntConst>,
        kind: &str,
    ) -> IdlcResult<Option<i64>> {
        bound
            .map(|bound| {
                positive_bound(Some(bound)).ok_or_else(|| {
                    IdlcError::rpc(format!(
                        "Rust {kind} bound must be normalized before rendering"
                    ))
                })
            })
            .transpose()
    }
}
