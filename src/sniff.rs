//! Reconnaissance par contenu. L'extension n'est jamais une preuve.
use crate::lang::tr;

/// Octets lus en tête de fichier pour reconnaître le format.
pub const HEAD: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Webp,
    Tiff,
    Icon,
    Heif,
    Pdf,
    Zip,
    /// Reconnu, sans décodeur dédié : une fiche ou une vignette suffit.
    /// Nom en français, puis en anglais.
    Named(&'static str, &'static str),
    Unknown,
}

impl Format {
    pub fn is_image(self) -> bool {
        matches!(
            self,
            Self::Png
                | Self::Jpeg
                | Self::Gif
                | Self::Bmp
                | Self::Webp
                | Self::Tiff
                | Self::Icon
                | Self::Heif
        )
    }

    /// Extension canonique d'une vidéo ou d'un son, d'après le contenu et non le nom.
    pub fn media(self) -> Option<&'static str> {
        match self {
            Self::Named("Vidéo MP4", _) => Some("mp4"),
            Self::Named("Vidéo QuickTime", _) => Some("mov"),
            Self::Named("Vidéo Matroska", _) => Some("mkv"),
            Self::Named("Vidéo AVI", _) => Some("avi"),
            Self::Named("Vidéo Windows Media", _) => Some("wmv"),
            Self::Named("Audio MP3", _) => Some("mp3"),
            Self::Named("Audio AAC", _) => Some("aac"),
            Self::Named("Audio FLAC", _) => Some("flac"),
            Self::Named("Audio WAV", _) => Some("wav"),
            Self::Named("Audio M4A", _) => Some("m4a"),
            Self::Named("Média Ogg", _) => Some("ogg"),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => tr("Image PNG", "PNG image"),
            Self::Jpeg => tr("Image JPEG", "JPEG image"),
            Self::Gif => tr("Image GIF", "GIF image"),
            Self::Bmp => tr("Image BMP", "BMP image"),
            Self::Webp => tr("Image WebP", "WebP image"),
            Self::Tiff => tr("Image TIFF", "TIFF image"),
            Self::Icon => tr("Icône", "Icon"),
            Self::Heif => tr("Image HEIF", "HEIF image"),
            Self::Pdf => tr("Document PDF", "PDF document"),
            Self::Zip => tr("Archive ZIP", "ZIP archive"),
            Self::Named(french, english) => tr(french, english),
            Self::Unknown => tr("Fichier binaire", "Binary file"),
        }
    }
}

