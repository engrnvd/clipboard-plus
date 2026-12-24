//! What was deleted and when, so that another device's copy goes too. No Windows
//! calls.

use std::{fs, io, path::Path};

/// SHA-256 of an entry's frame type and content, as docs/sync.md has it.
pub type Digest = [u8; 32];

/// Deletions beyond this are forgotten, oldest first.
pub const MAX_DELETED: usize = 200;

/// Oldest first.
#[derive(Debug, Default)]
pub struct Deleted(Vec<(Digest, u64)>);

impl Deleted {
    /// A missing or unreadable file is an empty record.
    pub fn load(path: &Path) -> Deleted {
        let saved = fs::read(path).ok();
        Deleted(
            saved
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default(),
        )
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, serde_json::to_vec(&self.0)?)
    }

    pub fn list(&self) -> &[(Digest, u64)] {
        &self.0
    }

    /// Records a deletion at `at`, in milliseconds since 1970.
    pub fn add(&mut self, digest: Digest, at: u64) {
        let earlier = self.0.iter().find(|d| d.0 == digest).map_or(0, |d| d.1);
        self.remove(&digest);
        let at = at.max(earlier);
        let place = self.0.partition_point(|d| d.1 <= at);
        self.0.insert(place, (digest, at));
        if self.0.len() > MAX_DELETED {
            self.0.remove(0);
        }
    }

    /// Forgets a deletion, because the thing was copied again. True if there was one.
    pub fn remove(&mut self, digest: &Digest) -> bool {
        let before = self.0.len();
        self.0.retain(|d| d.0 != *digest);
        self.0.len() != before
    }

    /// Whether an entry copied at `at` has been deleted since.
    pub fn covers(&self, digest: &Digest, at: u64) -> bool {
        self.0.iter().any(|d| d.0 == *digest && at <= d.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_only_what_was_copied_before_the_deletion() {
        let mut deleted = Deleted::default();
        deleted.add([1; 32], 100);
        deleted.add([1; 32], 50);
        assert!(deleted.covers(&[1; 32], 100));
        assert!(!deleted.covers(&[1; 32], 101));
        assert!(!deleted.covers(&[2; 32], 1));
        assert!(deleted.remove(&[1; 32]));
        assert!(!deleted.covers(&[1; 32], 1));
    }

    #[test]
    fn forgets_the_oldest() {
        let mut deleted = Deleted::default();
        for n in 0..=MAX_DELETED {
            deleted.add([n as u8; 32], n as u64);
        }
        assert_eq!(deleted.list().len(), MAX_DELETED);
        assert!(!deleted.covers(&[0; 32], 0));
    }
}
