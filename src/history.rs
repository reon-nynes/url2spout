use crate::source::Source;
use std::collections::VecDeque;

const HISTORY_BYTES: usize = 16 * 1024 * 1024;

// Include heap-backed fields as well as each entry's inline storage.
fn source_bytes(s: &Source) -> usize {
    s.key.capacity()
        + s.address.capacity()
        + s.label.capacity()
        + s.name.capacity()
        + s.css.capacity()
        + s.base_dir.as_ref().map_or(0, |p| p.capacity())
}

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
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + match self {
                Self::Edit { before, after } => source_bytes(before) + source_bytes(after),
                Self::Added(s) | Self::Deleted(s) => {
                    source_bytes(&s.source) + s.draft.as_ref().map_or(0, source_bytes)
                }
                Self::Playback { label, changes, .. } => {
                    label.capacity() + changes.capacity() * size_of::<PlaybackChange>()
                }
            }
    }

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
    undo: VecDeque<Entry>,
    redo: VecDeque<Entry>,
    bytes: usize,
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
        self.bytes = self.undo.iter().chain(&self.redo).map(Entry::bytes).sum();
        self.trim();
    }

    fn trim(&mut self) {
        while self.bytes > HISTORY_BYTES {
            let oldest = self
                .undo
                .pop_front()
                .or_else(|| self.redo.pop_front())
                .unwrap();
            self.bytes -= oldest.bytes();
        }
    }

    pub fn record(&mut self, before: Source, after: Source) {
        assert_eq!(before.id, after.id);
        if before != after {
            self.push(Entry::Edit { before, after });
        }
    }

    pub fn push(&mut self, entry: Entry) {
        self.bytes -= self.redo.drain(..).map(|e| e.bytes()).sum::<usize>();
        self.bytes += entry.bytes();
        self.undo.push_back(entry);
        self.trim();
    }

    pub(crate) fn set_replay_draft(&mut self, dir: Direction, draft: Option<Source>) {
        let entry = match dir {
            Direction::Undo => self.undo.back_mut(),
            Direction::Redo => self.redo.back_mut(),
        };
        if let Some(Entry::Added(s) | Entry::Deleted(s)) = entry {
            self.bytes -= s.draft.as_ref().map_or(0, source_bytes);
            self.bytes += draft.as_ref().map_or(0, source_bytes);
            s.draft = draft;
            // The caller moves this entry to the other stack before trimming.
        }
    }

    pub fn peek(&self, dir: Direction) -> Option<&Entry> {
        match dir {
            Direction::Undo => self.undo.back(),
            Direction::Redo => self.redo.back(),
        }
    }

    pub fn advance(&mut self, dir: Direction) {
        let (from, to) = match dir {
            Direction::Undo => (&mut self.undo, &mut self.redo),
            Direction::Redo => (&mut self.redo, &mut self.undo),
        };
        if let Some(entry) = from.pop_back() {
            to.push_back(entry);
            self.trim();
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
    fn large_data_urls_evict_old_edits_and_keep_recent_redo() {
        let mut history = History::default();
        let mut before = source(1);
        before.address = format!("data:text/html,{}", "x".repeat(1024 * 1024));
        for n in 1..=12 {
            let mut after = before.clone();
            after.label = n.to_string();
            history.record(before, after.clone());
            before = after;
        }
        let mut labels = Vec::new();
        while let Some(entry) = history.peek(Undo) {
            labels.push(entry.target().1.to_string());
            history.advance(Undo);
        }
        assert_eq!(labels.first().unwrap(), "12");
        assert!(labels.len() >= 2 && labels.len() <= 7, "{labels:?}");
        for label in labels.iter().rev() {
            assert_eq!(history.peek(Redo).unwrap().target().1, label);
            history.advance(Redo);
        }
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
