use super::data::Data;
use super::derive_field::DeriveField;
use super::derived_variant::DerivedVariant;
use super::fields::Fields;
use super::ts_attr;
use convert_case::{Case, Casing};
use syn::LitStr;

/// Parsed Parser derive input with its Tree-sitter mapping.
#[derive(Debug)]
pub(crate) struct DeriveInput {
    pub(crate) ident: syn::Ident,
    pub(crate) data: Data<DerivedVariant, DeriveField>,
    pub(crate) id: Option<String>,
    pub(crate) transparent: bool,
    pub(crate) mark: bool,
}

impl DeriveInput {
    pub(crate) fn from_derive_input(input: &syn::DeriveInput) -> syn::Result<Self> {
        let ident = input.ident.clone();
        let ts = ts_attr::parse(&input.attrs, "type")?;
        let id = ts.id;
        let transparent = ts.transparent;
        let mark = ts.mark;

        if mark && matches!(input.data, syn::Data::Enum(_)) {
            return Err(syn::Error::new_spanned(
                &input.ident,
                "variant cannot be marked",
            ));
        }

        let data = match &input.data {
            syn::Data::Enum(data_enum) => {
                let mut variants = Vec::new();
                for variant in &data_enum.variants {
                    variants.push(DerivedVariant::from_variant(variant)?);
                }
                Data::Enum(variants)
            }
            syn::Data::Struct(data_struct) => {
                let fields = Fields::from_syn_fields(&data_struct.fields)?;
                Data::Struct(fields)
            }
            syn::Data::Union(_) => {
                return Err(syn::Error::new_spanned(
                    &input.ident,
                    "union not supported for Parser derive",
                ));
            }
        };

        Ok(Self {
            ident,
            data,
            id,
            transparent,
            mark,
        })
    }

    /// Tree-sitter node name for this input.
    pub fn ts_node_name(&self) -> LitStr {
        let name = self
            .id
            .clone()
            .unwrap_or_else(|| self.ident.to_string().to_case(Case::Snake));
        LitStr::new(&name, self.ident.span())
    }

    /// Generate the `FromTreeSitter` implementation.
    pub fn generate(&self) -> proc_macro2::TokenStream {
        match &self.data {
            Data::Enum(fields) => self.generate_variant(fields),
            Data::Struct(fields) => self.generate_struct(fields),
        }
    }
}
