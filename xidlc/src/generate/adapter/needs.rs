//! Wire-name needs shared by adapter template contexts.

use super::AdapterPlan;
use serde::Serialize;

/// Wire names one served version still reads, newest version first.
#[derive(Serialize)]
pub(crate) struct Needs {
    pub key: String,
    pub entries: Vec<(String, Vec<String>)>,
}

impl AdapterPlan {
    /// Template-ready needs entries in version-key order.
    pub(crate) fn needs_context(&self) -> Vec<Needs> {
        self.needs
            .iter()
            .map(|(key, entries)| Needs {
                key: key.clone(),
                entries: entries.clone(),
            })
            .collect()
    }
}
