use super::derive_field::DeriveField;
use super::fields::Fields;
use super::ts_attr;
use convert_case::{Case, Casing};
use proc_macro2::Span;
use syn::LitStr;

/// Single enum variant of a Parser derive input.
#[derive(Debug)]
pub(crate) struct DerivedVariant {
    pub(crate) ident: syn::Ident,
    pub(crate) fields: Fields<DeriveField>,
    pub(crate) id: Option<String>,
}

impl DerivedVariant {
    pub(crate) fn from_variant(variant: &syn::Variant) -> syn::Result<Self> {
        let ident = variant.ident.clone();
        let ts = ts_attr::parse(&variant.attrs, "variant")?;

        let fields = Fields::from_syn_fields(&variant.fields)?;
        Ok(Self {
            ident,
            fields,
            id: ts.id,
        })
    }

    /// Tree-sitter node name for this variant.
    #[inline(always)]
    pub fn ts_node_name(&self) -> LitStr {
        let id = self.id.clone().unwrap_or_else(|| {
            // FIXME: fix field(Ty)
            self.ident.to_string().to_case(Case::Snake)
        });

        LitStr::new(&id, Span::call_site())
    }
}
