//! Clipboard history, independent of any platform or UI.

use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

/// Unpinned items beyond this are dropped, oldest first. Pinned items are never dropped.
pub const MAX_RECENT: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub text: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tab {
    Recent,
    Pinned,
}

impl Tab {
    pub fn other(self) -> Tab {
        match self {
            Tab::Recent => Tab::Pinned,
            Tab::Pinned => Tab::Recent,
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
        let pinned = tab == Tab::Pinned;
        (0..self.items.len())
            .filter(|&i| self.items[i].pinned == pinned)
            .collect()
    }

    /// Records newly copied text. Returns false if it is empty or already known.
    pub fn add(&mut self, text: String) -> bool {
        if text.is_empty() || self.items.iter().any(|item| item.text == text) {
            return false;
        }
        self.items.insert(
            0,
            Item {
                text,
                pinned: false,
            },
        );
        let mut recent = 0;
        self.items.retain(|item| {
            if !item.pinned {
                recent += 1;
            }
            item.pinned || recent <= MAX_RECENT
        });
        true
    }

    pub fn set_pinned(&mut self, index: usize, pinned: bool) {
        if let Some(item) = self.items.get_mut(index) {
            item.pinned = pinned;
        }
    }

    pub fn remove(&mut self, index: usize) -> Option<Item> {
        (index < self.items.len()).then(|| self.items.remove(index))
    }

    pub fn position(&self, text: &str) -> Option<usize> {
        self.items.iter().position(|item| item.text == text)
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
        assert!(history.add("a".into()));
        assert!(history.add("b".into()));
        assert!(!history.add("a".into()));
        assert!(!history.add(String::new()));
        assert_eq!(texts(&history, Tab::Recent), ["b", "a"]);
    }

    #[test]
    fn caps_recent_but_keeps_pinned() {
        let mut history = History::default();
        history.add("keep".into());
        history.set_pinned(0, true);
        for n in 0..MAX_RECENT + 5 {
            history.add(n.to_string());
        }
        assert_eq!(history.indices(Tab::Recent).len(), MAX_RECENT);
        assert_eq!(texts(&history, Tab::Pinned), ["keep"]);
        assert_eq!(history.position("0"), None);
    }

    #[test]
    fn survives_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("cbp-test-{}", std::process::id()));
        let path = dir.join("history.json");
        let mut history = History::default();
        history.add("line one\nline two ✓".into());
        history.set_pinned(0, true);
        history.save(&path).unwrap();
        history.save(&path).unwrap(); // replacing an existing file must work
        assert_eq!(History::load(&path).items, history.items);

        fs::write(&path, "not json").unwrap();
        assert!(History::load(&path).items.is_empty());
        assert!(path.with_extension("json.bad").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
