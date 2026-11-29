use super::DeriveInput;

#[test]
fn required_named_fields_emit_typed_errors_instead_of_unwrapping() {
    let input: syn::DeriveInput = syn::parse_quote! {
        struct Example {
            value: Identifier,
        }
    };
    let derived = DeriveInput::from_derive_input(&input).expect("valid parser input");
    let tokens = derived.generate().to_string();

    assert!(tokens.contains("ParseError :: UnexpectedNode"), "{tokens}");
    assert!(!tokens.contains("unwrap"), "{tokens}");
    assert!(!tokens.contains("assert_eq !"), "{tokens}");
}

#[test]
fn optional_tuple_fields_are_not_unwrapped() {
    let input: syn::DeriveInput = syn::parse_quote! {
        struct Example(Option<Identifier>);
    };
    let derived = DeriveInput::from_derive_input(&input).expect("valid parser input");
    let tokens = derived.generate().to_string();

    assert!(tokens.contains("field_0"), "{tokens}");
    assert!(!tokens.contains("field_0 . unwrap"), "{tokens}");
}

#[test]
fn marked_enums_are_rejected_during_derivation() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[ts(mark)]
        enum Example {
            Value(Identifier),
        }
    };

    assert!(DeriveInput::from_derive_input(&input).is_err());
}
