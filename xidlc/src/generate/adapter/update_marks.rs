//! Resolve language-neutral update marks for one adjacent step.

use super::symbols::stored_type;
use super::{Member, StepUpdates, Updates};

/// What one conversion in this step does with the update flow.
#[derive(Clone, Default)]
pub(crate) struct UpdateMarkPlan {
    pub current: bool,
    pub pair: bool,
    pub stored_type: Option<String>,
    pub paired: Vec<Member>,
    /// The operation return type that becomes the Head-side resource.
    pub return_key: Option<String>,
}

/// The persisted members of one update operation, ready for type rendering.
#[derive(Clone)]
pub(crate) struct StoredBagPlan {
    pub name: String,
    pub members: Vec<Member>,
}

/// Update marks shared by the language-specific adapter renderers.
pub(crate) struct UpdateMarks<'a> {
    step: &'a StepUpdates,
    updates: &'a Updates,
}

impl<'a> UpdateMarks<'a> {
    /// Resolve marks against one step and the whole update timeline.
    pub(crate) fn new(step: &'a StepUpdates, updates: &'a Updates) -> Self {
        Self { step, updates }
    }

    /// Marks for one type conversion of this step.
    pub(crate) fn of(&self, key: &str) -> UpdateMarkPlan {
        self.mark(key, self.step.current.contains(key))
    }

    /// Marks for the operation envelope, keyed by the operation. The envelope
    /// returns the stored bag whenever its step can produce one, even when it
    /// does not itself receive the Head resource.
    pub(crate) fn envelope(&self, key: &str) -> UpdateMarkPlan {
        let mut mark = self.mark(key, self.step.current.contains(key));
        if let Some(owner) = self.step.owner.get(key) {
            if self
                .updates
                .operations
                .get(owner)
                .is_some_and(|update| !update.stored.is_empty())
            {
                mark.pair = true;
                mark.stored_type = Some(stored_type(owner));
            }
        }
        mark
    }

    /// The persisted-member bag of one update operation.
    pub(crate) fn bag(&self, key: &str) -> Option<StoredBagPlan> {
        let update = self.updates.operations.get(key)?;
        Some(StoredBagPlan {
            name: stored_type(key),
            members: update.stored.clone(),
        })
    }

    fn mark(&self, key: &str, current: bool) -> UpdateMarkPlan {
        let owner = self.step.owner.get(key);
        let update = owner.and_then(|owner| self.updates.operations.get(owner));
        let pair = current && update.is_some_and(|update| !update.stored.is_empty());
        UpdateMarkPlan {
            current,
            pair,
            stored_type: if pair {
                owner.map(|owner| stored_type(owner))
            } else {
                None
            },
            paired: self.step.paired.get(key).cloned().unwrap_or_default(),
            return_key: update
                .map(|update| update.return_key.clone())
                .filter(|_| current),
        }
    }
}
