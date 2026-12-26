//! Interface en anglais. Un seul test : la langue est commune à tout le processus.
use rquicklook::config::{Config, Language};
use rquicklook::lang::{self, Lang};
use rquicklook::layout::human_size;
use rquicklook::preview::PreviewError;
use rquicklook::search::Search;
use rquicklook::sniff::detect;

#[test]
fn every_visible_text_follows_the_language() {
    // Réglage : automatique par défaut, conservé à l'écriture, refusé s'il est inconnu.
    let (config, warnings) = Config::parse("language = en");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(config.language, Language::English);
    assert_eq!(Config::parse(&config.serialize()).0, config);
    assert_eq!(Config::parse("language = xx").1.len(), 1);
    assert_eq!(Config::default().language.resolve(true), Lang::French);
    assert_eq!(Config::default().language.resolve(false), Lang::English);
    assert_eq!(config.language.resolve(true), Lang::English);

    let formats: [&[u8]; 8] = [
        b"\x1A\x45\xDF\xA3",
        b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
        b"PK\x03\x04[Content_Types].xml xl/",
        b"L\0\0\0\x01\x14\x02\0",
        b"\0\x01\0\0\0",
        b"\0\0\x01\0\x01\0",
        b"%PDF-1.7",
        b"\x01\x02",
    ];
    let texts = || {
        let mut all: Vec<String> = formats.iter().map(|f| detect(f).label().into()).collect();
        all.extend([0, 1, 2, 1536, 200 << 20].map(human_size));
        all.extend(
            [
                PreviewError::NotFound,
                PreviewError::AccessDenied,
                PreviewError::Excluded,
                PreviewError::LimitReached,
                PreviewError::Corrupt(String::new()),
                PreviewError::Corrupt("protégé par un mot de passe".into()),
                PreviewError::Corrupt("sommaire illisible".into()),
            ]
            .map(|e| e.to_string()),
        );
        let mut search = Search::default();
        search.set("a", "z".into(), 0);
        all.push(search.label());
        all.push(Config::default().serialize());
        all.extend(Config::parse("theme = rose\nrien").1);
        all
    };
    let french = texts();
    lang::set(Lang::English);
    let english = texts();
    assert_eq!(human_size(0), "0 bytes");
    assert_eq!(human_size(1), "1 byte");
    assert_eq!(human_size(1536), "1.5 KiB");
    assert_eq!(detect(formats[0]).label(), "Matroska video");
    for (fr, en) in french.iter().zip(&english) {
        assert_ne!(fr, en);
        assert!(!en.chars().any(|c| "éèêàçù’«".contains(c)), "{en}");
    }
}
