use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::parse_macro_input;

/// Expands a node-name literal into its Tree-sitter kind id.
pub(crate) fn expand(input: TokenStream) -> TokenStream {
    let name = parse_macro_input!(input as syn::LitStr);
    let span = name.span();
    let value = name.value();
    let id = tree_sitter_idl::language().id_for_node_kind(&value, true);
    if id == 0 {
        return syn::Error::new(span, format!("unknown node kind: {value}"))
            .to_compile_error()
            .into();
    }
    let id = syn::LitInt::new(&id.to_string(), Span::call_site());
    quote! { #id }.into()
}
