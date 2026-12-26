//! Lot P3 : texte, reconnaissance, coloration, archives, fournisseurs et cache.
mod common;

use common::{noise, png_header, zip_with, TempDir};
use rquicklook::archive::list_zip;
use rquicklook::highlight::{Language, Token};
use rquicklook::layout::TextLayout;
use rquicklook::preview::{Bitmap, Kind, Payload, PreviewError, Request};
use rquicklook::provider::{
    needs_download, Budget, CancelToken, DecodeMode, Decoder, Engine, Source,
};
use rquicklook::sniff::{detect, dimensions, Format};
use rquicklook::{text, wire};
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// ADAPTATEUR DE TEST : remplace le processus isolé par un pixel uni.
#[derive(Default)]
struct FakeDecoder {
    calls: AtomicUsize,
}

impl Decoder for FakeDecoder {
    fn decode(
        &self,
        mode: DecodeMode,
        _: &Source,
        request: &Request,
        _: &Budget,
        _: &CancelToken,
    ) -> Result<Bitmap, PreviewError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if mode == DecodeMode::Thumbnail {
            return Err(PreviewError::Corrupt("pas de vignette".into()));
        }
        Ok(Bitmap {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255].into(),
            source: (1, 1),
            page: request.page,
            pages: 3,
        })
    }
}

fn request(path: &Path) -> Request {
    Request {
        generation: 1,
        path: path.into(),
        page: 0,
        max_edge: 1000,
        allow_download: false,
    }
}

fn engine() -> (Engine, Arc<FakeDecoder>) {
    let decoder = Arc::new(FakeDecoder::default());
    (
        Engine::new(decoder.clone(), Budget::default(), 1 << 20),
        decoder,
    )
}

fn text_of(bytes: &[u8]) -> Option<(String, &'static str)> {
    text::decode(bytes, false)
}

#[test]
fn decodes_common_encodings() {
    let expect = |bytes: &[u8], encoding| {
        assert_eq!(text_of(bytes).unwrap(), ("été €\n".into(), encoding));
    };
    expect("été €\r\n".as_bytes(), "UTF-8");
    expect("\u{FEFF}été €\n".as_bytes(), "UTF-8 (BOM)");
    let le: Vec<u8> = "\u{FEFF}été €\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let be: Vec<u8> = "\u{FEFF}été €\n"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    expect(&le, "UTF-16 LE");
    expect(&be, "UTF-16 BE");
    expect(b"\xE9t\xE9 \x80\n", "Windows-1252");
}

#[test]
fn utf16_without_bom_is_recognised_but_binary_is_not() {
    let bare: Vec<u8> = "Bonjour tout le monde"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(text_of(&bare).unwrap().0, "Bonjour tout le monde");
    assert!(text_of(b"a\0").is_none());
    assert!(text_of(&noise(3, 5000)).is_none());
    assert!(text_of(&[1u8; 64]).is_none());
}

#[test]
fn a_character_cut_by_the_limit_is_dropped() {
    let bytes = "aé".as_bytes();
    assert_eq!(text::decode(&bytes[..2], true).unwrap().0, "a");
}

#[test]
fn direction_overrides_cannot_disguise_a_name() {
    let shown = text::display_name("facture\u{202E}fdp.exe");
    assert!(!shown.contains('\u{202E}'));
    assert!(shown.ends_with(".exe"));
    assert!(!text_of("a\u{202E}b".as_bytes())
        .unwrap()
        .0
        .contains('\u{202E}'));
}

#[test]
fn format_comes_from_content_not_extension() {
    let dir = TempDir::new("mensonge");
    let (engine, _) = engine();
    let program = dir.file("photo.png", b"MZ\x90\0\x03\0\0\0");
    let p = engine
        .preview(&request(&program), &CancelToken::default())
        .unwrap();
    assert_eq!(p.kind, Kind::Binary);
    let html = dir.file("page.pdf", b"<script>alert(1)</script>");
    let p = engine
        .preview(&request(&html), &CancelToken::default())
        .unwrap();
    // Le HTML n'est jamais interprété : il arrive comme du texte.
    assert!(matches!(p.payload, Payload::Text(t) if &*t.text == "<script>alert(1)</script>"));
}

