//! Thread stored values through every conversion that reaches a removed member.

use super::*;
use crate::generate::adapter::close_stored;

impl AdapterRenderer<'_> {
    /// A conversion threads stored values when its own hook reads them or when
    /// any conversion it calls does; close that set, then mark every call site.
    pub(super) fn thread_stored(&self, file: &mut FileContext) {
        let closure = close_stored(&mut file.conversions);
        for operation in &mut file.operations {
            if let Some((current, pair)) = closure.marked.get(&operation.request_call.name) {
                operation.request_call.current = *current;
                operation.request_call.pair = *pair;
            }
            if let Some(call) = &mut operation.result_call {
                call.stored = closure.stored.contains(&call.name);
            }
            for arm in &mut operation.error_arms {
                if let Some(call) = &mut arm.call {
                    call.stored = closure.stored.contains(&call.name);
                }
            }
            operation.stored = operation
                .result_call
                .as_ref()
                .is_some_and(|call| call.stored)
                || operation
                    .error_arms
                    .iter()
                    .any(|arm| arm.call.as_ref().is_some_and(|call| call.stored));
        }
        file.needs = self.plan.needs_context();
    }
}
