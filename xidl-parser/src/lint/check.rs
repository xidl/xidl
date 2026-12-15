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
pub(super) struct Checker {
    diagnostics: Vec<Diagnostic>,
    selected: Option<AnnotationKind>,
    declared: BTreeMap<String, DeclaredAnnotation>,
    pub(super) scope: Vec<String>,
}

impl Checker {
    pub(super) fn for_annotation(kind: AnnotationKind) -> Self {
        Self {
            selected: Some(kind),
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
        let mut seen_http = false;
        self.annotations_in_site(annotations, site, &mut seen_http);
    }

    fn annotations_in_site(
        &mut self,
        annotations: &[AnnotationAppl],
        site: Site,
        seen_http: &mut bool,
    ) {
        for annotation in annotations {
            self.annotation(annotation, site, seen_http);
            self.annotations_in_site(&annotation.extra, site, seen_http);
        }
    }

    fn annotation(&mut self, annotation: &AnnotationAppl, site: Site, seen_http: &mut bool) {
        let span = match &annotation.span {
            Some(span) => span.clone(),
            None if self.selected.is_some() => 0..0,
            None => return,
        };
        let name = match &annotation.name {
            AnnotationName::Builtin(name) => name.clone(),
            AnnotationName::ScopedName(name) => {
                let name: crate::hir::ScopedName = name.clone().into();
                format!(
                    "{}{}",
                    if name.is_root { "::" } else { "" },
                    name.name.join("::")
                )
            }
        };
        if AnnotationDefinition::is_passthrough(&name) {
            return;
        }
        if let Some(definition) = AnnotationDefinition::lookup(&name) {
            if self.selected.is_some_and(|kind| kind != definition.kind) {
                return;
            }
            if site == Site::Operation
                && definition.kind == AnnotationKind::Http
                && std::mem::replace(seen_http, true)
            {
                self.diagnostics.push(Diagnostic::error(
                    DiagnosticCode::BadAnnotationArgs,
                    span.clone(),
                    "duplicate @http status on operation".to_string(),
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
        if self.selected.is_some() {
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
