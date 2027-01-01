use crate::generate::rust::util::rust_ident;
use convert_case::{Case, Casing};

pub(super) fn response_struct_name(interface_name: &str, method_name: &str) -> String {
    let interface_name = rust_ident(interface_name);
    let interface_name = interface_name.strip_prefix("r#").unwrap_or(&interface_name);
    let method_name = method_name.strip_prefix("r#").unwrap_or(method_name);
    format!(
        "{}{}Result",
        interface_name.to_case(Case::Pascal),
        method_name.to_case(Case::Pascal)
    )
}

pub(super) fn params_struct_name(interface_name: &str, method_name: &str) -> String {
    let interface_name = rust_ident(interface_name);
    let interface_name = interface_name.strip_prefix("r#").unwrap_or(&interface_name);
    let method_name = method_name.strip_prefix("r#").unwrap_or(method_name);
    format!(
        "{}{}Params",
        interface_name.to_case(Case::Pascal),
        method_name.to_case(Case::Pascal)
    )
}
