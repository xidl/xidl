//! Shared REST declaration traversal used by projection and diagnostics.

use crate::hir;

/// Joins a module path and an identifier using IDL's `::` separator.
pub(super) fn join_path(module_path: &[String], ident: &str) -> String {
    module_path
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(ident))
        .collect::<Vec<_>>()
        .join("::")
}

/// Visits every non-module definition with its enclosing module path.
pub(super) fn visit_definitions<E>(
    definitions: &[hir::Definition],
    module_path: &mut Vec<String>,
    visit: &mut impl FnMut(&hir::Definition, &[String]) -> Result<(), E>,
) -> Result<(), E> {
    for definition in definitions {
        if let hir::Definition::ModuleDcl(module) = definition {
            module_path.push(module.ident.clone());
            let result = visit_definitions(&module.definition, module_path, visit);
            module_path.pop();
            result?;
        } else {
            visit(definition, module_path)?;
        }
    }
    Ok(())
}

/// One operation or attribute exported by an interface body.
pub(super) enum ExportRef<'a> {
    /// An interface operation.
    Operation(&'a hir::OpDcl),
    /// An interface attribute.
    Attribute(&'a hir::AttrDcl),
}

/// Visits each operation and attribute exported by an interface body.
pub(super) fn visit_exports<E>(
    definition: &hir::InterfaceDef,
    visit: &mut impl FnMut(ExportRef<'_>) -> Result<(), E>,
) -> Result<(), E> {
    let Some(body) = &definition.interface_body else {
        return Ok(());
    };
    for export in &body.0 {
        match export {
            hir::Export::OpDcl(operation) => visit(ExportRef::Operation(operation))?,
            hir::Export::AttrDcl(attribute) => visit(ExportRef::Attribute(attribute))?,
            _ => {}
        }
    }
    Ok(())
}
