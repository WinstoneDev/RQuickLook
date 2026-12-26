//! Sous-titres voisins d'une vidéo.
use rquicklook::subtitles::{at, beside, parse};
use std::path::Path;

#[test]
fn both_formats_are_read() {
    let srt = "1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Bonjour</i>\r\n{\\an8}toi & moi\r\n\r\n\
               2\r\n01:00:00,000 --> 01:00:02,000\r\nFin\r\n";
    let cues = parse(srt);
    assert_eq!(cues.len(), 2);
    assert_eq!((cues[0].start, cues[0].end), (1500, 3000));
    assert_eq!(cues[0].text, "Bonjour\ntoi & moi");
    assert_eq!(cues[1].start, 3_600_000);
    let vtt = "WEBVTT\n\nNOTE rien\n\n00:02.5 --> 00:04.000 align:start\na &lt; b\n";
    let cues = parse(vtt);
    assert_eq!((cues[0].start, cues[0].end), (2500, 4000));
    assert_eq!(cues[0].text, "a < b");
}

#[test]
fn the_right_lines_are_shown() {
    let cues = parse("00:03.000 --> 00:05.000\nB\n\n00:01.000 --> 00:04.000\nA\n");
    let shown = |t| at(&cues, t);
    assert_eq!(shown(0.5), None);
    assert_eq!(shown(1.0).as_deref(), Some("A"));
    assert_eq!(shown(3.5).as_deref(), Some("A\nB"));
    assert_eq!(shown(4.0).as_deref(), Some("B"));
    assert_eq!(shown(5.0), None);
    assert_eq!(shown(f64::NAN), None);
}

#[test]
fn damaged_files_are_harmless() {
    for text in [
        "",
        "-->",
        "a --> b\nc",
        "00:05.000 --> 00:01.000\nà l’envers",
        "99999999999999999999:00 --> 00:01.000\nx",
        "00:01,é --> 00:02.000\nx",
        "00:01.000 --> \nx",
        "00:01.000 --> 00:02.000",
    ] {
        assert!(parse(text).is_empty(), "{text}");
    }
    // Une balise jamais fermée reste du texte.
    assert_eq!(parse("00:01.000 --> 00:02.000\n1 < 2")[0].text, "1 < 2");
}

#[test]
fn candidates_sit_beside_the_video() {
    let names: Vec<_> = beside(Path::new("d/mon.film.mp4"), "fr")
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let expected = [
        "mon.film.srt",
        "mon.film.vtt",
        "mon.film.fr.srt",
        "mon.film.fr.vtt",
    ];
    assert_eq!(names, expected);
}
