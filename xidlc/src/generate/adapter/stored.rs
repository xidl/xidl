//! Close stored-value reachability over language-neutral conversion graphs.

use std::collections::{BTreeMap, BTreeSet};

/// One language-specific conversion value tree.
pub(crate) trait ValueTree {
    /// The called conversion name when this node is a named conversion.
    fn call_name(&self) -> Option<&str>;
    /// Mark a named conversion as threading stored values.
    fn set_call_stored(&mut self, stored: bool);
    /// Copy the update marks of a named conversion into this node.
    fn set_call_marks(&mut self, current: bool, pair: bool);
    /// Directly nested values.
    fn children(&self) -> Vec<&Self>;
    /// Directly nested values, mutably.
    fn children_mut(&mut self) -> Vec<&mut Self>;
}

/// One conversion that can call other conversions.
pub(crate) trait ConversionTree {
    type Value: ValueTree;

    fn name(&self) -> &str;
    fn is_stored(&self) -> bool;
    fn set_stored(&mut self, stored: bool);
    fn values(&self) -> Vec<&Self::Value>;
    fn values_mut(&mut self) -> Vec<&mut Self::Value>;
    /// Values whose named calls copy the conversion's update marks.
    fn mark_values_mut(&mut self) -> Vec<&mut Self::Value>;
    fn marks(&self) -> (bool, bool);
}

/// Stored conversions after closure, plus their update marks by name.
pub(crate) struct StoredClosure {
    pub stored: BTreeSet<String>,
    pub marked: BTreeMap<String, (bool, bool)>,
}

/// Mark every conversion that threads stored values, directly or transitively.
pub(crate) fn close_stored<C: ConversionTree>(conversions: &mut [C]) -> StoredClosure {
    let mut stored = conversions
        .iter()
        .filter(|conversion| conversion.is_stored())
        .map(|conversion| conversion.name().to_string())
        .collect::<BTreeSet<_>>();
    loop {
        let before = stored.len();
        for conversion in conversions.iter() {
            if stored.contains(conversion.name()) {
                continue;
            }
            if conversion
                .values()
                .into_iter()
                .any(|value| references(value, &stored))
            {
                stored.insert(conversion.name().to_string());
            }
        }
        if stored.len() == before {
            break;
        }
    }
    for conversion in conversions.iter_mut() {
        let is_stored = stored.contains(conversion.name());
        conversion.set_stored(is_stored);
        for value in conversion.values_mut() {
            annotate(value, &stored);
        }
    }
    let marked = conversions
        .iter()
        .map(|conversion| (conversion.name().to_string(), conversion.marks()))
        .collect::<BTreeMap<_, _>>();
    for conversion in conversions.iter_mut() {
        for value in conversion.mark_values_mut() {
            mark_calls(value, &marked);
        }
    }
    StoredClosure { stored, marked }
}

fn references<V: ValueTree>(value: &V, names: &BTreeSet<String>) -> bool {
    if let Some(name) = value.call_name() {
        return names.contains(name);
    }
    value
        .children()
        .into_iter()
        .any(|child| references(child, names))
}

fn annotate<V: ValueTree>(value: &mut V, stored: &BTreeSet<String>) {
    if let Some(name) = value.call_name() {
        let is_stored = stored.contains(name);
        value.set_call_stored(is_stored);
        return;
    }
    for child in value.children_mut() {
        annotate(child, stored);
    }
}

fn mark_calls<V: ValueTree>(value: &mut V, marked: &BTreeMap<String, (bool, bool)>) {
    if let Some(name) = value.call_name() {
        let mark = marked.get(name).copied();
        if let Some((current, pair)) = mark {
            value.set_call_marks(current, pair);
        }
        return;
    }
    for child in value.children_mut() {
        mark_calls(child, marked);
    }
}
