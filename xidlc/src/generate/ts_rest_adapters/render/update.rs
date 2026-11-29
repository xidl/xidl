//! Resolve the update-operation marks for one adjacent step.

use super::*;
use crate::generate::adapter::{
    StepUpdates, StoredBagPlan, UpdateMarkPlan, UpdateMarks as SharedUpdateMarks, Updates,
};

/// What one conversion in this step does with the update flow.
#[derive(Clone, Default)]
pub(super) struct UpdateMark {
    pub current: bool,
    pub pair: bool,
    pub stored_type: Option<String>,
    pub paired: Vec<Member>,
    pub head: Option<TsType>,
}

pub(super) struct UpdateMarks<'a> {
    marks: SharedUpdateMarks<'a>,
    head: &'a Names<'a>,
}

impl<'a> UpdateMarks<'a> {
    pub(super) fn new(step: &'a StepUpdates, updates: &'a Updates, head: &'a Names<'a>) -> Self {
        Self {
            marks: SharedUpdateMarks::new(step, updates),
            head,
        }
    }

    /// Marks for one type conversion of this step.
    pub(super) fn of(&self, key: &str) -> UpdateMark {
        self.map(self.marks.of(key))
    }

    /// Marks for the operation envelope, keyed by the operation.
    pub(super) fn envelope(&self, key: &str) -> UpdateMark {
        self.map(self.marks.envelope(key))
    }

    /// The persisted-member bag of one update operation.
    pub(super) fn bag(&self, key: &str) -> IdlcResult<Option<StoredBag>> {
        let Some(plan) = self.marks.bag(key) else {
            return Ok(None);
        };
        let fields = self.fields(&plan)?;
        Ok(Some(StoredBag {
            name: plan.name,
            fields,
        }))
    }

    fn fields(&self, plan: &StoredBagPlan) -> IdlcResult<Vec<Field>> {
        plan.members
            .iter()
            .map(|member| {
                Ok(Field {
                    key: ts_prop_name(&member.name),
                    ty: self.head.member_type(member)?,
                    optional: true,
                })
            })
            .collect()
    }

    fn map(&self, plan: UpdateMarkPlan) -> UpdateMark {
        UpdateMark {
            current: plan.current,
            pair: plan.pair,
            stored_type: plan.stored_type,
            paired: plan.paired,
            head: plan.return_key.map(|key| self.head.named(&key)),
        }
    }
}
