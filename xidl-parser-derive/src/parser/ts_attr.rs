use syn::LitStr;

/// Parsed `#[ts(...)]` flags shared by structs, fields, and variants.
#[derive(Debug, Default)]
pub(crate) struct TsAttrs {
    pub(crate) id: Option<String>,
    pub(crate) text: bool,
    pub(crate) transparent: bool,
    pub(crate) mark: bool,
}

/// Parses every `#[ts(...)]` attribute attached to one item.
pub(crate) fn parse(attrs: &[syn::Attribute], target: &str) -> syn::Result<TsAttrs> {
    let mut parsed = TsAttrs::default();
    for attr in attrs {
        if !attr.path().is_ident("ts") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("text") {
                parsed.text = bool_value(&meta)?;
            } else if meta.path.is_ident("id") {
                let value = meta.value()?;
                let lit: LitStr = value.parse()?;
                parsed.id = Some(lit.value());
            } else if meta.path.is_ident("transparent") {
                parsed.transparent = bool_value(&meta)?;
            } else if meta.path.is_ident("mark") {
                parsed.mark = bool_value(&meta)?;
            } else if meta.path.is_ident("name") {
                let value = meta.value()?;
                let _: LitStr = value.parse()?;
            } else {
                return Err(meta.error(format!(
                    "unknown ts attribute `{}` on {target}",
                    meta.path
                        .get_ident()
                        .map(|ident| ident.to_string())
                        .unwrap_or_default()
                )));
            }
            Ok(())
        })?;
    }
    Ok(parsed)
}

fn bool_value(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<bool> {
    if meta.input.peek(syn::Token![=]) {
        Ok(meta.value()?.parse::<syn::LitBool>()?.value())
    } else {
        Ok(true)
    }
}
