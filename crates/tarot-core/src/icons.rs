//! Session-only, bounded application icon cache. Rasters never enter preferences.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

pub const MAX_PENDING: usize = 32;
pub const MAX_ENTRIES: usize = 256;
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Raster {
    size: [usize; 2],
    rgba: Vec<u8>,
}
impl Raster {
    /// Straight alpha, sRGB. Reject malformed worker output before texture upload.
    pub fn new(size: [usize; 2], rgba: Vec<u8>) -> Option<Self> {
        (size.iter().all(|s| (1..=256).contains(s)) && rgba.len() == size[0] * size[1] * 4)
            .then_some(Self { size, rgba })
    }
    pub fn size(&self) -> [usize; 2] {
        self.size
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

#[derive(Clone, Debug)]
enum Entry {
    /// With the image that is shown until the new one is there.
    Pending(Option<Arc<Raster>>),
    Complete(Option<Arc<Raster>>),
}

#[derive(Clone, Debug, Default)]
pub struct State {
    entries: BTreeMap<String, Entry>,
    completed: VecDeque<String>,
    bytes: usize,
    pending: usize,
    /// To be looked up again.
    stale: BTreeSet<String>,
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Stats {
    pub ready: usize,
    pub missing: usize,
    pub pending: usize,
    pub raster_bytes: usize,
}
impl State {
    pub fn stats(&self) -> Stats {
        let ready = self
            .entries
            .values()
            .filter(|entry| matches!(entry, Entry::Complete(Some(_))))
            .count();
        Stats {
            ready,
            missing: self.entries.len() - ready - self.pending,
            pending: self.pending,
            raster_bytes: self.bytes,
        }
    }
    pub fn image(&self, id: &str) -> Option<&Arc<Raster>> {
        match self.entries.get(id) {
            Some(Entry::Complete(image) | Entry::Pending(image)) => image.as_ref(),
            None => None,
        }
    }
    pub fn needs_load(&self, id: &str) -> bool {
        self.pending < MAX_PENDING
            && match self.entries.get(id) {
                None => true,
                Some(Entry::Complete(_)) => self.stale.contains(id),
                Some(Entry::Pending(_)) => false,
            }
    }
    pub fn begin(&mut self, id: &str) -> bool {
        if !self.needs_load(id) {
            return false;
        }
        self.stale.remove(id);
        let old = match self.entries.remove(id) {
            Some(Entry::Complete(old)) => {
                self.completed.retain(|done| done != id);
                old
            }
            _ => None,
        };
        while self.entries.len() >= MAX_ENTRIES {
            self.evict();
        }
        self.entries.insert(id.to_owned(), Entry::Pending(old));
        self.pending += 1;
        true
    }
    /// Icon files changed: all are looked up again, those under way too.
    pub fn expire(&mut self) {
        self.stale.extend(self.entries.keys().cloned());
    }
    /// One application's entry names another icon now, or none.
    pub(crate) fn changed(&mut self, id: &str, has_icon: bool) {
        match self.entries.get(id) {
            None => {}
            Some(Entry::Complete(image)) if !has_icon => {
                self.bytes -= image.as_ref().map_or(0, |r| r.rgba.len());
                self.entries.remove(id);
                self.completed.retain(|done| done != id);
                self.stale.remove(id);
            }
            Some(_) => {
                self.stale.insert(id.to_owned());
            }
        }
    }
    pub fn stale(&self) -> impl Iterator<Item = &String> {
        self.stale.iter().filter(|id| self.needs_load(id))
    }
    /// Only the matching outstanding request may install a result.
    pub fn complete(&mut self, id: String, image: Option<Raster>) {
        let Some(Entry::Pending(old)) = self.entries.get_mut(&id) else {
            return;
        };
        let old = old.take();
        self.pending -= 1;
        self.bytes -= old.as_ref().map_or(0, |r| r.rgba.len());
        // The same picture stays the same object, so that nothing is uploaded again.
        let image = image.map(|new| match old {
            Some(old) if *old == new => old,
            _ => Arc::new(new),
        });
        let bytes = image.as_ref().map_or(0, |r| r.rgba.len());
        while self.bytes + bytes > MAX_BYTES {
            self.evict();
        }
        self.bytes += bytes;
        self.entries.insert(id.clone(), Entry::Complete(image));
        self.completed.push_back(id);
    }
    fn evict(&mut self) {
        if let Some(id) = self.completed.pop_front()
            && let Some(Entry::Complete(image)) = self.entries.remove(&id)
        {
            self.bytes -= image.map_or(0, |r| r.rgba.len());
            self.stale.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn red() -> Option<Raster> {
        Raster::new([1, 1], vec![255, 0, 0, 255])
    }
    #[test]
    fn an_expired_icon_is_shown_until_its_successor_is_there() {
        let mut s = State::default();
        for id in ["a", "b", "late"] {
            assert!(s.begin(id));
        }
        s.complete("a".into(), red());
        s.complete("b".into(), None);
        let shown = s.image("a").unwrap().clone();
        s.expire();
        assert!(!s.needs_load("late"), "it is under way");
        s.complete("late".into(), red());
        assert_eq!(s.stale().collect::<Vec<_>>(), ["a", "b", "late"]);
        assert!(s.begin("a"));
        assert!(Arc::ptr_eq(s.image("a").unwrap(), &shown));
        s.complete("a".into(), red());
        assert!(
            Arc::ptr_eq(s.image("a").unwrap(), &shown),
            "the same picture"
        );
        assert!(s.begin("late"));
        s.complete("late".into(), None);
        assert!(s.image("late").is_none());
        s.changed("b", false);
        assert_eq!(s.stale().count(), 0);
        s.changed("a", true);
        assert_eq!(s.stale().collect::<Vec<_>>(), ["a"]);
        s.changed("a", false);
        let stats = s.stats();
        assert_eq!(
            (
                stats.ready,
                stats.missing,
                stats.pending,
                stats.raster_bytes
            ),
            (0, 1, 0, 0)
        );
    }
    #[test]
    fn bounded_requests_negative_cache_and_eviction() {
        let mut s = State::default();
        for n in 0..MAX_PENDING {
            assert!(s.begin(&n.to_string()));
        }
        assert!(!s.begin("overflow"));
        assert!(!s.begin("0"));
        for n in 0..MAX_PENDING {
            s.complete(n.to_string(), None);
        }
        assert!(!s.needs_load("0"));
        for n in MAX_PENDING..MAX_ENTRIES + 1 {
            assert!(s.begin(&n.to_string()));
            s.complete(n.to_string(), None);
        }
        assert!(s.needs_load("0"));
        assert_eq!(s.entries.len(), MAX_ENTRIES);
        for n in 0..100 {
            let id = format!("r{n}");
            assert!(s.begin(&id));
            s.complete(id, Raster::new([256, 256], vec![255; 256 * 256 * 4]));
            assert!(s.bytes <= MAX_BYTES);
        }
        assert!(s.image("r0").is_none());
        assert!(s.image("r99").is_some());
        s.complete("unsolicited".into(), Raster::new([1, 1], vec![0; 4]));
        assert!(s.image("unsolicited").is_none());
        assert!(Raster::new([257, 1], vec![0; 1028]).is_none());
        assert!(Raster::new([1, 1], vec![0; 3]).is_none());
    }
}
