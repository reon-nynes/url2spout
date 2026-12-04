use crate::source::Source;

#[derive(Clone, Copy)]
pub enum Direction {
    Undo,
    Redo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone)]
pub struct PlaybackChange {
    pub id: u64,
    pub before: Playback,
    pub after: Playback,
}

#[derive(Clone)]
pub struct SavedSource {
    pub source: Source,
    pub index: usize,
    pub playback: Playback,
    pub draft: Option<Source>,
    pub previous_selection: Option<u64>,
}

#[derive(Clone)]
pub enum Entry {
    Edit {
        before: Source,
        after: Source,
    },
    Added(SavedSource),
    Deleted(SavedSource),
    Playback {
        focus: u64,
        label: String,
        changes: Vec<PlaybackChange>,
    },
}

impl Entry {
    pub fn target(&self) -> (u64, &str) {
        match self {
            Self::Edit { after, .. } => (after.id, &after.label),
            Self::Added(s) | Self::Deleted(s) => (s.source.id, &s.source.label),
            Self::Playback { focus, label, .. } => (*focus, label),
        }
    }
}
#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl History {
    pub(crate) fn visit_sources(&mut self, mut visit: impl FnMut(&mut Source)) {
        for entry in self.undo.iter_mut().chain(&mut self.redo) {
            match entry {
                Entry::Edit { before, after } => {
                    visit(before);
                    visit(after);
                }
                Entry::Added(s) | Entry::Deleted(s) => {
                    visit(&mut s.source);
                    if let Some(draft) = &mut s.draft {
                        visit(draft);
                    }
                }
                Entry::Playback { .. } => {}
            }
        }
    }
    pub fn record(&mut self, before: Source, after: Source) {
        assert_eq!(before.id, after.id);
        if before != after {
            self.push(Entry::Edit { before, after });
        }
    }

    pub fn push(&mut self, entry: Entry) {
        self.undo.push(entry);
        self.redo.clear();
    }

    pub fn peek_mut(&mut self, dir: Direction) -> Option<&mut Entry> {
        match dir {
            Direction::Undo => self.undo.last_mut(),
            Direction::Redo => self.redo.last_mut(),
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
    if from.stream_size.width != to.stream_size.width {
        draft.stream_size.width = to.stream_size.width;
    }
    if from.stream_size.height != to.stream_size.height {
        draft.stream_size.height = to.stream_size.height;
    }
    if from.sizes_linked != to.sizes_linked {
        draft.sizes_linked = to.sizes_linked;
    }
}

#[cfg(test)]
mod tests {
    use super::{merge_replayed, Direction::*, History};
    use crate::output_geometry::{OutputView, Size, SizeEdit};
    use crate::source::{Canvas, Source};

    fn source(id: u64) -> Source {
        Source::new(id, "https://example.com", Canvas::default())
    }

    fn record_resize(history: &mut History, id: u64) {
        let before = source(id);
        let after = resized(&before);
        history.record(before, after);
    }

    fn resized(source: &Source) -> Source {
        let mut resized = source.clone();
        resized
            .edit_size(SizeEdit::Resize(
                OutputView::Browser,
                Size {
                    width: 1280,
                    height: 1080,
                },
            ))
            .unwrap();
        resized
    }

    #[test]
    fn undo_b_then_a_redo_a_then_b() {
        let mut history = History::default();
        record_resize(&mut history, 1);
        record_resize(&mut history, 2);

        for (dir, id) in [(Undo, 2), (Undo, 1), (Redo, 1), (Redo, 2)] {
            let entry = history.peek(dir).map(|entry| entry.target().0);
            assert_eq!(entry, Some(id));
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
        assert_eq!(history.peek(Redo).map(|entry| entry.target().0), Some(1));
        assert!(history.peek(Undo).is_none());

        record_resize(&mut history, 2);
        assert!(history.peek(Redo).is_none());
        assert_eq!(history.peek(Undo).map(|entry| entry.target().0), Some(2));
    }

    #[test]
    fn width_replay_preserves_dirty_fps() {
        let before = source(1);
        let after = resized(&before);
        let mut draft = after.clone();
        draft.canvas.fps = 48;

        merge_replayed(&mut draft, &after, &before);

        assert_eq!(draft.canvas.width, 1920);
        assert_eq!(draft.stream_size.width, 1920);
        assert_eq!(draft.canvas.fps, 48);
    }
}
