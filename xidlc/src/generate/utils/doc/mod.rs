use xidl_parser::hir;

#[cfg(test)]
mod tests;

/// Reads compiler-collected `///` documentation from semantic metadata.
pub fn doc_lines_from_annotations(annotations: &[hir::Annotation]) -> Vec<String> {
    doc_lines(hir::Annotation::documentation(annotations).as_deref())
}

/// Splits source documentation into comment lines, including paragraph breaks.
pub(crate) fn doc_lines(doc: Option<&str>) -> Vec<String> {
    doc.into_iter()
        .flat_map(str::lines)
        .map(str::to_owned)
        .collect()
}

/// Escapes the JSDoc terminator in each line before interpolating a block comment.
#[cfg(feature = "gen-typescript")]
pub(crate) fn js_doc_lines(doc: Option<&str>) -> Vec<String> {
    doc.into_iter()
        .flat_map(str::lines)
        .map(|line| line.replace("*/", "*\\/"))
        .collect()
}
