/// Namespace a rendered TypeScript type reference resolves against.
#[derive(Clone, Copy)]
pub(crate) enum TypeRefTarget {
    /// References inside the generated model namespace.
    Types,
    /// References from interface files through the `types` import.
    Client,
}
