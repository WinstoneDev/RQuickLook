//! Lecture vidéo : échanges avec le processus isolé, considérés comme hostiles.
use rquicklook::playback::{clock, fit, Command, Update, MAX_PIXELS, SLOTS};
use rquicklook::preview::{Bitmap, Kind, Media, Payload, PreviewError, Request};
use rquicklook::provider::{Budget, CancelToken, DecodeMode, Decoder, Engine, Source};
use rquicklook::sniff::{detect, is_animated_gif};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
mod common;

const UPDATE: Update = Update {
    slot: Some(1),
    size: (640, 360),
    source: (1920, 1080),
    position: 1.5,
    duration: 60.0,
    paused: false,
    ended: false,
    audio: true,
};

fn send(update: Update) -> Result<Update, PreviewError> {
    let mut bytes = Vec::new();
    update.write(&mut bytes).unwrap();
    Update::read(&mut &bytes[..])
}

#[test]
fn messages_round_trip() {
    assert_eq!(send(UPDATE).unwrap(), UPDATE);
    let quiet = Update {
        slot: None,
        paused: true,
        ended: true,
        ..UPDATE
    };
    assert_eq!(send(quiet).unwrap(), quiet);
    for command in [
        Command::Play,
        Command::Pause,
        Command::Seek(12.25),
        Command::Volume(0.5),
        Command::Size(800, 600),
        Command::Release(2),
        Command::Rate(1.25),
    ] {
        let mut bytes = Vec::new();
        command.write(&mut bytes).unwrap();
        assert_eq!(Command::read(&mut &bytes[..]).unwrap(), command);
    }
}

#[test]
fn hostile_updates_are_refused() {
    let bad = [
        Update {
            slot: Some(SLOTS as u8),
            ..UPDATE
        },
        Update {
            size: (0, 10),
            ..UPDATE
        },
        Update {
            size: (u32::MAX, u32::MAX),
            ..UPDATE
        },
        Update {
            size: (MAX_PIXELS as u32, 2),
            ..UPDATE
        },
        Update {
            source: (0, 1080),
            ..UPDATE
        },
        Update {
            source: (1 << 20, 1),
            ..UPDATE
        },
    ];
    for update in bad {
        assert!(send(update).is_err(), "{update:?}");
    }
    // Une horloge absurde ne doit pas casser l'affichage : elle est ramenée à zéro.
    for time in [f64::NAN, f64::INFINITY, -1.0] {
        let u = send(Update {
            position: time,
            duration: time,
            ..UPDATE
        })
        .unwrap();
        assert_eq!((u.position, u.duration), (0.0, 0.0));
    }
    assert!(Update::read(&mut &b"RQ"[..]).is_err());
    assert!(Update::read(&mut &[0u8; 64][..]).is_err());
}

#[test]
fn time_and_size_are_readable() {
    for (seconds, text) in [(0.0, "0:00"), (65.9, "1:05"), (3723.0, "1:02:03")] {
        assert_eq!(clock(seconds), text);
    }
    assert_eq!(fit((1920, 1080), (960, 960)), (960, 540));
    assert_eq!(fit((100, 50), (1000, 1000)), (1000, 500));
    let (w, h) = fit((8000, 8000), (8000, 8000));
    assert!(u64::from(w) * u64::from(h) <= MAX_PIXELS);
    assert_eq!(fit((10_000, 1), (100, 100)), (100, 1));
}

#[test]
fn video_formats_come_from_the_content() {
    for (head, extension) in [
        (&b"\0\0\0\x20ftypisom"[..], Some("mp4")),
        (b"\0\0\0\x20ftypqt  ", Some("mov")),
        (b"\x1A\x45\xDF\xA3", Some("mkv")),
        (b"RIFF\0\0\0\0AVI ", Some("avi")),
        (b"\x30\x26\xB2\x75\x8E\x66\xCF\x11", Some("wmv")),
        (b"\0\0\0\x20ftypM4A ", Some("m4a")),
        (b"ID3", Some("mp3")),
        (b"fLaC", Some("flac")),
        (b"RIFF\0\0\0\0WAVE", Some("wav")),
        (b"\x89PNG\r\n\x1A\n", None),
    ] {
        assert_eq!(detect(head).media(), extension);
    }
}

/// Sans étiquette ID3, un MP3 ne se reconnaît qu'à l'enchaînement de ses trames.
#[test]
fn bare_mp3_and_aac_need_two_matching_frames() {
    // 128 kbit/s à 44,1 kHz : 417 octets.
    let mut mp3 = vec![0; 1000];
    mp3[..4].copy_from_slice(b"\xFF\xFB\x90\x00");
    assert_eq!(detect(&mp3).media(), None);
    mp3[417..421].copy_from_slice(b"\xFF\xFB\x90\x00");
    assert_eq!(detect(&mp3).media(), Some("mp3"));
    let mut aac = vec![0; 300];
    // Longueur 100 : 0 << 11 | 12 << 3 | 4.
    for at in [0, 100] {
        aac[at..at + 6].copy_from_slice(&[0xFF, 0xF1, 0x50, 0x80, 12, 4 << 5]);
    }
    assert_eq!(detect(&aac).media(), Some("aac"));
    // Un texte UTF-16 commence aussi par FF.
    assert_eq!(detect(b"\xFF\xFEa\0b\0c\0").media(), None);
}

