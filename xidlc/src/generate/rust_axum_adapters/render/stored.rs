//! Thread stored values through every conversion that reaches a removed member.

use super::*;
use crate::generate::adapter::close_stored;

impl AdapterRenderer<'_> {
    /// A conversion threads stored values when its own hook reads them or when
    /// any conversion it calls does; close that set, then mark every call site.
    pub(super) fn thread_stored(&self, file: &mut FileContext) {
        let closure = close_stored(&mut file.conversions);
        for operation in &mut file.operations {
            for arm in &mut operation.arms {
                if let Some(call) = &mut arm.call {
                    call.stored = closure.stored.contains(&call.name);
                }
            }
            operation.stored = operation
                .arms
                .iter()
                .any(|arm| arm.call.as_ref().is_some_and(|call| call.stored));
        }
        file.needs = self.plan.needs_context();
    }
}