pub fn detect(head: &[u8]) -> Format {
    const NAMED: &[(&[u8], &str, &str)] = &[
        (b"\x7FELF", "Programme Linux", "Linux program"),
        (b"7z\xBC\xAF\x27\x1C", "Archive 7-Zip", "7-Zip archive"),
        (b"Rar!\x1A\x07", "Archive RAR", "RAR archive"),
        (b"\x1F\x8B", "Archive GZip", "GZip archive"),
        (b"\xFD7zXZ\0", "Archive XZ", "XZ archive"),
        (
            b"\x28\xB5\x2F\xFD",
            "Archive Zstandard",
            "Zstandard archive",
        ),
        (
            b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
            "Document Office ancien",
            "Legacy Office document",
        ),
        (b"ID3", "Audio MP3", "MP3 audio"),
        (b"fLaC", "Audio FLAC", "FLAC audio"),
        (b"OggS", "Média Ogg", "Ogg media"),
        (b"\x1A\x45\xDF\xA3", "Vidéo Matroska", "Matroska video"),
        (
            b"\x30\x26\xB2\x75\x8E\x66\xCF\x11",
            "Vidéo Windows Media",
            "Windows Media video",
        ),
        (b"SQLite format 3\0", "Base SQLite", "SQLite database"),
        (b"wOFF", "Police web", "Web font"),
        (b"wOF2", "Police web", "Web font"),
        (b"\0\x01\0\0\0", "Police TrueType", "TrueType font"),
        (b"OTTO", "Police OpenType", "OpenType font"),
        (
            b"L\0\0\0\x01\x14\x02\0",
            "Raccourci Windows",
            "Windows shortcut",
        ),
    ];
    let at = |offset: usize, magic: &[u8]| {
        head.get(offset..offset + magic.len())
            .is_some_and(|b| b == magic)
    };
    if at(0, b"\x89PNG\r\n\x1A\n") {
        Format::Png
    } else if at(0, b"\xFF\xD8\xFF") {
        Format::Jpeg
    } else if at(0, b"GIF87a") || at(0, b"GIF89a") {
        Format::Gif
    } else if at(0, b"BM") && at(6, &[0; 4]) {
        Format::Bmp
    } else if at(0, b"RIFF") {
        match head.get(8..12) {
            Some(b"WEBP") => Format::Webp,
            Some(b"WAVE") => Format::Named("Audio WAV", "WAV audio"),
            Some(b"AVI ") => Format::Named("Vidéo AVI", "AVI video"),
            _ => Format::Unknown,
        }
    } else if at(0, b"II*\0") || at(0, b"MM\0*") {
        Format::Tiff
    } else if at(0, b"\0\0\x01\0") && head.get(4..6).is_some_and(|n| n != [0, 0]) {
        Format::Icon
    } else if at(0, b"%PDF-") {
        Format::Pdf
    } else if at(0, b"PK\x03\x04") || at(0, b"PK\x05\x06") {
        zip_family(head)
    } else if at(4, b"ftyp") {
        match head.get(8..12) {
            Some(b"heic" | b"heix" | b"hevc" | b"mif1" | b"msf1" | b"avif" | b"avis") => {
                Format::Heif
            }
            Some(b"M4A " | b"M4B ") => Format::Named("Audio M4A", "M4A audio"),
            Some(b"qt  ") => Format::Named("Vidéo QuickTime", "QuickTime video"),
            _ => Format::Named("Vidéo MP4", "MP4 video"),
        }
    } else if at(0, b"MZ") && head.contains(&0) {
        Format::Named("Programme Windows", "Windows program")
    } else if let Some(format) = bare_audio(head) {
        format
    } else {
        NAMED
            .iter()
            .find(|(magic, ..)| at(0, magic))
            .map_or(Format::Unknown, |(_, french, english)| {
                Format::Named(french, english)
            })
    }
}

/// Sons sans en-tête : deux trames successives doivent se suivre exactement.
fn bare_audio(head: &[u8]) -> Option<Format> {
    let next = |length: usize| {
        let mask = |b: &[u8]| [b[0], b[1] & 0xFE];
        head.get(length..length + 2).map(mask) == head.get(..2).map(mask)
    };
    let b: [u8; 6] = head.get(..6)?.try_into().ok()?;
    if b[0] != 0xFF {
        return None;
    }
    // AAC ADTS : la longueur de trame est écrite sur treize bits.
    if b[1] & 0xF6 == 0xF0 {
        let length = usize::from(b[3] & 3) << 11 | usize::from(b[4]) << 3 | usize::from(b[5]) >> 5;
        return (length > 7 && next(length)).then_some(Format::Named("Audio AAC", "AAC audio"));
    }
    // MPEG couche III : longueur déduite du débit et de la fréquence.
    if b[1] & 0xE6 != 0xE2 {
        return None;
    }
    let version = b[1] >> 3 & 3;
    let rate = |table: &[usize; 16]| table[usize::from(b[2] >> 4)] * 1000;
    let (bitrate, samples, divide) = match version {
        3 => (
            rate(&[
                0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
            ]),
            144,
            1,
        ),
        1 => return None,
        v => (
            rate(&[
                0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
            ]),
            72,
            if v == 2 { 2 } else { 4 },
        ),
    };
    let frequency = [44_100, 48_000, 32_000, 0][usize::from(b[2] >> 2 & 3)] / divide;
    if bitrate == 0 || frequency == 0 {
        return None;
    }
    let length = samples * bitrate / frequency + usize::from(b[2] >> 1 & 1);
    next(length).then_some(Format::Named("Audio MP3", "MP3 audio"))
}

