//! Cache LRU borné en octets, invalidé par la date et la taille du fichier.
use crate::provider::Rendered;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub page: u32,
    pub max_edge: u32,
}

/// Peu d'entrées et un parcours linéaire : plus simple et plus compact qu'une
/// table chaînée, pour quelques dizaines d'aperçus.
pub struct Cache {
    /// Du plus ancien au plus récent.
    entries: Vec<(Key, Rendered)>,
    capacity: usize,
    used: usize,
}

const MAX_ENTRIES: usize = 64;

impl Cache {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            capacity,
            used: 0,
        }
    }

    pub fn get(&mut self, key: &Key) -> Option<Rendered> {
        let index = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(index);
        let value = entry.1.clone();
        self.entries.push(entry);
        Some(value)
    }

    pub fn insert(&mut self, key: Key, value: Rendered) {
        // Une version périmée du même fichier ne resservira pas.
        self.retain(|k| k.path != key.path || (k.size == key.size && k.modified == key.modified));
        self.retain(|k| *k != key);
        let weight = value.payload.weight();
        if weight > self.capacity {
            return;
        }
        self.used += weight;
        self.entries.push((key, value));
        while self.used > self.capacity || self.entries.len() > MAX_ENTRIES {
            let (_, old) = self.entries.remove(0);
            self.used -= old.payload.weight();
        }
    }

    pub fn clear(&mut self) {
        self.entries = Vec::new();
        self.used = 0;
    }

    pub fn used(&self) -> usize {
        self.used
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn retain(&mut self, keep: impl Fn(&Key) -> bool) {
        self.entries.retain(|(k, _)| keep(k));
        self.used = self.entries.iter().map(|(_, v)| v.payload.weight()).sum();
    }
}
