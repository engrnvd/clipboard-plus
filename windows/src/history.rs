//! Clipboard history, independent of any platform or UI.

use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// Unpinned items beyond this are dropped, oldest first. Pinned items are never dropped.
pub const MAX_RECENT: usize = 20;

/// A copied image. Its pixels live in files named after `id`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub id: u64,
    pub width: u32,
    pub height: u32,
}

/// Either text or an image; `text` is empty for an image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Image>,
    pub pinned: bool,
    /// When it was last pinned or unpinned, or 0 if never, so that the latest
    /// change wins between devices.
    #[serde(default)]
    pub pinned_at: u64,
    /// When it was copied, in milliseconds since 1970, to order entries from two devices.
    #[serde(default)]
    pub at: u64,
}

/// The time now, as `Item::at` counts it.
pub fn now() -> u64 {
    millis(SystemTime::now())
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Item {
    /// Whether two items hold the same thing, pinned or not.
    pub fn same_content(&self, other: &Item) -> bool {
        self.text == other.text && self.image.map(|i| i.id) == other.image.map(|i| i.id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tab {
    Recent,
    Pinned,
    /// Shows no items, nor does `Help`.
    Sync,
    Help,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Recent, Tab::Pinned, Tab::Sync, Tab::Help];

    /// The tab `step` places to the right, wrapping around.
    pub fn step(self, step: isize) -> Tab {
        let here = Tab::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Tab::ALL[(here as isize + step).rem_euclid(Tab::ALL.len() as isize) as usize]
    }
}

/// Histories saved before entries had times get them from the file's age.
fn date(items: &mut [Item], path: &Path) {
    let saved = fs::metadata(path)
        .and_then(|m| m.modified())
        .map_or(0, millis);
    for (place, item) in items.iter_mut().enumerate() {
        if item.at == 0 {
            item.at = saved.saturating_sub(place as u64 * 1000);
        }
    }
}

/// Newest item first.
#[derive(Debug, Default)]
pub struct History {
    items: Vec<Item>,
}

impl History {
    /// A missing file is an empty history. An unreadable one is moved aside, so
    /// that the next save does not destroy it.
    pub fn load(path: &Path) -> History {
        let Ok(bytes) = fs::read(path) else {
            return History::default();
        };
        match serde_json::from_slice::<Vec<Item>>(&bytes) {
            Ok(mut items) => {
                date(&mut items, path);
                History { items }
            }
            Err(_) => {
                let _ = fs::rename(path, path.with_extension("json.bad"));
                History::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec(&self.items)?)?;
        fs::rename(tmp, path)
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn get(&self, index: usize) -> Option<&Item> {
        self.items.get(index)
    }

    /// Indices of the items shown on a tab, in display order.
    pub fn indices(&self, tab: Tab) -> Vec<usize> {
        if matches!(tab, Tab::Sync | Tab::Help) {
            return Vec::new();
        }
        let pinned = tab == Tab::Pinned;
        (0..self.items.len())
            .filter(|&i| self.items[i].pinned == pinned)
            .collect()
    }

    /// Records newly copied text. Returns None if it is empty or already known,
    /// and otherwise the items that dropped off the end.
    pub fn add_text(&mut self, text: String) -> Option<Vec<Item>> {
        if text.is_empty() {
            return None;
        }
        self.add(Item {
            text,
            image: None,
            pinned: false,
            pinned_at: 0,
            at: now(),
        })
    }

    /// As `add_text`, for an image.
    pub fn add_image(&mut self, image: Image) -> Option<Vec<Item>> {
        self.add(Item {
            text: String::new(),
            image: Some(image),
            pinned: false,
            pinned_at: 0,
            at: now(),
        })
    }

    fn add(&mut self, new: Item) -> Option<Vec<Item>> {
        if self.position(&new).is_some() {
            return None;
        }
        self.items.insert(0, new);
        Some(self.trim())
    }

    /// Takes in an entry from another device, in its place by time. Returns None
    /// if nothing changed, and otherwise what dropped off the end, which may be
    /// the new entry itself.
    pub fn merge(&mut self, new: Item) -> Option<Vec<Item>> {
        if let Some(index) = self.position(&new) {
            // A pin chosen here is only changed by a later choice, in `apply_pin`.
            let old = &mut self.items[index];
            let pin = new.pinned && !old.pinned && old.pinned_at == 0;
            old.pinned |= pin;
            return pin.then(Vec::new);
        }
        let index = self.items.iter().position(|item| item.at < new.at);
        self.items.insert(index.unwrap_or(self.items.len()), new);
        Some(self.trim())
    }

    fn trim(&mut self) -> Vec<Item> {
        let mut recent = 0;
        let mut dropped = Vec::new();
        self.items.retain(|item| {
            recent += usize::from(!item.pinned);
            let keep = item.pinned || recent <= MAX_RECENT;
            if !keep {
                dropped.push(item.clone());
            }
            keep
        });
        dropped
    }

    /// Pins or unpins. False if it already was so.
    pub fn set_pinned(&mut self, index: usize, pinned: bool) -> bool {
        match self.items.get_mut(index) {
            Some(item) if item.pinned != pinned => {
                item.pinned = pinned;
                item.pinned_at = now();
                true
            }
            _ => false,
        }
    }

    /// Takes another device's choice, if it is newer. True if anything changed.
    pub fn apply_pin(&mut self, index: usize, pinned: bool, at: u64) -> bool {
        match self.items.get_mut(index) {
            Some(item) if at > item.pinned_at => {
                item.pinned = pinned;
                item.pinned_at = at;
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, index: usize) -> Option<Item> {
        (index < self.items.len()).then(|| self.items.remove(index))
    }

    pub fn position(&self, wanted: &Item) -> Option<usize> {
        self.items.iter().position(|item| item.same_content(wanted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_pin_wins() {
        let mut history = History::default();
        history.add_text("a".into());
        assert!(history.set_pinned(0, true));
        assert!(!history.set_pinned(0, true));
        let at = history.items[0].pinned_at;
        assert!(!history.apply_pin(0, false, at - 1));
        assert!(history.apply_pin(0, false, at + 1));
        // A stale copy of the entry does not pin it again.
        let stale = Item {
            pinned: true,
            ..history.items[0].clone()
        };
        assert!(history.merge(stale).is_none());
        assert!(!history.items[0].pinned);
    }

    fn texts(history: &History, tab: Tab) -> Vec<&str> {
        history
            .indices(tab)
            .into_iter()
            .map(|i| history.get(i).unwrap().text.as_str())
            .collect()
    }

    #[test]
    fn newest_first_without_duplicates_or_empties() {
        let mut history = History::default();
        assert!(history.add_text("a".into()).is_some());
        assert!(history.add_text("b".into()).is_some());
        assert!(history.add_text("a".into()).is_none());
        assert!(history.add_text(String::new()).is_none());
        assert_eq!(texts(&history, Tab::Recent), ["b", "a"]);
    }

    #[test]
    fn merges_another_history_by_time() {
        let item = |text: &str, pinned, at| Item {
            text: text.into(),
            image: None,
            pinned,
            pinned_at: 0,
            at,
        };
        let mut history = History::default();
        history.merge(item("old", false, 10));
        history.merge(item("new", false, 30));
        history.merge(item("middle", false, 20));
        assert_eq!(texts(&history, Tab::Recent), ["new", "middle", "old"]);
        assert_eq!(history.merge(item("old", false, 40)), None);
        assert_eq!(history.merge(item("old", true, 40)), Some(vec![]));
        assert_eq!(texts(&history, Tab::Pinned), ["old"]);
        for n in 0..MAX_RECENT as u64 {
            history.merge(item(&n.to_string(), false, 100 + n));
        }
        // Older than everything in a full list, so it does not get in.
        let stale = item("stale", false, 1);
        assert_eq!(history.merge(stale.clone()), Some(vec![stale]));
    }

    #[test]
    fn caps_recent_but_keeps_pinned() {
        let mut history = History::default();
        history.add_text("keep".into());
        history.set_pinned(0, true);
        for n in 0..MAX_RECENT + 5 {
            history.add_text(n.to_string());
        }
        assert_eq!(history.indices(Tab::Recent).len(), MAX_RECENT);
        assert_eq!(texts(&history, Tab::Pinned), ["keep"]);
        assert!(!texts(&history, Tab::Recent).contains(&"0"));
    }

    #[test]
    fn images_share_the_limit_and_report_what_dropped() {
        let image = |id| Image {
            id,
            width: 1,
            height: 1,
        };
        let mut history = History::default();
        assert_eq!(history.add_image(image(1)), Some(vec![]));
        assert_eq!(history.add_image(image(1)), None);
        assert_eq!(history.add_image(image(2)), Some(vec![]));
        for n in 0..MAX_RECENT - 1 {
            history.add_text(n.to_string());
        }
        assert_eq!(history.indices(Tab::Recent).len(), MAX_RECENT);
        let dropped = history.add_text("last".into()).unwrap();
        assert_eq!(dropped[0].image, Some(image(2)));
    }

    #[test]
    fn tabs_wrap_and_help_has_no_items() {
        assert_eq!(Tab::Recent.step(-1), Tab::Help);
        assert_eq!(Tab::Help.step(1), Tab::Recent);
        let mut history = History::default();
        history.add_text("a".into());
        assert!(history.indices(Tab::Help).is_empty());
    }

    #[test]
    fn survives_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("cbp-test-{}", std::process::id()));
        let path = dir.join("history.json");
        let mut history = History::default();
        history.add_text("line one\nline two ✓".into());
        history.add_image(Image {
            id: u64::MAX,
            width: 2,
            height: 3,
        });
        history.set_pinned(0, true);
        history.save(&path).unwrap();
        history.save(&path).unwrap(); // replacing an existing file must work
        assert_eq!(History::load(&path).items, history.items);

        // Files written before images existed still load.
        fs::write(&path, r#"[{"text":"old","pinned":true}]"#).unwrap();
        assert_eq!(History::load(&path).items[0].text, "old");

        fs::write(&path, "not json").unwrap();
        assert!(History::load(&path).items.is_empty());
        assert!(path.with_extension("json.bad").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