/// Vrai si un GIF contient, ou peut contenir au-delà de l'en-tête lu, plusieurs images.
pub fn is_animated_gif(head: &[u8]) -> bool {
    let table = |flags: u8| {
        if flags & 0x80 != 0 {
            3 << ((flags & 7) + 1)
        } else {
            0
        }
    };
    let Some(flags) = head.get(10) else {
        return false;
    };
    let mut at = 13 + table(*flags);
    let mut images = 0;
    // Suite de petits blocs précédés de leur longueur, close par un bloc vide.
    let skip = |mut at: usize| loop {
        match head.get(at) {
            None => return usize::MAX - 16,
            Some(0) => return at + 1,
            Some(n) => at += 1 + usize::from(*n),
        }
    };
    loop {
        match head.get(at) {
            Some(0x21) => at = skip(at + 2),
            Some(0x2C) => {
                images += 1;
                if images == 2 {
                    return true;
                }
                let Some(flags) = head.get(at + 9) else {
                    return true;
                };
                at = skip(at + 11 + table(*flags));
            }
            Some(_) => return false,
            None => return true,
        }
    }
}

/// Les documents Office modernes sont des ZIP dont le premier dossier trahit le type.
fn zip_family(head: &[u8]) -> Format {
    let has = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    if head.starts_with(b"PK\x03\x04") {
        if has(b"[Content_Types].xml") {
            for (folder, french, english) in [
                (&b"word/"[..], "Document Word", "Word document"),
                (b"xl/", "Classeur Excel", "Excel workbook"),
                (
                    b"ppt/",
                    "Présentation PowerPoint",
                    "PowerPoint presentation",
                ),
            ] {
                if has(folder) {
                    return Format::Named(french, english);
                }
            }
        }
        if has(b"mimetypeapplication/vnd.oasis.opendocument") {
            return Format::Named("Document OpenDocument", "OpenDocument file");
        }
    }
    Format::Zip
}

/// Dimensions lues dans l'en-tête, sans décoder. `None` si elles sont absentes.
pub fn dimensions(format: Format, head: &[u8]) -> Option<(u32, u32)> {
    let be16 = |o: usize| {
        head.get(o..o + 2)
            .map(|b| u32::from(u16::from_be_bytes([b[0], b[1]])))
    };
    let le16 = |o: usize| {
        head.get(o..o + 2)
            .map(|b| u32::from(u16::from_le_bytes([b[0], b[1]])))
    };
    let le24 = |o: usize| {
        head.get(o..o + 3)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], 0]))
    };
    let be32 = |o: usize| {
        head.get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let le32 = |o: usize| {
        head.get(o..o + 4)
            .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    match format {
        Format::Png => Some((be32(16)?, be32(20)?)),
        Format::Gif => Some((le16(6)?, le16(8)?)),
        Format::Bmp if le32(14)? == 12 => Some((le16(18)?, le16(20)?)),
        Format::Bmp => Some((le32(18)?.unsigned_abs(), le32(22)?.unsigned_abs())),
        Format::Webp => match head.get(12..16)? {
            b"VP8X" => Some((le24(24)? + 1, le24(27)? + 1)),
            b"VP8L" => {
                let bits = le32(21)? as u32;
                Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
            }
            b"VP8 " => Some((le16(26)? & 0x3FFF, le16(28)? & 0x3FFF)),
            _ => None,
        },
        Format::Jpeg => {
            let mut at = 2;
            loop {
                if *head.get(at)? != 0xFF {
                    return None;
                }
                match *head.get(at + 1)? {
                    0xFF => at += 1,
                    0x01 | 0xD0..=0xD8 => at += 2,
                    0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                        return Some((be16(at + 7)?, be16(at + 5)?))
                    }
                    0xD9 | 0xDA => return None,
                    _ => at += 2 + (be16(at + 2)?.max(2) as usize),
                }
            }
        }
        _ => None,
    }
}
