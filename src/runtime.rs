use crate::{
    native::{Api, Stats},
    source::Source,
};
use std::collections::BTreeMap;
pub struct Active {
    pub stats: Stats,
    pub paused: bool,
}
pub struct Runtime {
    pub api: &'static Api,
    pub active: BTreeMap<u64, Active>,
}
impl Runtime {
    pub fn start(&mut self, s: &Source, transparent: bool) -> Result<(), String> {
        if self.active.contains_key(&s.id) {
            return Ok(());
        }
        let stats = self.api.start(s, transparent)?;
        self.active.insert(
            s.id,
            Active {
                stats,
                paused: false,
            },
        );
        Ok(())
    }
    pub fn stop(&mut self, id: u64) {
        if self.active.remove(&id).is_some() {
            (self.api.close)(id);
        }
    }
    pub fn pause_all(&mut self) {
        let resume = self.active.values().any(|a| a.paused);
        for (&id, active) in &mut self.active {
            if resume && !active.paused {
                continue;
            }
            active.paused = !resume;
            (self.api.pause)(id, (!resume).into());
        }
    }
    pub fn refresh(&mut self) {
        for (&id, active) in &mut self.active {
            active.stats = self.api.snapshot(id);
        }
    }
    pub fn apply(&mut self, old: &Source, new: &Source, transparent: bool) -> Result<(), String> {
        new.validate()?;
        if !self.active.contains_key(&old.id) {
            return Ok(());
        }
        if old.name.trim() != new.name.trim() {
            let paused = self.active[&old.id].paused;
            self.stop(old.id);
            if let Err(error) = self.start(new, transparent) {
                self.start(old, transparent)
                    .map_err(|restore| format!("{error}. Could not restore source: {restore}"))?;
                if paused {
                    self.set_paused(old.id, true);
                }
                return Err(error);
            }
            if paused {
                self.set_paused(new.id, true);
            }
        } else {
            if old.address != new.address {
                self.api.navigate(new)?;
            }
            let c = new.canvas;
            if c != old.canvas || new.stream_size != old.stream_size {
                (self.api.resize)(new.id, new.into(), c.fps, c.scale);
            }
            if old.css != new.css {
                self.api.css(new, transparent);
            }
        }
        Ok(())
    }
    pub fn set_paused(&mut self, id: u64, paused: bool) {
        if let Some(active) = self.active.get_mut(&id) {
            (self.api.pause)(id, paused.into());
            active.paused = paused;
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        for &id in self.active.keys() {
            (self.api.close)(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::test_backend::{Event, API, EVENTS};
    use crate::source::Canvas;

    #[test]
    fn paused_url_edit_and_undo_keep_the_registered_sender() {
        let mut runtime = Runtime {
            api: &API,
            active: BTreeMap::new(),
        };
        let old = Source::new(1, "https://example.org/a", Canvas::default());
        let mut new = old.clone();
        new.address = "https://example.org/b".into();
        new.name = format!("  {}  ", old.name);
        runtime.start(&old, true).unwrap();
        runtime.set_paused(1, true);
        runtime.apply(&old, &new, true).unwrap();
        runtime.apply(&new, &old, true).unwrap();
        assert!(runtime.active[&1].paused);
        EVENTS.with_borrow(|events| {
            assert_eq!(
                events,
                &[
                    Event::Open(1),
                    Event::Navigate(1, new.address.clone()),
                    Event::Navigate(1, old.address.clone())
                ]
            )
        });
    }
}
