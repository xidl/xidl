use std::collections::BTreeMap;
use std::ops::Range;

use crate::diagnostic::{Diagnostic, DiagnosticCode, Severity};
use crate::typed_ast::{AnnotationAppl, AnnotationBody, AnnotationDcl, AnnotationName};

use super::{
    AnnotationDefinition, AnnotationKind, BUILTIN_ANNOTATIONS, Site, arguments::Arguments,
};

#[derive(Debug, Clone)]
pub(super) struct DeclaredMember {
    pub name: String,
    pub has_default: bool,
}

#[derive(Debug, Clone)]
pub(super) struct DeclaredAnnotation {
    pub members: Vec<DeclaredMember>,
}

#[derive(Default)]
pub(super) struct Checker<'a> {
    diagnostics: Vec<Diagnostic>,
    selected: &'a [AnnotationKind],
    declared: BTreeMap<String, DeclaredAnnotation>,
    pub(super) scope: Vec<String>,
}

impl<'a> Checker<'a> {
    pub(super) fn for_annotations(selected: &'a [AnnotationKind]) -> Self {
        Self {
            selected,
            ..Self::default()
        }
    }

    pub(super) fn register_declared(&mut self, scope: &[String], dcl: &AnnotationDcl) {
        let members = dcl
            .body
            .iter()
            .filter_map(|item| match item {
                AnnotationBody::AnnotationMember(member) => Some(DeclaredMember {
                    name: member.declarator.0.0.to_ascii_lowercase(),
                    has_default: member.default.is_some(),
                }),
                AnnotationBody::EnumDcl(_)
                | AnnotationBody::ConstDcl(_)
                | AnnotationBody::TypedefDcl(_) => None,
            })
            .collect();
        let entry = DeclaredAnnotation { members };
        let mut full = scope
            .iter()
            .map(|part| part.to_ascii_lowercase())
            .collect::<Vec<_>>();
        full.push(dcl.ident.0.to_ascii_lowercase());
        self.declared.insert(full.join("::"), entry);
    }

    pub(super) fn finish(mut self) -> Vec<Diagnostic> {
        self.diagnostics
            .sort_by_key(|diagnostic| diagnostic.span.start);
        self.diagnostics
    }

    pub(super) fn annotations(&mut self, annotations: &[AnnotationAppl], site: Site) {
        let mut seen_unique = false;
        self.annotations_in_site(annotations, site, &mut seen_unique);
    }

    fn annotations_in_site(
        &mut self,
        annotations: &[AnnotationAppl],
        site: Site,
        seen_unique: &mut bool,
    ) {
        for annotation in annotations {
            self.annotation(annotation, site, seen_unique);
            self.annotations_in_site(&annotation.extra, site, seen_unique);
        }
    }

    fn annotation(&mut self, annotation: &AnnotationAppl, site: Site, seen_unique: &mut bool) {
        let span = match &annotation.span {
            Some(span) => span.clone(),
            None if !self.selected.is_empty() => 0..0,
            None => return,
        };
        let name = match &annotation.name {
            AnnotationName::Builtin(name) => name.clone(),
            AnnotationName::ScopedName(name) => Self::format_scoped_name(name),
        };
        if AnnotationDefinition::is_passthrough(&name) {
            return;
        }
        if let Some(definition) = AnnotationDefinition::lookup(&name) {
            if !self.selected.is_empty() && !self.selected.contains(&definition.kind) {
                return;
            }
            let unique = match (site, definition.kind) {
                (Site::Operation, AnnotationKind::Http) => Some("@http status on operation"),
                (Site::Union, AnnotationKind::Discriminator) => Some("@discriminator on union"),
                _ => None,
            };
            if let Some(name) = unique
                && std::mem::replace(seen_unique, true)
            {
                self.diagnostics.push(Diagnostic::error(
                    DiagnosticCode::BadAnnotationArgs,
                    span.clone(),
                    format!("duplicate {name}"),
                ));
            }
            if !definition.allows(site) {
                self.diagnostics.push(Diagnostic::error(
                    DiagnosticCode::MisplacedAnnotation,
                    span.clone(),
                    format!("@{name} is not allowed on {site:?}"),
                ));
            }
            if let Err(reason) = definition.check_arguments(annotation, site) {
                self.diagnostics.push(Diagnostic::error(
                    DiagnosticCode::BadAnnotationArgs,
                    span,
                    format!("@{name}: {reason}"),
                ));
            }
            return;
        }
        if !self.selected.is_empty() {
            return;
        }
        if let Some(declared) = self.declared_annotation(&name) {
            if let Err(reason) = Arguments::check_declared(annotation, &declared.members) {
                self.diagnostics.push(Diagnostic::error(
                    DiagnosticCode::BadAnnotationArgs,
                    span,
                    format!("@{name}: {reason}"),
                ));
            }
            return;
        }
        self.unknown(name, span);
    }

    fn format_scoped_name(name: &crate::typed_ast::ScopedName) -> String {
        fn collect<'b>(parts: &mut Vec<&'b str>, value: &'b crate::typed_ast::ScopedName) {
            if let Some(parent) = &value.scoped_name {
                collect(parts, parent);
            }
            parts.push(&value.identifier.0);
        }
        let is_root = name.node_text.starts_with("::");
        let mut parts = Vec::new();
        collect(&mut parts, name);
        format!("{}{}", if is_root { "::" } else { "" }, parts.join("::"))
    }

    fn declared_annotation(&self, name: &str) -> Option<&DeclaredAnnotation> {
        let is_root = name.starts_with("::");
        let path = name
            .trim_start_matches("::")
            .split("::")
            .map(str::to_ascii_lowercase)
            .collect::<Vec<_>>();
        if path.is_empty() {
            return None;
        }
        if is_root {
            return self.declared.get(&path.join("::"));
        }
        for depth in (0..=self.scope.len()).rev() {
            let mut qualified = self.scope[..depth]
                .iter()
                .map(|part| part.to_ascii_lowercase())
                .collect::<Vec<_>>();
            qualified.extend(path.iter().cloned());
            if let Some(declared) = self.declared.get(&qualified.join("::")) {
                return Some(declared);
            }
        }
        None
    }

    fn unknown(&mut self, name: String, span: Range<usize>) {
        let lowered = name.to_ascii_lowercase();
        let suggestion = BUILTIN_ANNOTATIONS
            .iter()
            .filter(|entry| entry.name.len().abs_diff(lowered.len()) <= 2)
            .map(|entry| (strsim::levenshtein(&lowered, entry.name), entry.name))
            .filter(|(distance, _)| *distance <= 2)
            .min()
            .map(|(_, name)| name.to_string());
        let (code, severity) = if suggestion.is_some() {
            (DiagnosticCode::MisspelledAnnotation, Severity::Error)
        } else {
            (DiagnosticCode::UnknownAnnotation, Severity::Warning)
        };
        self.diagnostics.push(Diagnostic {
            code,
            severity,
            span,
            message: format!("unknown annotation `@{name}`"),
            suggestion,
            location: None,
        });
    }
}
