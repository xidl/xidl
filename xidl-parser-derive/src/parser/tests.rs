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

    assert!(tokens.contains("value . ok_or_else"), "{tokens}");
    assert!(tokens.contains("missing field"), "{tokens}");
    assert!(!tokens.contains(". unwrap"), "{tokens}");
    assert!(!tokens.contains(". expect"), "{tokens}");
    assert!(!tokens.contains("assert_eq !"), "{tokens}");
}

#[test]
fn optional_tuple_fields_are_not_unwrapped() {
    let optional: syn::DeriveInput = syn::parse_quote! {
        struct Example(Option<Identifier>);
    };
    let tokens = DeriveInput::from_derive_input(&optional)
        .expect("valid parser input")
        .generate()
        .to_string();

    assert!(tokens.contains("field_0"), "{tokens}");
    assert!(!tokens.contains("ok_or_else"), "{tokens}");
    assert!(!tokens.contains("missing field"), "{tokens}");
    assert!(!tokens.contains("unwrap"), "{tokens}");

    let required: syn::DeriveInput = syn::parse_quote! {
        struct Required(Identifier);
    };
    let required_tokens = DeriveInput::from_derive_input(&required)
        .expect("valid required tuple")
        .generate()
        .to_string();
    assert!(
        required_tokens.contains("field_0 . ok_or_else"),
        "{required_tokens}"
    );
}

#[test]
fn marked_enums_are_rejected_during_derivation() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[ts(mark)]
        enum Example {
            Value(Identifier),
        }
    };

    let err = DeriveInput::from_derive_input(&input).expect_err("marked enum must fail");
    assert!(
        err.to_string().contains("variant cannot be marked"),
        "{err}"
    );
}

#[test]
fn unknown_ts_name_attribute_is_rejected() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[ts(name = "boolean")]
        struct BooleanType;
    };

    let err = DeriveInput::from_derive_input(&input).expect_err("ts(name) must fail");
    assert!(err.to_string().contains("unknown ts attribute `name`"));
}

#[test]
fn tuple_enums_match_on_kind_id_and_reference_typed_ast_traits() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum Choice {
            First(Identifier),
            Second(Identifier),
        }
    };
    let derived = DeriveInput::from_derive_input(&input).expect("valid tuple enum");
    let tokens = derived.generate().to_string();

    assert!(tokens.contains("match ch . kind_id ()"), "{tokens}");
    assert!(tokens.contains("node_id ! (\"first\")"), "{tokens}");
    assert!(
        tokens.contains("crate :: typed_ast :: FromTreeSitter"),
        "{tokens}"
    );
    assert!(
        tokens.contains("crate :: typed_ast :: ParseContext"),
        "{tokens}"
    );
    assert!(!tokens.contains("crate :: parser ::"), "{tokens}");
}

#[test]
fn mixed_unit_and_tuple_enums_match_on_kind_string() {
    let normal: syn::DeriveInput = syn::parse_quote! {
        enum Mixed {
            #[ts(id = "void")]
            Void,
            Value(Identifier),
        }
    };
    let tokens = DeriveInput::from_derive_input(&normal)
        .expect("valid mixed enum")
        .generate()
        .to_string();
    assert!(tokens.contains("match ch . kind ()"), "{tokens}");
    assert!(tokens.contains("\"void\" => Ok (Self :: Void)"), "{tokens}");
    assert!(tokens.contains("\"value\" =>"), "{tokens}");
    assert!(!tokens.contains("kind_id ()"), "{tokens}");

    let transparent: syn::DeriveInput = syn::parse_quote! {
        #[ts(transparent)]
        enum MixedTransparent {
            Empty,
            Value(Identifier),
        }
    };
    let transparent_tokens = DeriveInput::from_derive_input(&transparent)
        .expect("valid transparent mixed enum")
        .generate()
        .to_string();
    assert!(
        transparent_tokens.contains("match node . kind ()"),
        "{transparent_tokens}"
    );
    assert!(
        transparent_tokens.contains("\"empty\" => Ok (Self :: Empty)"),
        "{transparent_tokens}"
    );
    assert!(
        !transparent_tokens.contains("kind_id ()"),
        "{transparent_tokens}"
    );
}
