mod util_annotation_parse;
mod util_annotations;
mod util_declarators;
mod util_derives;
mod util_types;
mod util_union;

pub(crate) use self::util_annotations::{
    rust_deprecated_attr, rust_passthrough_attrs_from_annotations,
};
pub(crate) use self::util_declarators::{
    array_type, constr_type_scoped_name, declarator_dims_with_resolver, typedef_json_with_resolver,
};
pub(crate) use self::util_derives::rust_derive_info_with_extra;
pub(crate) use self::util_types::{
    bitfield_type, render_const_with_resolver, rust_const_type_with_resolver, rust_ident,
    rust_integer_type, rust_literal, rust_scoped_name, rust_switch_type_with_resolver,
};
pub(crate) use self::util_union::http_union_case_ident;
pub(crate) use xidl_parser::hir::is_skipped as is_skipped_from_annotations;
