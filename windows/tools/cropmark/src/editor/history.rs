//! The undoable document: annotations plus the crop. Every change goes through `commit`, which
//! keeps the previous state for undo (Mac `EditorCanvasView.commit` with `UndoManager`).

use crate::annotations::model::Annotation;
use egui::Rect;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct DocState {
    pub annotations: Vec<Annotation>,
    pub crop: Option<Rect>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<(DocState, String)>,
    redo: Vec<(DocState, String)>,
    changes: u64,
}

impl History {
    /// Makes `next` current, remembering the old state under `action` ("Arrow", "Move"…).
    pub fn commit(&mut self, current: &mut DocState, next: DocState, action: &str) {
        let previous = std::mem::replace(current, next);
        self.undo.push((previous, action.to_string()));
        self.redo.clear();
        self.changes += 1;
    }

    /// Returns the undone action's name.
    pub fn undo(&mut self, current: &mut DocState) -> Option<String> {
        let (previous, name) = self.undo.pop()?;
        let undone = std::mem::replace(current, previous);
        self.redo.push((undone, name.clone()));
        self.changes += 1;
        Some(name)
    }

    /// Returns the redone action's name.
    pub fn redo(&mut self, current: &mut DocState) -> Option<String> {
        let (next, name) = self.redo.pop()?;
        let previous = std::mem::replace(current, next);
        self.undo.push((previous, name.clone()));
        self.changes += 1;
        Some(name)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_name(&self) -> Option<&str> {
        self.undo.last().map(|(_, name)| name.as_str())
    }

    pub fn redo_name(&self) -> Option<&str> {
        self.redo.last().map(|(_, name)| name.as_str())
    }

    /// Goes up with every commit, undo and redo, for "unsaved changes" tracking.
    pub fn change_count(&self) -> u64 {
        self.changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::model::{PALETTE, Shape};
    use egui::{pos2, vec2};

    fn with_one_arrow() -> DocState {
        let a = Annotation { shape: Shape::Arrow { from: pos2(1., 1.), to: pos2(50., 50.) }, color: PALETTE[0].1, line_width: 3., font_size: 20. };
        DocState { annotations: vec![a], crop: None }
    }
    fn with_one_box() -> DocState {
        let r = Rect::from_min_size(pos2(10., 10.), vec2(40., 30.));
        let a = Annotation { shape: Shape::Box(r), color: PALETTE[0].1, line_width: 3., font_size: 20. };
        DocState { annotations: vec![a], crop: None }
    }

    #[test]
    fn undo_redo_and_change_count() {
        let mut h = History::default();
        let mut s = DocState::default();
        h.commit(&mut s, with_one_arrow(), "Arrow");
        assert_eq!(h.undo_name(), Some("Arrow"));
        h.undo(&mut s);
        assert_eq!(s, DocState::default());
        h.redo(&mut s);
        assert_eq!(s, with_one_arrow());
        assert_eq!(h.change_count(), 3);
    }
    #[test]
    fn new_commit_clears_redo() {
        let mut h = History::default();
        let mut s = DocState::default();
        h.commit(&mut s, with_one_arrow(), "Arrow");
        h.undo(&mut s);
        h.commit(&mut s, with_one_box(), "Box");
        assert!(!h.can_redo());
    }
    #[test]
    fn nothing_to_undo_at_start() {
        let mut h = History::default();
        let mut s = DocState::default();
        assert!(!h.can_undo() && h.undo(&mut s).is_none() && h.redo(&mut s).is_none());
        assert_eq!(h.change_count(), 0);
    }
}
