use crate::source::Source;

#[derive(Clone, Copy)]
pub enum Direction {
    Undo,
    Redo,
}

pub struct Entry {
    pub before: Source,
    pub after: Source,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl History {
    pub fn record(&mut self, before: Source, after: Source) {
        assert_eq!(before.id, after.id);
        if before != after {
            self.undo.push(Entry { before, after });
            self.redo.clear();
        }
    }

    pub fn peek(&self, dir: Direction) -> Option<&Entry> {
        match dir {
            Direction::Undo => self.undo.last(),
            Direction::Redo => self.redo.last(),
        }
    }

    pub fn advance(&mut self, dir: Direction) {
        let (from, to) = match dir {
            Direction::Undo => (&mut self.undo, &mut self.redo),
            Direction::Redo => (&mut self.redo, &mut self.undo),
        };
        if let Some(entry) = from.pop() {
            to.push(entry);
        }
    }

    pub fn forget(&mut self, id: u64) {
        self.undo.retain(|entry| entry.before.id != id);
        self.redo.retain(|entry| entry.before.id != id);
    }
}

pub fn merge_replayed(draft: &mut Source, from: &Source, to: &Source) {
    if from.address != to.address {
        draft.address.clone_from(&to.address);
    }
    if from.label != to.label {
        draft.label.clone_from(&to.label);
    }
    if from.name != to.name {
        draft.name.clone_from(&to.name);
    }
    if from.css != to.css {
        draft.css.clone_from(&to.css);
    }
    if from.canvas.width != to.canvas.width {
        draft.canvas.width = to.canvas.width;
    }
    if from.canvas.height != to.canvas.height {
        draft.canvas.height = to.canvas.height;
    }
    if from.canvas.fps != to.canvas.fps {
        draft.canvas.fps = to.canvas.fps;
    }
    if from.canvas.scale != to.canvas.scale {
        draft.canvas.scale = to.canvas.scale;
    }
}

#[cfg(test)]
mod tests {
    use super::{merge_replayed, Direction::*, History};
    use crate::source::{Canvas, Source};

    fn source(id: u64) -> Source {
        Source::new(id, "https://example.com", Canvas::default())
    }

    fn record_resize(history: &mut History, id: u64) {
        let before = source(id);
        let mut after = before.clone();
        after.canvas.width = 1280;
        history.record(before, after);
    }

    #[test]
    fn undo_b_then_a_redo_a_then_b() {
        let mut history = History::default();
        record_resize(&mut history, 1);
        record_resize(&mut history, 2);

        for (dir, id) in [(Undo, 2), (Undo, 1), (Redo, 1), (Redo, 2)] {
            let entry = history
                .peek(dir)
                .map(|entry| (entry.before.id, entry.after.id));
            assert_eq!(entry, Some((id, id)));
            history.advance(dir);
        }
        assert!(history.peek(Redo).is_none());
    }

    #[test]
    fn noop_preserves_redo_new_edit_clears_it() {
        let mut history = History::default();
        record_resize(&mut history, 1);
        history.advance(Undo);

        let unchanged = source(2);
        history.record(unchanged.clone(), unchanged);
        assert_eq!(history.peek(Redo).map(|entry| entry.after.id), Some(1));
        assert!(history.peek(Undo).is_none());

        record_resize(&mut history, 2);
        assert!(history.peek(Redo).is_none());
        assert_eq!(history.peek(Undo).map(|entry| entry.before.id), Some(2));
    }

    #[test]
    fn forget_prunes_both_stacks_in_order() {
        let mut history = History::default();
        for id in [1, 2, 3, 4, 2, 5] {
            record_resize(&mut history, id);
        }
        for _ in 0..3 {
            history.advance(Undo);
        }
        history.forget(2);

        assert_eq!(history.peek(Undo).map(|entry| entry.before.id), Some(3));
        assert_eq!(history.peek(Redo).map(|entry| entry.after.id), Some(4));
        history.advance(Redo);
        assert_eq!(history.peek(Redo).map(|entry| entry.after.id), Some(5));
        history.advance(Redo);
        assert!(history.peek(Redo).is_none());

        for id in [5, 4, 3, 1] {
            assert_eq!(history.peek(Undo).map(|entry| entry.before.id), Some(id));
            history.advance(Undo);
        }
        assert!(history.peek(Undo).is_none());
    }

    #[test]
    fn width_replay_preserves_dirty_fps() {
        let before = source(1);
        let mut after = before.clone();
        after.canvas.width = 1280;
        let mut draft = after.clone();
        draft.canvas.fps = 48;

        merge_replayed(&mut draft, &after, &before);

        assert_eq!(draft.canvas.width, 1920);
        assert_eq!(draft.canvas.fps, 48);
    }
}
