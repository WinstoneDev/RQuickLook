//! Langue de l'interface. Les deux textes sont écrits côte à côte, là où ils servent :
//! l'oubli d'une traduction ne compile pas.
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    French,
    English,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(lang: Lang) {
    ENGLISH.store(lang == Lang::English, Ordering::Relaxed);
}

pub fn get() -> Lang {
    if ENGLISH.load(Ordering::Relaxed) {
        Lang::English
    } else {
        Lang::French
    }
}

pub fn tr<T>(french: T, english: T) -> T {
    match get() {
        Lang::French => french,
        Lang::English => english,
    }
}

/// Marque du pluriel : « 0 élément » mais « 0 items ».
pub fn plural(count: u64) -> &'static str {
    let one = tr(count < 2, count == 1);
    if one {
        ""
    } else {
        "s"
    }
}
