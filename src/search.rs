//! Recherche dans le texte affiché, sans tenir compte de la casse.
use crate::lang::tr;
use std::ops::Range;

/// Au-delà, compter n'aide plus à trouver.
pub const MAX_HITS: usize = 10_000;
/// Longueur de requête acceptée à la saisie, en caractères.
pub const MAX_QUERY: usize = 200;

#[derive(Debug, Default)]
pub struct Search {
    query: String,
    hits: Vec<Range<usize>>,
    current: usize,
}

impl Search {
    /// Cherche `query` et choisit la première occurrence à partir de `from`.
    pub fn set(&mut self, text: &str, query: String, from: usize) {
        self.hits = find(text, &query);
        self.query = query;
        let next = self.hits.partition_point(|h| h.start < from);
        self.current = if next < self.hits.len() { next } else { 0 };
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn hits(&self) -> &[Range<usize>] {
        &self.hits
    }

    pub fn current(&self) -> Option<Range<usize>> {
        self.hits.get(self.current).cloned()
    }

    /// Occurrence suivante ou précédente, en boucle.
    pub fn step(&mut self, forward: bool) {
        let count = self.hits.len();
        if count > 0 {
            self.current = (self.current + if forward { 1 } else { count - 1 }) % count;
        }
    }

    /// Occurrences qui touchent la rangée `start..end`.
    pub fn within(&self, start: usize, end: usize) -> &[Range<usize>] {
        let first = self.hits.partition_point(|h| h.end <= start);
        let last = self.hits.partition_point(|h| h.start < end);
        &self.hits[first..last.max(first)]
    }

    pub fn label(&self) -> String {
        match (self.query.is_empty(), self.hits.len()) {
            (true, _) => String::new(),
            (_, 0) => tr("Aucun", "None").into(),
            (_, n) => {
                let more = if n == MAX_HITS { "+" } else { "" };
                format!("{} / {n}{more}", self.current + 1)
            }
        }
    }
}

/// Un caractère pour un caractère : les positions du texte d'origine restent valables.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Knuth-Morris-Pratt : linéaire même pour un texte fait pour ralentir la recherche.
fn find(text: &str, query: &str) -> Vec<Range<usize>> {
    let pattern: Vec<char> = query.chars().map(fold).collect();
    let mut hits = Vec::new();
    if pattern.is_empty() {
        return hits;
    }
    // back[i] : plus long début du motif qui termine aussi ses i + 1 premiers caractères.
    let mut back = vec![0; pattern.len()];
    let mut k = 0;
    for i in 1..pattern.len() {
        while k > 0 && pattern[i] != pattern[k] {
            k = back[k - 1];
        }
        if pattern[i] == pattern[k] {
            k += 1;
        }
        back[i] = k;
    }
    let mut matched = 0;
    for (at, c) in text.char_indices() {
        let folded = fold(c);
        while matched > 0 && folded != pattern[matched] {
            matched = back[matched - 1];
        }
        if folded == pattern[matched] {
            matched += 1;
        }
        if matched == pattern.len() {
            let end = at + c.len_utf8();
            let start = text[..end]
                .char_indices()
                .rev()
                .nth(matched - 1)
                .map_or(0, |(i, _)| i);
            hits.push(start..end);
            if hits.len() == MAX_HITS {
                break;
            }
            matched = 0;
        }
    }
    hits
}
