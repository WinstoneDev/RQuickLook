//! Texte reconnu sur une page : placement, sélection, échange avec le processus isolé.
use rquicklook::page::{read, write, PageText, Placed, Word};

fn word(x: f32, line: u32, text: &str) -> Word {
    let top = 0.1 + 0.2 * line as f32;
    Word {
        left: x,
        top,
        right: x + 0.2,
        bottom: top + 0.05,
        line,
        text: text.into(),
    }
}

fn page() -> PageText {
    PageText::new(vec![
        word(0.1, 0, "Bonjour"),
        word(0.4, 0, "à"),
        word(0.7, 0, "tous"),
        word(0.1, 1, "Fin"),
    ])
}

#[test]
fn dragging_picks_whole_words_in_reading_order() {
    let mut page = page();
    assert!(!page.begin((0.95, 0.9)), "le vide ne commence rien");
    assert!(page.begin((0.75, 0.12)));
    assert_eq!(page.to_copy(), "tous");
    page.extend((0.15, 0.32));
    assert_eq!(page.to_copy(), "tous\nFin");
    // Au-delà du bord, la ligne la plus proche l'emporte.
    page.extend((0.0, 0.0));
    assert_eq!(page.to_copy(), "Bonjour à tous");
    page.clear();
    assert_eq!(page.to_copy(), "Bonjour à tous\nFin");
    page.pick_all();
    assert_eq!(page.picked(), 0..4);
    let mut empty = PageText::default();
    empty.pick_all();
    empty.extend((0.5, 0.5));
    assert_eq!(empty.to_copy(), "");
}

#[test]
fn positions_survive_rotation() {
    let word = word(0.1, 0, "x");
    for quarter_turns in 0..4 {
        let placed = Placed {
            center: (500.0, 400.0),
            size: (300.0, 200.0),
            quarter_turns,
        };
        let (l, t, r, b) = placed.to_screen(&word);
        assert!(l < r && t < b);
        let (x, y) = placed.to_page((l + r) / 2.0, (t + b) / 2.0);
        assert!(
            (x - 0.2).abs() < 1e-4 && (y - 0.125).abs() < 1e-4,
            "{x} {y}"
        );
    }
    // Un quart de tour horaire amène le coin haut gauche en haut à droite.
    let turned = Placed {
        center: (50.0, 50.0),
        size: (100.0, 100.0),
        quarter_turns: 1,
    };
    let (l, t, ..) = turned.to_screen(&word);
    assert!(l > 80.0 && t < 15.0, "{l} {t}");
}

#[test]
fn hostile_answers_are_refused() {
    let mut bytes = Vec::new();
    write(&mut bytes, &page().words).unwrap();
    assert_eq!(read(&mut &bytes[..]).unwrap(), page().words);
    assert!(read(&mut &bytes[..bytes.len() - 1]).is_err());
    let mut many = bytes.clone();
    many[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(read(&mut &many[..]).is_err());
    let mut nan = bytes.clone();
    nan[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(read(&mut &nan[..]).is_err());
    let mut long = bytes;
    long[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(read(&mut &long[..]).is_err());
}
