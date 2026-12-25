use crate::lint::{AnnotationDefinition, AnnotationKind, ArgumentShape, Site};
use crate::typed_ast as ast;

use super::Arguments;
use super::expr::AstExpr;

impl AnnotationDefinition {
    pub(in crate::lint) fn check_arguments(
        &self,
        annotation: &ast::AnnotationAppl,
        site: Site,
    ) -> Result<(), String> {
        let args = Arguments::read(annotation)?;
        if self.kind == AnnotationKind::Webhooks && !args.values.is_empty() {
            return Err(
                "takes no arguments; declare body and headers on the HTTP operation, and handle signatures in the application"
                    .to_string(),
            );
        }
        match self.arguments {
            ArgumentShape::Marker => args.keys(&[], &[]),
            ArgumentShape::Value => args.single(&[], false),
            ArgumentShape::OptionalValue => args.single(&[], true),
            ArgumentShape::String(aliases) => {
                args.single(aliases, false)?;
                args.strings()?;
                if self.kind == AnnotationKind::Discriminator
                    && args.values.values().any(|name| name.trim().is_empty())
                {
                    return Err("requires a nonempty member name".into());
                }
                Ok(())
            }
            ArgumentShape::OptionalString(aliases) => {
                args.single(aliases, true)?;
                args.strings()
            }
            ArgumentShape::Named { required, optional } => args.keys(required, optional),
            ArgumentShape::Version if annotation.params.is_none() => Ok(()),
            ArgumentShape::Version | ArgumentShape::ApiKey => {
                args.location()?;
                args.strings()
            }
            ArgumentShape::Http if matches!(site, Site::Operation | Site::Exception) => {
                args.single(&["status"], false)
            }
            ArgumentShape::Http => args.keys(&[], &[]),
            ArgumentShape::Values if annotation.params.is_some() => Ok(()),
            ArgumentShape::Values => Err("requires at least one value".to_string()),
            ArgumentShape::Cors => {
                if args.named > 0 {
                    return Err("requires positional origin strings".to_string());
                }
                args.strings()
            }
            ArgumentShape::Deprecated => args.check_deprecated(),
            ArgumentShape::Lifecycle => match &annotation.params {
                Some(ast::AnnotationParams::Params(params))
                    if matches!(
                        params.as_slice(),
                        [ast::AnnotationApplParam::Positional(expr)] if AstExpr::is_scoped_name(expr)
                    ) =>
                {
                    Ok(())
                }
                _ => Err(
                    "requires one scoped version reference, for example `Versions::v2`".to_string(),
                ),
            },
            ArgumentShape::Grammar if annotation.builtin.is_some() => Ok(()),
            ArgumentShape::Grammar => {
                Err("arguments do not match the built-in IDL grammar".to_string())
            }
        }
    }
}
