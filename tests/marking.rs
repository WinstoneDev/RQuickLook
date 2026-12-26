//! Sélection de texte dans l'aperçu : étendue, mots, lignes et copie.
use rquicklook::marking::{step, Mark, Step, Unit};

const TEXT: &str = "let été = 12;\n\n  fin 漢字";

fn at(needle: &str) -> usize {
    TEXT.find(needle).unwrap()
}

#[test]
fn dragging_works_in_both_directions() {
    let mut mark = Mark::new(TEXT, at("été"), Unit::Char);
    assert!(mark.range().is_empty());
    mark.extend(TEXT, at(" ="));
    assert_eq!(&TEXT[mark.range()], "été");
    mark.extend(TEXT, 0);
    assert_eq!(&TEXT[mark.range()], "let ");
}

#[test]
fn double_click_takes_words_and_drag_keeps_whole_words() {
    let mut mark = Mark::new(TEXT, at("té"), Unit::Word);
    assert_eq!(&TEXT[mark.range()], "été");
    mark.extend(TEXT, at("2;"));
    assert_eq!(&TEXT[mark.range()], "été = 12");
    // Revenir avant l'origine garde le mot de départ.
    mark.extend(TEXT, at("et"));
    assert_eq!(&TEXT[mark.range()], "let été");
    // Le bord droit d'un mot, en fin de ligne ou de texte, désigne ce mot.
    assert_eq!(
        &TEXT[Mark::new(TEXT, TEXT.len(), Unit::Word).range()],
        "漢字"
    );
    assert_eq!(&TEXT[Mark::new(TEXT, at("= 12"), Unit::Word).range()], "=");
}

#[test]
fn triple_click_takes_lines_with_their_break() {
    let mut mark = Mark::new(TEXT, at("12"), Unit::Line);
    assert_eq!(&TEXT[mark.range()], "let été = 12;\n");
    mark.extend(TEXT, at("fin"));
    assert_eq!(mark.range(), 0..TEXT.len());
    // Une ligne vide ne contient aucun mot.
    let empty = at("\n\n") + 1;
    assert!(Mark::new(TEXT, empty, Unit::Word).range().is_empty());
}

#[test]
fn positions_outside_the_text_are_harmless() {
    // Milieu d'un caractère et position au-delà de la fin.
    let inside = at("é") + 1;
    let mut mark = Mark::new(TEXT, inside, Unit::Char);
    mark.extend(TEXT, 9999);
    assert_eq!(&TEXT[mark.range()], &TEXT[at("é")..]);
    assert!(Mark::new("", 5, Unit::Line).range().is_empty());
}

#[test]
fn copied_text_uses_windows_line_breaks() {
    let copy = |t| String::from_utf16(&rquicklook::marking::clipboard(t)).unwrap();
    assert_eq!(copy("a\nb"), "a\r\nb\0");
    assert_eq!(copy("a\r\nb\n"), "a\r\nb\r\n\0");
    // Un caractère nul couperait la suite dans le presse-papiers.
    assert_eq!(copy("a\0b"), "a\u{FFFD}b\0");
}

#[test]
fn keyboard_moves_one_end_of_the_selection() {
    let mut mark = Mark::new(TEXT, at("été"), Unit::Word);
    mark.move_caret(TEXT, step(TEXT, mark.caret(), Step::Char, false));
    assert_eq!(&TEXT[mark.range()], "ét");
    // Passer de l'autre côté du point de départ inverse la sélection.
    mark.move_caret(TEXT, 0);
    assert_eq!(&TEXT[mark.range()], "let ");
    mark.move_caret(TEXT, at("été"));
    assert!(mark.range().is_empty());
}

#[test]
fn steps_follow_letters_words_and_lines() {
    let from = |by, forward, start: usize| step(TEXT, start, by, forward);
    assert_eq!(from(Step::Word, true, 0), at("été"));
    assert_eq!(from(Step::Word, false, at("= 12")), at("été"));
    assert_eq!(from(Step::Line, true, 0), at("\n"));
    assert_eq!(from(Step::Line, false, at("fin")), at("  fin"));
    assert_eq!(from(Step::Text, true, 3), TEXT.len());
    assert_eq!(from(Step::Char, true, TEXT.len()), TEXT.len());
    assert_eq!(from(Step::Char, false, 0), 0);
    // Lettre et accent séparés avancent ensemble ; une fin de ligne compte pour un pas.
    let split = "e\u{301}a\n\nb";
    assert_eq!(step(split, 0, Step::Char, true), 3);
    assert_eq!(step(split, 3, Step::Char, false), 0);
    assert_eq!(step(split, 4, Step::Char, true), 5);
    assert_eq!(step(split, 5, Step::Char, true), 6);
}