#[test]
fn image_dimensions_are_read_from_headers() {
    assert_eq!(
        dimensions(Format::Png, &png_header(640, 480)),
        Some((640, 480))
    );
    let gif = b"GIF89a\x40\x01\xF0\0\0\0";
    assert_eq!(dimensions(detect(gif), gif), Some((320, 240)));
    let jpeg = b"\xFF\xD8\xFF\xE0\0\x04ab\xFF\xC0\0\x11\x08\x01\xE0\x02\x80\x03";
    assert_eq!(dimensions(detect(jpeg), jpeg), Some((640, 480)));
    let webp = b"RIFF\0\0\0\0WEBPVP8X\x0A\0\0\0\0\0\0\0\x7F\x02\0\xDF\x01\0";
    assert_eq!(dimensions(detect(webp), webp), Some((640, 480)));
    let mut bmp = vec![0u8; 30];
    bmp[..2].copy_from_slice(b"BM");
    bmp[14] = 40;
    bmp[18..22].copy_from_slice(&640i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-480i32).to_le_bytes());
    assert_eq!(dimensions(detect(&bmp), &bmp), Some((640, 480)));
}

#[test]
fn oversized_image_becomes_a_card_without_decoding() {
    let dir = TempDir::new("geante");
    let (engine, decoder) = engine();
    for (w, h) in [(60_000, 60_000), (u32::MAX, u32::MAX), (40_000, 1)] {
        let path = dir.file(&format!("{w}x{h}.png"), &png_header(w, h));
        let p = engine
            .preview(&request(&path), &CancelToken::default())
            .unwrap();
        assert_eq!(p.kind, Kind::TooLarge);
        assert!(
            matches!(&p.payload, Payload::Info(i) if i.rows.iter().any(|r| r.1.contains(&w.to_string())))
        );
    }
    assert_eq!(decoder.calls.load(Ordering::Relaxed), 0);
}

#[test]
fn hostile_headers_never_panic() {
    let zip = zip_with(&[("a.txt", 3), ("b/", 0)]);
    let seeds: Vec<Vec<u8>> = vec![
        png_header(3, 3),
        b"\xFF\xD8\xFF\xE1\xFF\xFFabc\xFF\xC0\0".to_vec(),
        b"RIFF\0\0\0\0WEBPVP8 ".to_vec(),
        b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x28\0\0\0".to_vec(),
        zip,
    ];
    for (n, seed) in seeds.iter().enumerate() {
        for cut in 0..seed.len() {
            let _ = dimensions(detect(&seed[..cut]), &seed[..cut]);
            let _ = list_zip(&mut Cursor::new(&seed[..cut]), 10, 1 << 16);
        }
        for round in 0..3000 {
            let mut bytes = seed.clone();
            for pair in noise(n as u64 * 7919 + round, 6).chunks(2) {
                let at = usize::from(pair[0]) % bytes.len();
                bytes[at] = pair[1];
            }
            let _ = dimensions(detect(&bytes), &bytes);
            let _ = list_zip(&mut Cursor::new(&bytes), 10, 1 << 16);
            let _ = text::decode(&bytes, round % 2 == 0);
            let _ = wire::read(&mut &bytes[..], 1000);
        }
    }
}

#[test]
fn zip_is_listed_and_bounded() {
    let bytes = zip_with(&[("dossier/", 0), ("dossier/été.txt", 42), ("c.bin", 7)]);
    let full = list_zip(&mut Cursor::new(&bytes), 10, 1 << 20).unwrap();
    assert_eq!(full.total, 3);
    assert!(full.entries[0].directory);
    assert_eq!(full.entries[1].name, "dossier/été.txt");
    assert_eq!(full.entries[1].size, Some(42));
    let short = list_zip(&mut Cursor::new(&bytes), 2, 1 << 20).unwrap();
    assert_eq!((short.entries.len(), short.total), (2, 3));
}

