//! Clipboard history, independent of any platform or UI.

use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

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
        match serde_json::from_slice(&bytes) {
            Ok(items) => History { items },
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
        })
    }

    /// As `add_text`, for an image.
    pub fn add_image(&mut self, image: Image) -> Option<Vec<Item>> {
        self.add(Item {
            text: String::new(),
            image: Some(image),
            pinned: false,
        })
    }

    fn add(&mut self, new: Item) -> Option<Vec<Item>> {
        if self.position(&new).is_some() {
            return None;
        }
        self.items.insert(0, new);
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
        Some(dropped)
    }

    pub fn set_pinned(&mut self, index: usize, pinned: bool) {
        if let Some(item) = self.items.get_mut(index) {
            item.pinned = pinned;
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
