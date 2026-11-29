use proc_macro::TokenStream;
use quote::quote;
use syn::parse_macro_input;

/// Expands a numeric field id into its Tree-sitter field name.
pub(crate) fn expand(input: TokenStream) -> TokenStream {
    let id = parse_macro_input!(input as syn::LitInt);
    let span = id.span();
    let field_id = match id.base10_parse::<u16>() {
        Ok(field_id) => field_id,
        Err(_) => {
            return syn::Error::new(span, format!("unknown field id: {id}"))
                .to_compile_error()
                .into();
        }
    };
    let Some(name) = tree_sitter_idl::language().field_name_for_id(field_id) else {
        return syn::Error::new(span, format!("unknown field name: {field_id}"))
            .to_compile_error()
            .into();
    };
    quote! { #name }.into()
}