#[test]
fn recursive_archive_is_only_one_more_entry() {
    let dir = TempDir::new("recursif");
    let (engine, _) = engine();
    let mut bytes = zip_with(&[("vide", 0)]);
    for _ in 0..50 {
        // Chaque niveau annonce un contenu énorme et porte le nom du suivant.
        bytes = zip_with(&[
            ("interieur.zip", u32::MAX - 1),
            ("moi.zip", bytes.len() as u32),
        ]);
    }
    let path = dir.file("moi.zip", &bytes);
    let p = engine
        .preview(&request(&path), &CancelToken::default())
        .unwrap();
    assert_eq!(p.kind, Kind::Archive);
    assert!(matches!(p.payload, Payload::Listing(l) if l.total == 2));
}

#[test]
fn text_is_truncated_at_the_budget() {
    let dir = TempDir::new("budget");
    let (engine, _) = engine();
    let limit = Budget::default().text_bytes;
    for (size, truncated) in [(100, false), (limit, false), (limit + 1, true)] {
        let path = dir.file(&format!("{size}.txt"), &vec![b'a'; size]);
        let p = engine
            .preview(&request(&path), &CancelToken::default())
            .unwrap();
        assert_eq!(p.truncated, truncated, "{size}");
        assert!(matches!(p.payload, Payload::Text(t) if t.text.len() == size.min(limit)));
    }
}

#[test]
fn missing_excluded_and_cancelled_are_distinct() {
    let dir = TempDir::new("erreurs");
    let (engine, _) = engine();
    let ok = CancelToken::default();
    let missing = engine.preview(&request(&dir.path().join("absent")), &ok);
    assert_eq!(missing.unwrap_err(), PreviewError::NotFound);
    let path = dir.file("a.txt", b"a");
    let cancelled = CancelToken::default();
    cancelled.cancel();
    assert_eq!(
        engine.preview(&request(&path), &cancelled).unwrap_err(),
        PreviewError::Cancelled
    );
    engine.set_excluded(vec![dir.path().into()]);
    assert_eq!(
        engine.preview(&request(&path), &ok).unwrap_err(),
        PreviewError::Excluded
    );
}

#[test]
fn cloud_placeholders_are_detected_from_attributes() {
    assert!(needs_download(0x40_0000));
    assert!(needs_download(0x4_0000));
    assert!(needs_download(0x1000));
    assert!(!needs_download(0x20 | 0x8_0000));
}

#[test]
fn cache_serves_unchanged_files_and_forgets_modified_ones() {
    let dir = TempDir::new("cache");
    let (engine, decoder) = engine();
    let path = dir.file("a.png", &png_header(1, 1));
    let ok = CancelToken::default();
    engine.preview(&request(&path), &ok).unwrap();
    let mut again = request(&path);
    again.generation = 9;
    assert_eq!(engine.preview(&again, &ok).unwrap().generation, 9);
    assert_eq!(decoder.calls.load(Ordering::Relaxed), 1);
    again.page = 1;
    engine.preview(&again, &ok).unwrap();
    assert_eq!(decoder.calls.load(Ordering::Relaxed), 2);
    let mut longer = png_header(1, 1);
    longer.push(0);
    dir.file("a.png", &longer);
    engine.preview(&request(&path), &ok).unwrap();
    assert_eq!(decoder.calls.load(Ordering::Relaxed), 3);
}

#[test]
fn cache_evicts_the_least_recently_used_within_its_budget() {
    use rquicklook::cache::{Cache, Key};
    use rquicklook::provider::Rendered;
    let key = |name: &str| Key {
        path: name.into(),
        size: 1,
        modified: std::time::UNIX_EPOCH,
        page: 0,
        max_edge: 0,
    };
    let value = |n: usize| Rendered::new(Kind::Text, Payload::text(&"x".repeat(n)));
    let mut cache = Cache::new(100);
    cache.insert(key("a"), value(40));
    cache.insert(key("b"), value(40));
    assert!(cache.get(&key("a")).is_some());
    cache.insert(key("c"), value(40));
    assert!(cache.get(&key("b")).is_none());
    assert!(cache.get(&key("a")).is_some());
    cache.insert(key("enorme"), value(101));
    assert!(cache.get(&key("enorme")).is_none());
    assert_eq!((cache.len(), cache.used()), (2, 80));
}

