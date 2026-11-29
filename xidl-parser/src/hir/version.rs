use serde::{Deserialize, Serialize};

/// One member of the API version enum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionDef {
    /// Stable machine name of the version: the enum member ident.
    pub ident: String,
    /// Display value of the version: the `@rename("...")` argument, or the ident.
    pub value: String,
}
