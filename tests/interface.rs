//! Géométrie, découpage du texte, configuration et exemples de référence.
mod common;

use common::TempDir;
use rquicklook::config::{Config, Theme};
use rquicklook::highlight::Language;
use rquicklook::layout::{human_size, window_rect, TextLayout, Viewport};
use rquicklook::selection::{Monitor, Rect};
use std::path::Path;

fn rows(text: &str, wrap: Option<usize>) -> Vec<&str> {
    TextLayout::new(text, Language::Plain, wrap)
        .rows
        .iter()
        .map(|r| &text[r.start as usize..r.end as usize])
        .collect()
}

#[test]
fn wrapping_prefers_spaces_and_loses_nothing() {
    assert_eq!(
        rows("bonjour le monde", Some(11)),
        vec!["bonjour le ", "monde"]
    );
    assert_eq!(rows("abcdefghijkl", Some(8)), vec!["abcdefgh", "ijkl"]);
    assert_eq!(rows("漢字漢字漢字", Some(8)), vec!["漢字漢字", "漢字"]);
    assert_eq!(rows("a\n\nb\n", None), vec!["a", "", "b"]);
    assert_eq!(rows("", None), vec![""]);
    let text = "Une phrase assez longue\tavec tabulation, été 漢字 et suite.";
    for width in 8..40 {
        assert_eq!(rows(text, Some(width)).concat(), text);
    }
}

#[test]
fn one_huge_line_stays_fast() {
    let text = "x y".repeat(350_000);
    let start = std::time::Instant::now();
    let layout = TextLayout::new(&text, Language::JavaScript, Some(100));
    assert!(layout.rows.len() > 10_000);
    assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
}

#[test]
fn window_is_centred_on_the_right_monitor() {
    // Second écran à gauche du principal, 150 %.
    let monitor = Monitor {
        work: Rect::new(-2560, -200, 0, 1160),
        dpi: 144,
    };
    let r = window_rect((900.0, 600.0), (100.0, 100.0), &monitor);
    assert_eq!((r.width(), r.height()), (900, 600));
    assert_eq!(r.left + r.right, -2560);
    assert_eq!(r.top + r.bottom, 960);
    let huge = window_rect((9e6, 9e6), (100.0, 100.0), &monitor);
    assert_eq!((huge.width(), huge.height()), (2176, 1156));
    let tiny = window_rect((1.0, 1.0), (100.0, 100.0), &monitor);
    assert_eq!((tiny.width(), tiny.height()), (150, 150));
}

#[test]
fn zoom_keeps_the_anchor_and_stays_in_bounds() {
    let mut v = Viewport::default();
    assert_eq!(
        v.displayed((4000.0, 2000.0), (1000.0, 1000.0), false),
        (1000.0, 500.0)
    );
    assert_eq!(
        v.displayed((100.0, 50.0), (1000.0, 1000.0), false),
        (100.0, 50.0)
    );
    v.rotate();
    assert_eq!(
        v.displayed((4000.0, 2000.0), (1000.0, 1000.0), false),
        (500.0, 1000.0)
    );
    v = Viewport::default();
    v.zoom_by(2.0, (100.0, 0.0));
    assert_eq!(v.pan, (-100.0, 0.0));
    v.pan = (9999.0, 9999.0);
    v.clamp((2000.0, 1000.0), (1000.0, 1000.0));
    assert_eq!(v.pan, (500.0, 0.0));
    v.zoom_by(1e9, (0.0, 0.0));
    assert_eq!(v.zoom, Viewport::MAX_ZOOM);
    v.zoom_by(1e-9, (0.0, 0.0));
    assert_eq!(v.zoom, 1.0);
}

#[test]
fn sizes_are_readable() {
    for (bytes, text) in [
        (0, "0 octet"),
        (2, "2 octets"),
        (1536, "1,5 Kio"),
        (1_048_575, "1,0 Mio"),
        (200 << 20, "200 Mio"),
    ] {
        assert_eq!(human_size(bytes), text);
    }
}

#[test]
fn config_round_trips_and_keeps_future_keys() {
    let text = "version = 7\nshortcut = ctrl+space\ntheme = dark\nwrap = false\ncache_mb = 8\nfutur = oui\n";
    let (config, warnings) = Config::parse(text);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.theme, Theme::Dark);
    assert!(config.serialize().contains("futur = oui"));
    assert_eq!(Config::parse(&config.serialize()).0, config);
}

#[test]
fn invalid_values_fall_back_to_defaults() {
    let (config, warnings) =
        Config::parse("shortcut = p\ntheme = rose\ncache_mb = 999999\nexclude = relatif\nrien");
    assert_eq!(config, Config::default());
    assert_eq!(warnings.len(), 5);
}

#[test]
#[allow(clippy::field_reassign_with_default)]
fn damaged_config_is_set_aside_and_backup_restored() {
    let dir = TempDir::new("config");
    let path = dir.path().join("sous/config.txt");
    let mut config = Config::default();
    config.theme = Theme::Dark;
    config.save(&path).unwrap();
    config.save(&path).unwrap();
    std::fs::write(&path, b"\0\xFF\0").unwrap();
    let (restored, warnings) = Config::load(&path);
    assert_eq!(restored.theme, Theme::Dark);
    assert_eq!(warnings.len(), 1);
    assert!(dir.path().join("sous/config.txt.corrupt").exists());
    assert_eq!(
        Config::load(&dir.path().join("absent")),
        (Config::default(), vec![])
    );
}

#[test]
#[cfg(windows)]
fn exclusions_match_whole_components() {
    use rquicklook::config::is_excluded;
    use std::path::PathBuf;
    let folders = [PathBuf::from(r"C:\Prive")];
    for (path, expected) in [
        (r"C:\prive\a.txt", true),
        (r"\\?\C:\PRIVE\x\a.txt", true),
        (r"C:\Prive", true),
        (r"C:\Privee\a.txt", false),
        (r"D:\Prive\a.txt", false),
    ] {
        assert_eq!(is_excluded(Path::new(path), &folders), expected, "{path}");
    }
}

#[test]
fn readme_example_is_unchanged() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = root.join("README.md").to_string_lossy().into_owned();
    let expected = std::fs::read_to_string(root.join("fixtures/expected.txt"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(rquicklook::run(&[readme]).unwrap(), expected);
}