#[test]
fn folder_lists_first_level_folders_first() {
    let dir = TempDir::new("dossier");
    dir.file("b.txt", b"12345");
    std::fs::create_dir(dir.path().join("z")).unwrap();
    let (engine, _) = engine();
    let p = engine
        .preview(&request(dir.path()), &CancelToken::default())
        .unwrap();
    let Payload::Listing(l) = p.payload else {
        panic!()
    };
    assert_eq!(l.entries[0].name, "z");
    assert_eq!(l.entries[1].size, Some(5));
}

#[test]
fn worker_answers_round_trip_and_lies_are_rejected() {
    let bitmap = Bitmap {
        width: 2,
        height: 1,
        pixels: vec![1, 2, 3, 4, 5, 6, 7, 8].into(),
        source: (20, 10),
        page: 1,
        pages: 2,
    };
    let mut bytes = Vec::new();
    wire::write(&mut bytes, &Ok(bitmap.clone())).unwrap();
    assert_eq!(wire::read(&mut &bytes[..], 2).unwrap(), bitmap);
    // Budget dépassé, coupure, signature fausse, dimensions gigantesques.
    assert!(wire::read(&mut &bytes[..], 1).is_err());
    assert!(wire::read(&mut &bytes[..bytes.len() - 1], 2).is_err());
    assert!(wire::read(&mut &b"XXXX\0"[..], 2).is_err());
    bytes[5..13].fill(0xFF);
    assert!(wire::read(&mut &bytes[..], u64::from(u32::MAX)).is_err());
    let mut bytes = Vec::new();
    wire::write(&mut bytes, &Err(PreviewError::LimitReached)).unwrap();
    assert_eq!(
        wire::read(&mut &bytes[..], 2),
        Err(PreviewError::LimitReached)
    );
}

fn tokens(language: Language, line: &str) -> Vec<(&str, Token)> {
    let mut out = Vec::new();
    language.line(line, 0, |(r, t)| out.push((&line[r], t)));
    out
}

#[test]
fn highlighting_recognises_the_basics() {
    assert_eq!(
        tokens(Language::Rust, r#"let x = 42; // "fin""#),
        vec![
            ("let", Token::Keyword),
            ("42", Token::Number),
            (r#"// "fin""#, Token::Comment)
        ]
    );
    assert_eq!(
        tokens(Language::Json, r#"{"a": "b"}"#),
        vec![(r#""a""#, Token::Name), (r#""b""#, Token::Text)]
    );
    assert_eq!(
        tokens(Language::Markup, r#"<a href="x">y</a>"#),
        vec![
            ("<a", Token::Keyword),
            ("href", Token::Name),
            (r#""x""#, Token::Text),
            (">", Token::Keyword),
            ("</a", Token::Keyword),
            (">", Token::Keyword)
        ]
    );
    assert_eq!(
        tokens(Language::Config, "clé = 3 # note")[0],
        ("clé", Token::Name)
    );
}

#[test]
fn block_comments_continue_on_following_lines() {
    let text = "/* a\nlet\n*/ let";
    let layout = TextLayout::new(text, Language::Rust, None);
    let spans = |n: usize| layout.spans(text, Language::Rust, layout.rows[n]);
    assert_eq!(spans(1), vec![(0..3, Token::Comment)]);
    assert_eq!(
        spans(2),
        vec![(0..2, Token::Comment), (3..6, Token::Keyword)]
    );
}

#[test]
fn highlighting_any_text_yields_ordered_ranges_on_char_boundaries() {
    let all = [
        Language::Markdown,
        Language::Markup,
        Language::Json,
        Language::Config,
        Language::Rust,
        Language::CFamily,
        Language::JavaScript,
        Language::Css,
        Language::Python,
        Language::PowerShell,
        Language::Sql,
    ];
    let alphabet: Vec<char> = "ab é漢\"'`/*<>-=!#@&[]{}:\\;0.\t~".chars().collect();
    for language in all {
        let mut state = 0;
        for seed in 0..2000 {
            let line: String = noise(seed, 24)
                .iter()
                .map(|b| alphabet[usize::from(*b) % alphabet.len()])
                .collect();
            let mut last = 0;
            state = language.line(&line, state, |(r, _)| {
                assert!(r.start >= last && r.end >= r.start, "{language:?} {line:?}");
                assert!(line.get(r.clone()).is_some(), "{language:?} {line:?}");
                last = r.end;
            });
        }
    }
}
