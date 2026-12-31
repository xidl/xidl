use super::super::model::MethodModel;
use super::super::types::{RestZodSchema, RestZodScope};
use super::helpers::only_direct_return;
use xidl_parser::{hir, rest_hir::HttpOperation};

impl MethodModel {
    pub(super) fn response_value_schema(
        op: &HttpOperation,
        module_path: &[String],
    ) -> Option<RestZodSchema> {
        let ty = op.signature.return_type.as_ref()?;
        (only_direct_return(op)
            && matches!(
                ty,
                hir::TypeSpec::SequenceType(_) | hir::TypeSpec::MapType(_)
            ))
        .then(|| RestZodScope::new(module_path, "ifaceSchemas.models").strict(ty, None))
    }
}
