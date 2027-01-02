use xidl_parser::hir;

#[cfg(test)]
mod tests;

/// Removes every interface declaration and prunes modules that become empty.
#[cfg(any(feature = "gen-typescript-rest", feature = "gen-rust-jsonrpc"))]
pub(crate) fn strip_interfaces(spec: hir::Specification) -> hir::Specification {
    hir::Specification(filter_defs(spec.0, |_| None))
}

/// Retains model declarations in their original module and interface scopes.
#[cfg(any(feature = "gen-go-rest", feature = "gen-go-jsonrpc"))]
pub(crate) fn strip_interface_operations(spec: hir::Specification) -> hir::Specification {
    hir::Specification(filter_defs(spec.0, |mut interface| {
        let hir::InterfaceDclInner::InterfaceDef(def) = &mut interface.decl else {
            return None;
        };
        let body = def.interface_body.as_mut()?;
        body.0.retain(|export| {
            matches!(
                export,
                hir::Export::TypeDcl(_) | hir::Export::ConstDcl(_) | hir::Export::ExceptDcl(_)
            )
        });
        (!body.0.is_empty()).then_some(interface)
    }))
}

fn filter_defs(
    defs: Vec<hir::Definition>,
    map_interface: fn(hir::InterfaceDcl) -> Option<hir::InterfaceDcl>,
) -> Vec<hir::Definition> {
    let mut out = Vec::new();
    for def in defs {
        match def {
            hir::Definition::InterfaceDcl(interface) => {
                if let Some(interface) = map_interface(interface) {
                    out.push(hir::Definition::InterfaceDcl(interface));
                }
            }
            hir::Definition::ModuleDcl(mut module) => {
                module.definition = filter_defs(module.definition, map_interface);
                if !module.definition.is_empty() {
                    out.push(hir::Definition::ModuleDcl(module));
                }
            }
            other => out.push(other),
        }
    }
    out
}
