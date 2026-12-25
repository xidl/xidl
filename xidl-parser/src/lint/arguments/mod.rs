mod check;
mod expr;

use std::collections::BTreeMap;

use crate::annotations::{DeprecatedTimestamp, RawArguments};
use crate::typed_ast as ast;

use expr::AstExpr;

pub(super) struct Arguments {
    pub(super) values: BTreeMap<String, String>,
    pub(super) positional: usize,
    pub(super) named: usize,
    strings_only: bool,
}

impl Arguments {
    pub(super) fn read(annotation: &ast::AnnotationAppl) -> Result<Self, String> {
        let mut result = Self {
            values: BTreeMap::new(),
            positional: 0,
            named: 0,
            strings_only: true,
        };
        match &annotation.params {
            None => {}
            Some(ast::AnnotationParams::Params(params)) => {
                for param in params {
                    let (key, expression) = match param {
                        ast::AnnotationApplParam::Positional(expr) => {
                            result.positional += 1;
                            ("value".to_string(), expr)
                        }
                        ast::AnnotationApplParam::Named { ident, value } => {
                            result.named += 1;
                            (ident.0.to_ascii_lowercase(), value)
                        }
                    };
                    result.strings_only &= AstExpr::is_string_literal(expression);
                    let value = AstExpr::scalar_value(expression);
                    if result.values.insert(key.clone(), value).is_some()
                        && (key != "value" || result.named > 0)
                    {
                        return Err(format!("duplicate annotation argument `{key}`"));
                    }
                }
            }
            Some(ast::AnnotationParams::Raw(raw)) => {
                let raw = RawArguments::without_comments(raw);
                for part in RawArguments::split(&raw, ',') {
                    let pair = RawArguments::split(part, '=');
                    let (key, value) = match pair.as_slice() {
                        [value] => {
                            result.positional += 1;
                            ("value", *value)
                        }
                        [key, value] => {
                            result.named += 1;
                            (*key, *value)
                        }
                        _ => return Err("invalid annotation argument".to_string()),
                    };
                    result.strings_only &=
                        value.starts_with('"') && value.ends_with('"') && value.len() >= 2;
                    let value = RawArguments::unquote_unescape(value);
                    let key = key.to_ascii_lowercase();
                    if result.values.insert(key.clone(), value).is_some()
                        && (key != "value" || result.named > 0)
                    {
                        return Err(format!("duplicate annotation argument `{key}`"));
                    }
                }
            }
        }
        if result.named > 0 && result.positional > 0 {
            return Err("cannot mix named and positional annotation arguments".to_string());
        }
        Ok(result)
    }

    pub(super) fn keys(&self, required: &[&str], optional: &[&str]) -> Result<(), String> {
        for key in required {
            if !self.values.contains_key(*key) {
                return Err(format!("requires `{key}`"));
            }
        }
        for key in self.values.keys() {
            if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
                return Err(format!("unknown argument `{key}`"));
            }
        }
        Ok(())
    }

    pub(super) fn single(&self, aliases: &[&str], optional: bool) -> Result<(), String> {
        if optional && self.values.is_empty() {
            return Ok(());
        }
        if self.values.len() != 1 || self.positional > 1 {
            return Err("requires exactly one value".to_string());
        }
        if self
            .values
            .keys()
            .all(|key| key == "value" || aliases.contains(&key.as_str()))
        {
            Ok(())
        } else {
            Err(format!(
                "expected a value or one of: {}",
                aliases.join(", ")
            ))
        }
    }

    pub(super) fn location(&self) -> Result<(), String> {
        self.keys(&["in", "name"], &[])?;
        let location = self.values.get("in").map(String::as_str).unwrap_or("");
        if !["header", "query", "cookie"]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(location))
        {
            return Err("`in` must be header, query or cookie".to_string());
        }
        if self.values.get("name").is_none_or(|name| name.is_empty()) {
            return Err("requires a non-empty `name`".to_string());
        }
        Ok(())
    }

    pub(super) fn strings(&self) -> Result<(), String> {
        if self.strings_only {
            Ok(())
        } else {
            Err("requires string literal arguments".to_string())
        }
    }

    pub(super) fn check_deprecated(&self) -> Result<(), String> {
        if self.positional > 0 {
            self.single(&[], false)?;
        } else {
            self.keys(&[], &["since", "after"])?;
        }
        let mut since = None;
        let mut after = None;
        if let Some(value) = self.values.get("value") {
            since =
                Some(DeprecatedTimestamp::normalize(value, false).map_err(|err| err.to_string())?);
        }
        if let Some(value) = self.values.get("since") {
            since =
                Some(DeprecatedTimestamp::normalize(value, false).map_err(|err| err.to_string())?);
        }
        if let Some(value) = self.values.get("after") {
            after =
                Some(DeprecatedTimestamp::normalize(value, true).map_err(|err| err.to_string())?);
        }
        if let (Some(since), Some(after)) = (&since, &after) {
            DeprecatedTimestamp::validate_range(since, after).map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    pub(in crate::lint) fn check_declared(
        annotation: &ast::AnnotationAppl,
        members: &[crate::lint::check::DeclaredMember],
    ) -> Result<(), String> {
        let args = Self::read(annotation)?;
        if members.is_empty() {
            return args.keys(&[], &[]);
        }
        if members.len() == 1 {
            let member = &members[0];
            return args.single(&[member.name.as_str()], member.has_default);
        }
        if args.positional > 0 {
            if args.positional > members.len() {
                return Err(format!(
                    "expected at most {} arguments, got {}",
                    members.len(),
                    args.positional
                ));
            }
            let required_count = members.iter().filter(|member| !member.has_default).count();
            if args.positional < required_count {
                return Err(format!(
                    "requires at least {required_count} arguments, got {}",
                    args.positional
                ));
            }
            return Ok(());
        }
        let required: Vec<&str> = members
            .iter()
            .filter(|member| !member.has_default)
            .map(|member| member.name.as_str())
            .collect();
        let optional: Vec<&str> = members
            .iter()
            .filter(|member| member.has_default)
            .map(|member| member.name.as_str())
            .collect();
        args.keys(&required, &optional)
    }
}
