use super::fields::FromSynField;
use super::ts_attr;
use convert_case::{Case, Casing};
use proc_macro2::Span;
use quote::ToTokens;
use syn::LitStr;

/// Single field of a Parser derive input.
#[derive(Debug)]
pub(crate) struct DeriveField {
    pub(crate) ident: Option<syn::Ident>,
    pub(crate) ty: syn::Type,
    pub(crate) text: bool,
    pub(crate) id: Option<String>,
    pub(crate) transparent: bool,
}

impl DeriveField {
    pub(crate) fn from_field(field: &syn::Field) -> syn::Result<Self> {
        let ident = field.ident.clone();
        let ty = field.ty.clone();
        validate_wrapper_type(field)?;
        let ts = ts_attr::parse(&field.attrs, "field")?;

        Ok(Self {
            ident,
            ty,
            text: ts.text,
            id: ts.id,
            transparent: ts.transparent,
        })
    }

    /// Tree-sitter node name for this field.
    pub fn ts_node_name(&self) -> LitStr {
        let mut id = self.id.clone().unwrap_or_else(|| {
            self.inner_ty()
                .to_token_stream()
                .to_string()
                .to_case(Case::Snake)
        });
        if self.transparent {
            id = "-".to_string();
        }
        LitStr::new(&id, Span::call_site())
    }

    /// Whether the field type is exactly `Vec`.
    pub fn is_vec(&self) -> bool {
        match self.ty {
            syn::Type::Path(ref path) => {
                path.path.segments.len() == 1 && path.path.segments[0].ident == "Vec"
            }
            _ => false,
        }
    }

    /// Whether the field type is exactly `Option`.
    pub fn is_option(&self) -> bool {
        match self.ty {
            syn::Type::Path(ref path) => {
                path.path.segments.len() == 1 && path.path.segments[0].ident == "Option"
            }
            _ => false,
        }
    }

    /// Inner type of a `Vec`, `Option`, or `Box` wrapper.
    pub fn inner_ty(&self) -> syn::Type {
        if !self.is_vec() && !self.is_option() && !self.is_box() {
            return self.ty.clone();
        }
        let syn::Type::Path(path) = &self.ty else {
            return self.ty.clone();
        };
        let Some(segment) = path.path.segments.first() else {
            return self.ty.clone();
        };
        let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
            return self.ty.clone();
        };
        match arguments.args.first() {
            Some(syn::GenericArgument::Type(ty)) => ty.clone(),
            _ => self.ty.clone(),
        }
    }

    /// Whether the field type is exactly the named type.
    pub fn is_ty(&self, ty: &str) -> bool {
        match self.ty {
            syn::Type::Path(ref path) => {
                path.path.segments.len() == 1 && path.path.segments[0].ident == ty
            }
            _ => false,
        }
    }

    /// Whether the field captures node text.
    pub fn is_text(&self) -> bool {
        self.text || self.is_ty("String")
    }

    /// Whether the field type is exactly `Span`.
    pub fn is_span(&self) -> bool {
        self.is_ty("Span")
    }

    /// Whether the field type is exactly `Box`.
    pub fn is_box(&self) -> bool {
        self.is_ty("Box")
    }
}

fn validate_wrapper_type(field: &syn::Field) -> syn::Result<()> {
    let is_wrapper = matches!(
        &field.ty,
        syn::Type::Path(path)
            if path.path.segments.len() == 1
                && matches!(
                    path.path.segments[0].ident.to_string().as_str(),
                    "Vec" | "Option" | "Box"
                )
    );
    if !is_wrapper {
        return Ok(());
    }
    let syn::Type::Path(path) = &field.ty else {
        return Ok(());
    };
    let arguments = &path.path.segments[0].arguments;
    let valid = match arguments {
        syn::PathArguments::AngleBracketed(arguments) => {
            arguments.args.len() == 1
                && matches!(arguments.args.first(), Some(syn::GenericArgument::Type(_)))
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(syn::Error::new_spanned(
            &field.ty,
            "Vec, Option, and Box fields require exactly one type argument",
        ))
    }
}

impl FromSynField for DeriveField {
    fn from_syn_field(field: &syn::Field) -> syn::Result<Self> {
        Self::from_field(field)
    }
}
