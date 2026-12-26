//! Recherche dans le texte affiché.
use rquicklook::search::{Search, MAX_HITS};

fn found<'a>(text: &'a str, query: &str) -> Vec<&'a str> {
    let mut search = Search::default();
    search.set(text, query.into(), 0);
    search.hits().iter().map(|r| &text[r.clone()]).collect()
}

#[test]
fn case_is_ignored_and_offsets_are_exact() {
    assert_eq!(found("Été, été, ÉTÉ 漢字", "éTé"), ["Été", "été", "ÉTÉ"]);
    assert_eq!(found("a漢字b漢字", "漢字"), ["漢字", "漢字"]);
    // Minuscule plus longue que la majuscule : les positions restent justes.
    assert_eq!(found("İx İX", "x"), ["x", "X"]);
    assert!(found("abc", "").is_empty());
    assert!(found("", "a").is_empty());
}

#[test]
fn accents_are_ignored_both_ways() {
    let text = "Été, ete, ÊTRE, Noël, garçon, Œuvre";
    assert_eq!(found(text, "ete"), ["Été", "ete"]);
    assert_eq!(found(text, "été"), ["Été", "ete"]);
    assert_eq!(found(text, "etre"), ["ÊTRE"]);
    assert_eq!(found(text, "GARCON"), ["garçon"]);
    // Accents décomposés, fréquents dans les fichiers venus de macOS.
    let decomposed = "l'e\u{301}te\u{301} fini";
    assert_eq!(found(decomposed, "ete"), ["e\u{301}te\u{301}"]);
    assert_eq!(found(decomposed, "été"), ["e\u{301}te\u{301}"]);
    assert_eq!(found("été", "e\u{301}te\u{301}"), ["été"]);
    // Un accent seul ne correspond pas à tout le texte.
    assert!(found(text, "\u{301}").is_empty());
    // Les autres alphabets gardent leurs lettres distinctes.
    assert!(found("май", "маи").is_empty());
}

#[test]
fn repeated_patterns_are_found_without_overlap() {
    assert_eq!(found("aaaaa", "aa").len(), 2);
    assert_eq!(found("aabaabaaab", "aaab").len(), 1);
    assert_eq!(found("ababac", "abac"), ["abac"]);
    // Une requête peut franchir une ligne seulement si elle contient le saut.
    assert!(found("a\nb", "ab").is_empty());
}

#[test]
fn navigation_starts_near_the_reader_and_wraps() {
    let text = "x . x . x";
    let mut search = Search::default();
    search.set(text, "x".into(), 3);
    assert_eq!(search.current(), Some(4..5));
    assert_eq!(search.label(), "2 / 3");
    search.step(true);
    search.step(true);
    assert_eq!(search.current(), Some(0..1));
    search.step(false);
    assert_eq!(search.label(), "3 / 3");
    // Plus rien après la position : reprendre au début.
    search.set(text, "x".into(), 9);
    assert_eq!(search.current(), Some(0..1));
    search.set(text, "z".into(), 0);
    assert_eq!((search.current(), search.label()), (None, "Aucun".into()));
    search.step(true);
    assert_eq!(search.current(), None);
    search.set(text, String::new(), 0);
    assert_eq!(search.label(), "");
}

#[test]
fn hits_inside_a_row_are_selected_quickly() {
    let mut search = Search::default();
    search.set("ab ab ab ab", "ab".into(), 0);
    assert_eq!(search.within(4, 7), [3..5, 6..8]);
    assert!(search.within(2, 3).is_empty());
}

#[test]
fn hostile_text_stays_fast_and_bounded() {
    let text = "a".repeat(1 << 20);
    let start = std::time::Instant::now();
    let mut search = Search::default();
    search.set(&text, "a".repeat(200) + "b", 0);
    assert!(search.hits().is_empty());
    search.set(&text, "a".into(), 0);
    assert_eq!(search.hits().len(), MAX_HITS);
    assert_eq!(search.label(), format!("1 / {MAX_HITS}+"));
    assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
}
