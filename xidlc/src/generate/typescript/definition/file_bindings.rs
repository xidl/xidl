//! File-level bindings needed by the TypeScript model and its Zod schemas.

use xidl_parser::hir;
use xidl_parser::semantic::wire_shape::UnionLayout;

/// Root namespace imports and helpers for one generated unit.
#[derive(Default)]
pub(super) struct FileBindings {
    pub(super) types_root: bool,
    pub(super) zod_root: bool,
    pub(super) has_internal_tag: bool,
}

impl FileBindings {
    /// Inspects only declarations emitted by the model renderer.
    pub(super) fn collect(spec: &hir::Specification) -> Self {
        let mut bindings = Self::default();
        bindings.definitions(&spec.0);
        bindings
    }

    fn definitions(&mut self, definitions: &[hir::Definition]) {
        for definition in definitions {
            match definition {
                hir::Definition::ModuleDcl(module) => self.definitions(&module.definition),
                hir::Definition::TypeDcl(ty) => self.type_dcl(ty),
                hir::Definition::ConstrTypeDcl(constr) => self.constr(constr, false),
                hir::Definition::ExceptDcl(except) => self.members(&except.member),
                _ => {}
            }
        }
    }

    fn type_dcl(&mut self, ty: &hir::TypeDcl) {
        match ty {
            hir::TypeDcl::ConstrTypeDcl(constr) => self.constr(constr, false),
            hir::TypeDcl::TypedefDcl(alias) => match &alias.ty {
                hir::TypedefType::TypeSpec(ty) => self.reference(Self::ty(ty)),
                hir::TypedefType::ConstrTypeDcl(constr) => self.constr(constr, true),
            },
            hir::TypeDcl::NativeDcl(_) => {}
        }
    }

    fn constr(&mut self, constr: &hir::ConstrTypeDcl, inline: bool) {
        match constr {
            hir::ConstrTypeDcl::StructDcl(value) => {
                self.members(&value.member);
                self.types_root |= value.parent.iter().any(|name| name.is_root);
                let inherited = value
                    .inherited
                    .iter()
                    .filter(|member| !hir::is_skipped(&member.annotations))
                    .any(|member| Self::ty(&member.ty));
                self.zod_root |= inherited;
                self.types_root |= inline && inherited;
            }
            hir::ConstrTypeDcl::UnionDef(value) => {
                self.has_internal_tag |=
                    matches!(value.wire_layout(), UnionLayout::Internal { .. });
                for case in &value.case {
                    match &case.element.ty {
                        hir::ElementSpecTy::TypeSpec(ty) => self.reference(Self::ty(ty)),
                        hir::ElementSpecTy::ConstrTypeDcl(constr) => self.constr(constr, true),
                    }
                }
            }
            _ => {}
        }
    }

    fn members(&mut self, members: &[hir::Member]) {
        self.reference(
            members
                .iter()
                .filter(|member| !hir::is_skipped(&member.annotations))
                .any(|member| Self::ty(&member.ty)),
        );
    }

    fn reference(&mut self, rooted: bool) {
        self.types_root |= rooted;
        self.zod_root |= rooted;
    }

    fn ty(ty: &hir::TypeSpec) -> bool {
        match ty {
            hir::TypeSpec::ScopedName(name) => name.is_root,
            hir::TypeSpec::SequenceType(sequence) => Self::ty(&sequence.ty),
            hir::TypeSpec::MapType(map) => Self::ty(&map.key) || Self::ty(&map.value),
            hir::TypeSpec::TemplateType(template) => template.args.iter().any(Self::ty),
            _ => false,
        }
    }
}
