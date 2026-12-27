//! Transport-local state. The lifetime is the current physical attachment
//! and library revision, even if the OS later reuses the exact same HID path.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

struct Entry<T> {
    revision: u64,
    data: Arc<Mutex<T>>,
}

pub(super) struct Attached<T>(Mutex<BTreeMap<String, Entry<T>>>);

impl<T: Default> Attached<T> {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    /// Return a handle, not a registry lock. Slow devices cannot block
    /// unrelated readers. Detached handles can never repopulate the registry.
    pub(super) fn get(&self, path: String) -> Arc<Mutex<T>> {
        self.at(path, super::custom::native::revision())
    }

    fn at(&self, path: String, revision: u64) -> Arc<Mutex<T>> {
        let fresh = || Entry {
            revision,
            data: Arc::default(),
        };
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let entry = entries.entry(path).or_insert_with(fresh);
        if entry.revision != revision {
            *entry = fresh();
        }
        Arc::clone(&entry.data)
    }

    pub(super) fn forget(&self, path: &str) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(path);
    }

    pub(super) fn sync(&self, present: &impl Fn(&String) -> bool) {
        let revision = super::custom::native::revision();
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|key, e| e.revision == revision && present(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replug_and_rule_edits_detach_old_writers_without_touching_other_handles() {
        let live = Attached::<u8>::new();
        let a = live.get("receiver-a".into());
        let b = live.get("receiver-b".into());
        let mut slow = a.lock().unwrap();
        *slow = 13;
        *b.lock().unwrap() = 42;
        live.sync(&|p| p == "receiver-b");
        let replug = live.get("receiver-a".into());
        *slow = 91;
        assert_eq!(*replug.lock().unwrap(), 0);
        assert!(Arc::ptr_eq(&live.get("receiver-b".into()), &b));
        let old = live.at("rule".into(), 2);
        let fresh = live.at("rule".into(), 3);
        *old.lock().unwrap() = 9;
        assert_eq!(*fresh.lock().unwrap(), 0);
        live.forget("receiver-a");
        assert!(!Arc::ptr_eq(&live.get("receiver-a".into()), &replug));
        assert_eq!(*live.get("receiver-b".into()).lock().unwrap(), 42);
    }
}
