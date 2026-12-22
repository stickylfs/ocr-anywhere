use ocr_anywhere::history::storage::HistoryStore;
use std::path::PathBuf;

/// History file in the temporary folder, deleted when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str) -> Self {
        let file = format!("ocr_test_{name}_{}.dat", std::process::id());
        Self(std::env::temp_dir().join(file))
    }

    fn open(&self, max_entries: usize) -> HistoryStore {
        HistoryStore::new(self.0.clone(), max_entries)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn texts(store: &HistoryStore) -> Vec<&str> {
    store.entries.iter().map(|e| e.text.as_str()).collect()
}

#[test]
fn test_history_add_prune_and_reload() {
    let file = TempFile::new("prune");
    let mut store = file.open(3);
    for text in ["Clip 1", "Clip 2", "Clip 3", "Clip 4"] {
        store.add_entry(text.to_string()).unwrap();
    }
    // Newest first; the oldest one is dropped.
    assert_eq!(texts(&store), ["Clip 4", "Clip 3", "Clip 2"]);
    assert_eq!(texts(&file.open(3)), ["Clip 4", "Clip 3", "Clip 2"]);
}

#[test]
fn test_history_delete_and_clear() {
    let file = TempFile::new("delete");
    let mut store = file.open(10);
    store.add_entry("Entry to keep".to_string()).unwrap();
    store.add_entry("Entry to delete".to_string()).unwrap();

    let id = store.entries[0].id.clone();
    assert!(store.delete_entry(&id));
    assert!(!store.delete_entry(&id));
    assert_eq!(texts(&store), ["Entry to keep"]);

    store.clear().unwrap();
    assert!(file.open(10).entries.is_empty());
}
