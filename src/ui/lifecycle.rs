use super::App;
use crate::history::{Direction, Entry, Playback, PlaybackChange, SavedSource};
use crate::source::Source;

impl App {
    pub(super) fn playback(&self, id: u64) -> Playback {
        match self.runtime.active.get(&id) {
            None => Playback::Stopped,
            Some(a) if a.paused => Playback::Paused,
            Some(_) => Playback::Playing,
        }
    }

    fn set_playback(&mut self, source: &Source, state: Playback) -> Result<(), String> {
        let id = source.id;
        let old = self.playback(id);
        if old == state {
            return Ok(());
        }
        if self.selected == Some(id) {
            self.release_input();
        }
        if self.resize_owner == Some(id) {
            self.cancel_resize();
        }
        match state {
            Playback::Stopped => {
                if self.placed.is_some_and(|(target, _)| target == id) {
                    (self.runtime.api.detach_preview)(id);
                    self.placed = None;
                }
                self.runtime.stop(id);
            }
            Playback::Playing | Playback::Paused => {
                if old == Playback::Stopped {
                    self.runtime.start(source, self.session.doc.transparent)?;
                    self.session.missing.remove(&source.key);
                }
                if self.playback(id) != state {
                    self.runtime.set_paused(id, state == Playback::Paused);
                }
            }
        }
        if self.selected == Some(id) {
            self.preview = None;
            self.last_preview = None;
        }
        Ok(())
    }

    fn remember_lifecycle(&mut self) {
        self.remember_running();
        self.schedule_workspace();
    }

    pub(super) fn change_playback(&mut self, id: u64, after: Playback) {
        let before = self.playback(id);
        let Some(source) = self
            .session
            .doc
            .sources
            .iter()
            .find(|s| s.id == id)
            .cloned()
        else {
            return;
        };
        if before == after {
            return;
        }
        if let Err(error) = self.set_playback(&source, after) {
            self.notice = error;
            return;
        }
        self.history.push(Entry::Playback {
            focus: id,
            label: source.label,
            changes: vec![PlaybackChange { id, before, after }],
        });
        self.remember_lifecycle();
    }

    pub(super) fn toggle_all_paused(&mut self) {
        let resume = self.runtime.active.values().any(|a| a.paused);
        let after = if resume {
            Playback::Playing
        } else {
            Playback::Paused
        };
        let changes: Vec<_> = self
            .runtime
            .active
            .keys()
            .filter_map(|&id| {
                let before = self.playback(id);
                (before != after).then_some(PlaybackChange { id, before, after })
            })
            .collect();
        let Some(first) = changes.first() else { return };
        let focus = self
            .selected
            .filter(|id| changes.iter().any(|c| c.id == *id))
            .unwrap_or(first.id);
        let label = self
            .session
            .doc
            .sources
            .iter()
            .find(|s| s.id == focus)
            .unwrap()
            .label
            .clone();
        self.release_input();
        self.runtime.pause_all();
        self.history.push(Entry::Playback {
            focus,
            label,
            changes,
        });
        self.remember_lifecycle();
    }

    fn snapshot_source(&self, id: u64) -> Option<SavedSource> {
        let index = self.session.doc.sources.iter().position(|s| s.id == id)?;
        Some(SavedSource {
            source: self.session.doc.sources[index].clone(),
            index,
            playback: self.playback(id),
            draft: self.drafts.get(&id).cloned(),
            previous_selection: self.selected,
        })
    }

    pub(super) fn record_insertion(&mut self, id: u64) {
        let source = self.snapshot_source(id).expect("just inserted source");
        self.history.push(Entry::Added(source));
        self.select(Some(id));
        self.remember_lifecycle();
    }

    fn remove_source(&mut self, saved: &SavedSource, preferred: Option<u64>) -> Result<(), String> {
        let id = saved.source.id;
        let index = self
            .session
            .doc
            .sources
            .iter()
            .position(|s| s.id == id)
            .ok_or("The source no longer exists.")?;
        self.set_playback(&saved.source, Playback::Stopped)?;
        self.session.doc.sources.remove(index);
        self.drafts.remove(&id);
        if self.selected == Some(id) {
            let remaining = &self.session.doc.sources;
            let next = preferred
                .filter(|target| remaining.iter().any(|s| s.id == *target))
                .or_else(|| {
                    remaining
                        .get(index)
                        .or_else(|| remaining.last())
                        .map(|s| s.id)
                });
            self.select(next);
        }
        Ok(())
    }

    pub(super) fn delete_source(&mut self, id: u64) {
        let Some(saved) = self.snapshot_source(id) else {
            return;
        };
        if let Err(error) = self.remove_source(&saved, None) {
            self.notice = error;
            return;
        }
        self.history.push(Entry::Deleted(saved));
        self.remember_lifecycle();
    }

    pub(super) fn replay_lifecycle(&mut self, entry: &Entry, dir: Direction) -> Result<(), String> {
        let undo = matches!(dir, Direction::Undo);
        match entry {
            Entry::Added(saved) | Entry::Deleted(saved) => {
                let id = saved.source.id;
                if matches!(entry, Entry::Deleted(_)) == undo {
                    if self.session.doc.sources.iter().any(|s| s.id == id) {
                        return Err("Source ID already in use.".into());
                    }
                    // Starting a previously live source can fail. Keep the list and history
                    // unchanged until the browser has accepted the request.
                    self.set_playback(&saved.source, saved.playback)?;
                    let index = saved.index.min(self.session.doc.sources.len());
                    self.session.doc.sources.insert(index, saved.source.clone());
                    if let Some(draft) = &saved.draft {
                        self.drafts.insert(id, draft.clone());
                    }
                    self.select(Some(id));
                } else {
                    let draft = self.drafts.get(&id).cloned();
                    self.remove_source(saved, saved.previous_selection)?;
                    if let Some(Entry::Added(s) | Entry::Deleted(s)) = self.history.peek_mut(dir) {
                        s.draft = draft;
                    }
                }
            }
            Entry::Playback { focus, changes, .. } => {
                // Group entries only pause or resume already-running pages. Starts and
                // stops are single-source entries, so a failed start cannot partially replay a group.
                let targets = changes
                    .iter()
                    .map(|c| {
                        let source = self
                            .session
                            .doc
                            .sources
                            .iter()
                            .find(|s| s.id == c.id)
                            .ok_or("The source no longer exists.")?
                            .clone();
                        Ok((source, if undo { c.before } else { c.after }))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                for (source, state) in targets {
                    self.set_playback(&source, state)?;
                }
                self.select(Some(*focus));
            }
            Entry::Edit { .. } => unreachable!(),
        }
        self.remember_lifecycle();
        Ok(())
    }
}
