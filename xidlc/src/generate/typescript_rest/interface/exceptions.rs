use super::super::model::{TsExceptionFieldContext, TsExceptionMemberContext, TsRaisesContext};
use super::super::types::{RestNames, RestZodSchema};
use xidl_parser::hir;
use xidl_parser::rest_hir::HttpOperation;

impl TsRaisesContext {
    /// Pairs each `raises(...)` ref with its projected exception for the
    /// typescript-rest templates.
    pub(super) fn for_operation(
        op: &HttpOperation,
        exceptions: &[xidl_parser::rest_hir::HttpException],
        aliases: &super::text_aliases::TextAliases,
    ) -> Vec<TsRaisesContext> {
        op.meta
            .raises
            .iter()
            .filter_map(|refer| {
                let exception = exceptions
                    .iter()
                    .find(|e| e.ident == refer.ident && e.module_path == refer.module_path)?;
                let member =
                    |m: &xidl_parser::rest_hir::HttpExceptionMember| TsExceptionMemberContext {
                        schema: RestZodSchema::strict(
                            &m.ty,
                            &exception.module_path,
                            "ifaceSchemas.models",
                        ),
                        item_is_string: {
                            let expanded = aliases.expand(&m.ty, &exception.module_path);
                            let item = match &expanded {
                                hir::TypeSpec::SequenceType(sequence) if m.is_multi => {
                                    sequence.ty.as_ref()
                                }
                                ty => ty,
                            };
                            aliases.is_text(item, &exception.module_path)
                        },
                        field: m.field.clone(),
                        wire_name: m.wire_name.clone(),
                        ty: RestNames::client_ts_type(&m.ty, &exception.module_path),
                        is_multi: m.is_multi,
                        optional: m.optional,
                    };
                let field =
                    |f: &xidl_parser::rest_hir::HttpExceptionField| TsExceptionFieldContext {
                        schema: RestZodSchema::strict(
                            &f.ty,
                            &exception.module_path,
                            "ifaceSchemas.models",
                        ),
                        field: f.field.clone(),
                        optional: f.optional,
                        wire_name: f.wire_name.clone(),
                        ty: RestNames::client_ts_type(&f.ty, &exception.module_path),
                    };
                Some(TsRaisesContext {
                    ident: format!(
                        "$xidlErrors.{}",
                        TsRaisesContext::error_ident(exception, exceptions)
                    ),
                    status: exception.status,
                    has_body: !exception.body.is_empty(),
                    headers: exception.headers.iter().map(member).collect(),
                    cookies: exception.cookies.iter().map(member).collect(),
                    body: exception.body.iter().map(field).collect(),
                })
            })
            .collect()
    }
}
