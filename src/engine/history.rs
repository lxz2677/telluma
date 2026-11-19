//! Generic snapshot-based undo/redo stack (bounded to 80 entries by default).

use std::collections::VecDeque;

/// Default maximum number of undo steps (per `docs/edit-mode.md`).
pub const MAX_HISTORY_LEN: usize = 80;

/// Snapshot-based undo/redo stack.
#[derive(Debug, Clone)]
pub struct History<T> {
    undo_stack: VecDeque<T>,
    redo_stack: Vec<T>,
    limit: usize,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> History<T> {
    /// Create a history stack with the default limit (80 steps).
    pub fn new() -> Self {
        Self::with_limit(MAX_HISTORY_LEN)
    }

    /// Create a history stack with an explicit entry limit (clamped to at least 1).
    pub fn with_limit(limit: usize) -> Self {
        Self {
            undo_stack: VecDeque::with_capacity(limit.min(MAX_HISTORY_LEN)),
            redo_stack: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Push a pre-mutation snapshot and clear the redo stack, evicting the oldest entry if full.
    pub fn record(&mut self, snapshot: T) {
        if self.undo_stack.len() >= self.limit {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(snapshot);
        self.redo_stack.clear();
    }

    /// Undo one step: push `current` onto the redo stack and return the previous snapshot.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo_stack.pop_back()?;
        self.redo_stack.push(current);
        Some(previous)
    }

    /// Redo one step: push `current` back onto the undo stack and return the next snapshot.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo_stack.pop()?;
        if self.undo_stack.len() >= self.limit {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_and_clear_redo_on_new_record() {
        let mut history = History::new();
        assert!(!history.can_undo());
        assert!(!history.can_redo());

        history.record(1);
        history.record(2);
        assert_eq!(history.undo(3), Some(2));
        assert_eq!(history.undo(2), Some(1));
        assert_eq!(history.undo(1), None);
        assert!(history.can_redo());

        assert_eq!(history.redo(1), Some(2));
        // Recording a new state must clear any remaining redo entries.
        history.record(2);
        assert!(!history.can_redo());
        assert_eq!(history.undo(99), Some(2));
    }

    #[test]
    fn enforces_max_limit_by_dropping_oldest() {
        let mut history = History::with_limit(3);
        history.record(1);
        history.record(2);
        history.record(3);
        history.record(4);

        assert_eq!(history.undo_len(), 3);
        assert_eq!(history.undo(5), Some(4));
        assert_eq!(history.undo(4), Some(3));
        assert_eq!(history.undo(3), Some(2));
        assert_eq!(history.undo(2), None);
    }
}
