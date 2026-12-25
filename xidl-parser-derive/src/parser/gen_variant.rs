use crate::parser::{DeriveInput, DerivedVariant, Style};
use quote::{ToTokens, quote};

impl DeriveInput {
    /// Generate the `FromTreeSitter` implementation for enums.
    pub fn generate_variant(&self, fields: &[DerivedVariant]) -> proc_macro2::TokenStream {
        let ident = self.ident.clone();

        let has_unit = fields.iter().any(|v| v.fields.style == Style::Unit);

        let using_id = !has_unit;

        let mut gen_variants = quote! {};
        for variant in fields {
            let variant_ident = &variant.ident;
            let ts_node_name = variant.ts_node_name();
            let ts_node_id = if using_id {
                quote! { xidl_parser_derive::node_id!(#ts_node_name) }
            } else {
                quote! { #ts_node_name }
            };

            match &variant.fields.style {
                Style::Unit => {
                    gen_variants.extend(quote! {
                        #ts_node_id => Ok(Self::#variant_ident),
                    });
                }
                Style::Tuple => {
                    let fields = &variant.fields.fields;
                    if fields.len() == 1 {
                        let field = &fields[0];
                        let is_text =
                            field.text || field.ty.to_token_stream().to_string() == "String";
                        if is_text {
                            gen_variants.extend(quote! {
                                #ts_node_id => {
                                    Ok(Self::#variant_ident(ctx.node_text(&ch)?.to_string()))
                                }
                            });
                        } else {
                            gen_variants.extend(quote! {
                            #ts_node_id => {
                                Ok(Self::#variant_ident(crate::typed_ast::FromTreeSitter::from_node(ch, ctx)?))
                            }
                        });
                        }
                    }
                }
                Style::Struct => {}
            }
        }

        if self.transparent {
            let match_target = if using_id {
                quote! { node.kind_id() }
            } else {
                quote! { node.kind() }
            };
            quote! {
                impl<'a> crate::typed_ast::FromTreeSitter<'a> for #ident {
                    fn from_node(node: tree_sitter::Node<'a>, ctx: &mut crate::typed_ast::ParseContext<'a>) -> crate::error::ParserResult<Self> {
                        let ch = node;
                        match #match_target {
                            #gen_variants
                            _ => Err(crate::error::ParseError::UnexpectedNode(node.kind().to_string()))
                        }
                    }
                }
            }
        } else {
            let match_target = if using_id {
                quote! { ch.kind_id() }
            } else {
                quote! { ch.kind() }
            };
            quote! {
                impl<'a> crate::typed_ast::FromTreeSitter<'a> for #ident {
                    fn from_node(node: tree_sitter::Node<'a>, ctx: &mut crate::typed_ast::ParseContext<'a>) -> crate::error::ParserResult<Self> {
                        for ch in node.children(&mut node.walk()) {
                            return match #match_target {
                                #gen_variants
                                _ => Err(crate::error::ParseError::UnexpectedNode(format!("parent: {}, got: {}", node.kind(), ch.kind())))
                            }
                        }
                        Err(crate::error::ParseError::UnexpectedNode(format!(
                            "parent: {}, missing child",
                            node.kind()
                        )))
                    }
                }
            }
        }
    }
}
