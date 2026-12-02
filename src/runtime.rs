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
        if old.address != new.address || old.name != new.name {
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
            let c = new.canvas;
            if c != old.canvas {
                (self.api.resize)(new.id, c.width, c.height, c.fps, c.scale);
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
