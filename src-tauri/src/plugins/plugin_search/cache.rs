//! Answers kept for a day, in memory and in `plugin-search-cache.json`, so the same sentence (a
//! revision, a second try) does not ask the service again.
//!
//! The key is the sha256 of the normalized sentence, `k` and the head `seq`: the file holds
//! hashes and the service's signed answers, never the sentence. A new head `seq` is another
//! key, so a catalog change empties the cache in effect. What is read back is verified again.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::super::catalog;

/// How long an answer is used.
pub(super) const TTL_SECONDS: u64 = 24 * 60 * 60;
/// Most answers kept.
const MAX_ENTRIES: usize = 200;
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// One item as the service answered it: the signed statement and the unsigned extras.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub(super) struct RawItem {
    pub statement: String,
    pub signature: String,
    #[serde(default)]
    pub score: f64,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Entry {
    key: String,
    saved_at: u64,
    items: Vec<RawItem>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct File {
    entries: Vec<Entry>,
}

#[derive(Debug)]
pub(super) struct SearchCache {
    path: PathBuf,
    entries: Vec<Entry>,
    loaded: bool,
}

/// What an answer holds, as part of its key: answers saved before the pre-release-only plugins
/// were asked for (`2`) are not read again.
const ANSWER_SHAPE: u32 = 2;

/// The key of one question.
pub(super) fn key(normalized_query: &str, k: usize, head_seq: u64) -> String {
    let digest = Sha256::digest(format!("{normalized_query}\n{k}\n{head_seq}\n{ANSWER_SHAPE}").as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl SearchCache {
    pub fn new(path: &Path) -> Self {
        Self { path: path.to_path_buf(), entries: Vec::new(), loaded: false }
    }

    /// The items saved under `key` less than a day before `now` (Unix seconds).
    pub fn get(&mut self, key: &str, now: u64) -> Option<Vec<RawItem>> {
        self.load();
        self.entries
            .iter()
            .find(|entry| entry.key == key && now.saturating_sub(entry.saved_at) < TTL_SECONDS)
            .map(|entry| entry.items.clone())
    }

    /// Saves `items` under `key`; the oldest and the expired ones make room.
    pub fn put(&mut self, key: String, now: u64, items: Vec<RawItem>) {
        self.load();
        self.entries.retain(|entry| entry.key != key && now.saturating_sub(entry.saved_at) < TTL_SECONDS);
        self.entries.push(Entry { key, saved_at: now, items });
        if self.entries.len() > MAX_ENTRIES {
            let extra = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..extra);
        }
        self.save();
    }

    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let Ok(metadata) = std::fs::metadata(&self.path) else { return };
        if metadata.len() > MAX_FILE_BYTES {
            log::warn!("ignoring the plugin search cache {}: it is too large", self.path.display());
            return;
        }
        let Ok(bytes) = std::fs::read(&self.path) else { return };
        match serde_json::from_slice::<File>(&bytes) {
            Ok(file) => self.entries = file.entries,
            Err(error) => log::warn!("ignoring the unreadable plugin search cache {}: {error}", self.path.display()),
        }
    }

    fn save(&self) {
        let file = File { entries: self.entries.clone() };
        match serde_json::to_vec(&file) {
            Ok(bytes) => catalog::write_cache(&self.path, &bytes),
            Err(error) => log::warn!("could not save the plugin search cache: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> RawItem {
        RawItem { statement: format!("statement of {name}"), signature: "sig".to_owned(), score: 0.5, reason: None }
    }

    #[test]
    fn an_answer_is_used_for_a_day_and_not_after() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = SearchCache::new(&directory.path().join("cache.json"));
        let key = key("kabari saya kalau ada gempa", 8, 10);
        cache.put(key.clone(), 1_000, vec![item("bmkg")]);
        assert_eq!(cache.get(&key, 1_000 + TTL_SECONDS - 1), Some(vec![item("bmkg")]));
        assert_eq!(cache.get(&key, 1_000 + TTL_SECONDS), None);
    }

    #[test]
    fn another_head_seq_count_or_sentence_is_another_key() {
        let base = key("gempa", 8, 10);
        assert_ne!(base, key("gempa", 8, 11), "a new head empties the cache in effect");
        assert_ne!(base, key("gempa", 6, 10));
        assert_ne!(base, key("cuaca", 8, 10));
    }

    #[test]
    fn the_file_holds_hashes_and_answers_but_never_the_sentence() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cache.json");
        let sentence = "kabari saya kalau ada gempa di jakarta";
        let key = key(sentence, 8, 10);
        SearchCache::new(&path).put(key.clone(), 5, vec![item("bmkg")]);

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("gempa"), "the sentence is not saved: {text}");
        assert!(text.contains(&key));
        let mut reopened = SearchCache::new(&path);
        assert_eq!(reopened.get(&key, 6), Some(vec![item("bmkg")]), "kept across restarts");
    }

    #[test]
    fn at_most_200_answers_are_kept_and_the_oldest_go_first() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = SearchCache::new(&directory.path().join("cache.json"));
        for number in 0..(MAX_ENTRIES + 5) {
            cache.put(format!("key-{number}"), 100 + number as u64, vec![item("x")]);
        }
        assert_eq!(cache.get("key-0", 200), None);
        assert_eq!(cache.get("key-4", 200), None);
        assert!(cache.get("key-5", 200).is_some());
        assert!(cache.get(&format!("key-{}", MAX_ENTRIES + 4), 200).is_some());
    }

    #[test]
    fn an_unreadable_file_is_ignored() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cache.json");
        std::fs::write(&path, b"not json").unwrap();
        let mut cache = SearchCache::new(&path);
        assert_eq!(cache.get("anything", 1), None);
        cache.put("k".to_owned(), 1, vec![item("x")]);
        assert!(cache.get("k", 2).is_some());
    }
}
