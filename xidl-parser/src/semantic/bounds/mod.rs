//! Resolve scalar and collection bounds before targets consume the shared HIR.

use super::constants::{IntegerConstants, IntegerImports};
use crate::diagnostic::{Diagnostic, DiagnosticBag, DiagnosticCode};
use crate::error::{ParseError, ParserResult};
use crate::hir;

/// Normalizes scalar contracts, array sizes and collection lengths in shared HIR.
pub(crate) struct ContractBounds<'a> {
    constants: IntegerConstants,
    bag: &'a mut DiagnosticBag,
}

impl ContractBounds<'_> {
    /// Computes bounds in the selected projection before inheritance copies them.
    pub(crate) fn normalize(
        spec: &mut hir::Specification,
        imports: &IntegerImports,
    ) -> ParserResult<()> {
        let mut bag = DiagnosticBag::new();
        let mut dimensions = ContractBounds {
            constants: IntegerConstants::with_imports(spec, imports),
            bag: &mut bag,
        };
        dimensions.definitions(&mut spec.0, &[]);
        ParseError::check_diagnostics(&bag)
    }

    /// Collects invalid field constraints and collection bounds into `bag`.
    pub(crate) fn collect_diagnostics(
        spec: &hir::Specification,
        imports: &IntegerImports,
        bag: &mut DiagnosticBag,
    ) {
        let mut copy = spec.clone();
        let mut dimensions = ContractBounds {
            constants: IntegerConstants::with_imports(&copy, imports),
            bag,
        };
        dimensions.definitions(&mut copy.0, &[]);
    }

    fn definitions(&mut self, definitions: &mut [hir::Definition], scope: &[String]) {
        for definition in definitions {
            match definition {
                hir::Definition::ModuleDcl(module) => {
                    let mut nested = scope.to_vec();
                    nested.push(module.ident.clone());
                    self.definitions(&mut module.definition, &nested);
                }
                hir::Definition::TypeDcl(decl) => self.type_decl(decl, scope),
                hir::Definition::ConstrTypeDcl(constr) => self.constructed(constr, scope),
                hir::Definition::ExceptDcl(except) => {
                    self.members(&mut except.member, scope, &except.ident);
                }
                hir::Definition::InterfaceDcl(interface) => {
                    if let hir::InterfaceDclInner::InterfaceDef(def) = &mut interface.decl
                        && let Some(body) = &mut def.interface_body
                    {
                        let mut nested = scope.to_vec();
                        nested.push(def.header.ident.clone());
                        self.exports(&mut body.0, &nested);
                    }
                }
                hir::Definition::ConstDcl(constant) => self.const_type(&mut constant.ty, scope),
                hir::Definition::Pragma(_) | hir::Definition::AnnotationDcl(_) => {}
            }
        }
    }

    fn exports(&mut self, exports: &mut [hir::Export], scope: &[String]) {
        for export in exports {
            match export {
                hir::Export::TypeDcl(decl) => self.type_decl(decl, scope),
                hir::Export::ExceptDcl(except) => {
                    self.members(&mut except.member, scope, &except.ident);
                }
                hir::Export::OpDcl(op) => {
                    if let hir::OpTypeSpec::TypeSpec(ty) = &mut op.ty {
                        self.type_spec(ty, scope);
                    }
                    if let Some(params) = &mut op.parameter {
                        for param in &mut params.0 {
                            self.type_spec(&mut param.ty, scope);
                            if let Some(field) = &mut param.constraints {
                                self.field(
                                    field,
                                    Some(&param.ty),
                                    (scope, &op.ident, &param.declarator.0),
                                );
                            }
                        }
                    }
                }
                hir::Export::AttrDcl(attr) => match &mut attr.decl {
                    hir::AttrDclInner::ReadonlyAttrSpec(value) => {
                        self.type_spec(&mut value.ty, scope)
                    }
                    hir::AttrDclInner::AttrSpec(value) => self.type_spec(&mut value.ty, scope),
                },
                hir::Export::ConstDcl(constant) => self.const_type(&mut constant.ty, scope),
            }
        }
    }

    fn type_decl(&mut self, decl: &mut hir::TypeDcl, scope: &[String]) {
        match decl {
            hir::TypeDcl::ConstrTypeDcl(constr) => self.constructed(constr, scope),
            hir::TypeDcl::TypedefDcl(alias) => {
                match &mut alias.ty {
                    hir::TypedefType::ConstrTypeDcl(constr) => self.constructed(constr, scope),
                    hir::TypedefType::TypeSpec(ty) => self.type_spec(ty, scope),
                }
                for decl in &mut alias.decl {
                    self.declarator(decl, scope, "");
                }
            }
            hir::TypeDcl::NativeDcl(_) => {}
        }
    }

    fn constructed(&mut self, constr: &mut hir::ConstrTypeDcl, scope: &[String]) {
        match constr {
            hir::ConstrTypeDcl::StructDcl(def) => {
                self.members(&mut def.member, scope, &def.ident);
                self.members(&mut def.inherited, scope, &def.ident);
            }
            hir::ConstrTypeDcl::UnionDef(union) => {
                for case in &mut union.case {
                    match &mut case.element.ty {
                        hir::ElementSpecTy::ConstrTypeDcl(constr) => {
                            self.constructed(constr, scope)
                        }
                        hir::ElementSpecTy::TypeSpec(ty) => self.type_spec(ty, scope),
                    }
                    self.declarator(&mut case.element.value, scope, &union.ident);
                    if let Some(field) = &mut case.element.constraints {
                        let ty = match (&case.element.ty, &case.element.value) {
                            (
                                hir::ElementSpecTy::TypeSpec(ty),
                                hir::Declarator::SimpleDeclarator(_),
                            ) => Some(ty),
                            _ => None,
                        };
                        self.field(field, ty, (scope, &union.ident, case.element.value.name()));
                    }
                }
            }
            _ => {}
        }
    }

    fn members(&mut self, members: &mut [hir::Member], scope: &[String], owner: &str) {
        for member in members {
            self.type_spec(&mut member.ty, scope);
            if let Some(field) = &mut member.constraints
                && let Some(first) = member.ident.first()
            {
                let array = member
                    .ident
                    .iter()
                    .find(|d| matches!(d, hir::Declarator::ArrayDeclarator(_)));
                let ty = array.is_none().then_some(&member.ty);
                self.field(field, ty, (scope, owner, array.unwrap_or(first).name()));
            }
            for decl in &mut member.ident {
                self.declarator(decl, scope, owner);
            }
        }
    }

    fn field(
        &mut self,
        field: &mut hir::FieldConstraints,
        ty: Option<&hir::TypeSpec>,
        (scope, owner, name): (&[String], &str, &str),
    ) {
        let result = match ty {
            Some(ty) => self.constants.constrain(field, ty, scope),
            None => Err(crate::error::ParseError::Message(
                "@range/@min/@max/@default require a scalar field".into(),
            )),
        };
        if let Err(error) = result {
            let location = scope
                .iter()
                .map(String::as_str)
                .chain([owner, name])
                .collect::<Vec<_>>()
                .join("::");
            self.bag.push(Diagnostic::error(
                DiagnosticCode::SemanticError,
                0..0,
                format!("field '{location}': {error}"),
            ));
        }
    }

    fn const_type(&mut self, ty: &mut hir::ConstType, scope: &[String]) {
        match ty {
            hir::ConstType::StringType(string) => {
                if let Some(bound) = &mut string.bound {
                    self.bound(bound, scope, "string bound");
                }
            }
            hir::ConstType::WideStringType(string) => {
                if let Some(bound) = &mut string.bound {
                    self.bound(bound, scope, "wstring bound");
                }
            }
            hir::ConstType::SequenceType(sequence) => {
                if let Some(bound) = &mut sequence.len {
                    self.bound(bound, scope, "sequence bound");
                }
                self.type_spec(&mut sequence.ty, scope);
            }
            _ => {}
        }
    }

    fn type_spec(&mut self, ty: &mut hir::TypeSpec, scope: &[String]) {
        match ty {
            hir::TypeSpec::SequenceType(sequence) => {
                if let Some(bound) = &mut sequence.len {
                    self.bound(bound, scope, "sequence bound");
                }
                self.type_spec(&mut sequence.ty, scope);
            }
            hir::TypeSpec::MapType(map) => {
                if let Some(bound) = &mut map.len {
                    self.bound(bound, scope, "map bound");
                }
                self.type_spec(&mut map.key, scope);
                self.type_spec(&mut map.value, scope);
            }
            hir::TypeSpec::StringType(string) => {
                if let Some(bound) = &mut string.bound {
                    self.bound(bound, scope, "string bound");
                }
            }
            hir::TypeSpec::WideStringType(string) => {
                if let Some(bound) = &mut string.bound {
                    self.bound(bound, scope, "wstring bound");
                }
            }
            hir::TypeSpec::TemplateType(template) => {
                for arg in &mut template.args {
                    self.type_spec(arg, scope);
                }
            }
            _ => {}
        }
    }

    fn bound(&mut self, bound: &mut hir::PositiveIntConst, scope: &[String], contract: &str) {
        let size = match self.constants.dimension(&bound.0, scope) {
            Ok(size) => size,
            Err(error) => {
                self.bag.push(Diagnostic::error(
                    DiagnosticCode::SemanticError,
                    0..0,
                    format!("{contract}: {error}"),
                ));
                return;
            }
        };
        if size <= 0 {
            self.bag.push(Diagnostic::error(
                DiagnosticCode::SemanticError,
                0..0,
                format!("{contract} must be positive, got {size}"),
            ));
            return;
        }
        bound.0 = hir::ConstExpr::Literal(hir::Literal::IntegerLiteral(hir::IntegerLiteral(
            size.to_string(),
        )));
    }

    fn declarator(&mut self, decl: &mut hir::Declarator, scope: &[String], owner: &str) {
        let hir::Declarator::ArrayDeclarator(array) = decl else {
            return;
        };
        let location = scope
            .iter()
            .map(String::as_str)
            .chain([owner, array.ident.as_str()])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("::");
        for length in &mut array.len {
            self.bound(length, scope, &format!("array dimension for '{location}'"));
        }
    }
}

#[cfg(test)]
mod tests;