/// Image de 1 × 1 : bloc de contrôle, descripteur, données.
fn gif(images: usize) -> Vec<u8> {
    let mut out = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xFF\xFF\xFF".to_vec();
    for _ in 0..images {
        out.extend(b"\x21\xF9\x04\0\x0A\0\0\0\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
    }
    out.push(0x3B);
    out
}

#[test]
fn only_gifs_with_several_images_are_animated() {
    assert!(!is_animated_gif(&gif(1)));
    assert!(is_animated_gif(&gif(2)));
    // Première image plus longue que l'en-tête lu : le lecteur tranchera.
    assert!(is_animated_gif(&gif(1)[..25]));
    assert!(!is_animated_gif(b"GIF89a"));
}

/// Un son seul n'a ni dimensions ni image ; toute autre combinaison est refusée.
#[test]
fn sound_updates_have_no_picture() {
    let sound = Update {
        slot: None,
        size: (1, 1),
        source: (0, 0),
        ..UPDATE
    };
    assert_eq!(send(sound).unwrap(), sound);
    let mixed = Update {
        slot: Some(0),
        ..sound
    };
    assert!(send(mixed).is_err());
}

struct Cinema {
    playable: bool,
    plays: AtomicUsize,
}
impl Decoder for Cinema {
    fn decode(
        &self,
        mode: DecodeMode,
        _: &Source,
        _: &Request,
        _: &Budget,
        _: &CancelToken,
    ) -> Result<Bitmap, PreviewError> {
        assert_eq!(mode, DecodeMode::Thumbnail);
        Err(PreviewError::Corrupt(String::new()))
    }
    fn play(
        &self,
        extension: &str,
        _: &Source,
        _: &Request,
        _: &Budget,
        _: &CancelToken,
    ) -> Result<Option<(u32, u32)>, PreviewError> {
        self.plays.fetch_add(1, Ordering::Relaxed);
        self.playable
            .then_some((extension == "mp4").then_some((640, 360)))
            .ok_or(PreviewError::LimitReached)
    }
}

/// Un lecteur est un processus vivant : jamais de cache. Sans lecteur, la fiche demeure.
#[test]
fn videos_are_played_each_time_or_fall_back() {
    let dir = common::TempDir::new("video");
    let path = dir.file("a.txt", b"\0\0\0\x20ftypisom\0\0\0\0");
    let request = Request {
        generation: 1,
        path,
        page: 0,
        max_edge: 1000,
        allow_download: false,
    };
    for (playable, kind) in [(true, Kind::Video), (false, Kind::Binary)] {
        let cinema = Arc::new(Cinema {
            playable,
            plays: AtomicUsize::new(0),
        });
        let engine = Engine::new(cinema.clone(), Budget::default(), 1 << 20);
        for _ in 0..2 {
            let shown = engine.preview(&request, &CancelToken::default()).unwrap();
            assert_eq!(shown.kind, kind);
            if playable {
                let size = Some((640, 360));
                let media = Media {
                    size,
                    ..Default::default()
                };
                assert_eq!(shown.payload, Payload::Media(media));
            }
        }
        let expected = if playable { 2 } else { 1 };
        assert_eq!(cinema.plays.load(Ordering::Relaxed), expected);
    }
}

/// Un son se lit même sans pochette ; les sous-titres voisins suivent la vidéo.
#[test]
fn sounds_and_subtitles_are_found() {
    let dir = common::TempDir::new("son");
    let cinema = Arc::new(Cinema {
        playable: true,
        plays: AtomicUsize::new(0),
    });
    let engine = Engine::new(cinema, Budget::default(), 1 << 20);
    let open = |path| {
        let request = Request {
            generation: 1,
            path,
            page: 0,
            max_edge: 1000,
            allow_download: false,
        };
        engine.preview(&request, &CancelToken::default()).unwrap()
    };
    let sound = open(dir.file("a.mp3", b"ID3\x04\0\0\0\0\0\0"));
    assert_eq!(sound.kind, Kind::Audio);
    assert_eq!(sound.payload, Payload::Media(Media::default()));
    dir.file(
        "film.srt",
        "1\n00:00:01,000 --> 00:00:02,000\nÉté\n".as_bytes(),
    );
    let film = open(dir.file("film.mp4", b"\0\0\0\x20ftypisom\0\0\0\0"));
    let Payload::Media(media) = film.payload else {
        panic!("{:?}", film.payload)
    };
    assert_eq!(media.cues[0].text, "Été");
}
