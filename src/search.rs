//! Recherche dans le texte affiché, sans tenir compte de la casse ni des accents.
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
    match c.to_lowercase().next().unwrap_or(c) {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' | 'ŏ' | 'ő' | 'ø' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// Accent séparé de sa lettre, ignoré de part et d'autre.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}')
}

/// Knuth-Morris-Pratt : linéaire même pour un texte fait pour ralentir la recherche.
fn find(text: &str, query: &str) -> Vec<Range<usize>> {
    let pattern: Vec<char> = query.chars().filter(|c| !is_mark(*c)).map(fold).collect();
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
    for (at, c) in text.char_indices().filter(|(_, c)| !is_mark(*c)) {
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
                .filter(|(_, c)| !is_mark(*c))
                .nth(matched - 1)
                .map_or(0, |(i, _)| i);
            // Les accents qui suivent font partie de la dernière lettre.
            let rest = &text[end..];
            let end = text.len() - rest.trim_start_matches(is_mark).len();
            hits.push(start..end);
            if hits.len() == MAX_HITS {
                break;
            }
            matched = 0;
        }
    }
    hits
}
