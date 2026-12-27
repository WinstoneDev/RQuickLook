//! Décodage et assainissement du texte, sans dépendance.
use std::borrow::Cow;

/// Caractères qui réordonnent l'affichage et peuvent masquer une extension ou du code.
fn reorders_display(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// Nom affichable : une ligne, sans contrôle ni inversion de lecture.
pub fn display_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_control() || reorders_display(c) {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

/// Décode un extrait. Renvoie `None` si le contenu n'est pas du texte.
///
/// `cut` indique que l'extrait s'arrête avant la fin du fichier : un caractère
/// coupé en deux à la limite est alors retiré au lieu d'être signalé invalide.
pub fn decode(bytes: &[u8], cut: bool) -> Option<(String, &'static str)> {
    let (raw, encoding): (Cow<str>, _) = if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        (String::from_utf8_lossy(trim_utf8(rest, cut)), "UTF-8 (BOM)")
    } else if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        (utf16(rest, u16::from_le_bytes, cut).into(), "UTF-16 LE")
    } else if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        (utf16(rest, u16::from_be_bytes, cut).into(), "UTF-16 BE")
    } else if bytes.contains(&0) {
        match guess_utf16(bytes)? {
            true => (utf16(bytes, u16::from_le_bytes, cut).into(), "UTF-16 LE"),
            false => (utf16(bytes, u16::from_be_bytes, cut).into(), "UTF-16 BE"),
        }
    } else {
        match std::str::from_utf8(trim_utf8(bytes, cut)) {
            Ok(s) => (s.into(), "UTF-8"),
            Err(_) => (windows_1252(bytes).into(), "Windows-1252"),
        }
    };
    clean(&raw).map(|text| (text, encoding))
}

/// Retire une séquence UTF-8 inachevée en fin d'extrait.
fn trim_utf8(bytes: &[u8], cut: bool) -> &[u8] {
    if !cut {
        return bytes;
    }
    match std::str::from_utf8(bytes) {
        Err(e) if e.error_len().is_none() => &bytes[..e.valid_up_to()],
        _ => bytes,
    }
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16, cut: bool) -> String {
    let mut units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| read(*pair))
        .collect();
    if cut && units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

/// UTF-16 sans BOM : `Some(true)` pour petit-boutiste, `None` si c'est du binaire.
fn guess_utf16(bytes: &[u8]) -> Option<bool> {
    let sample = &bytes[..bytes.len().min(4096) & !1];
    if sample.len() < 16 {
        return None;
    }
    let pairs = sample.len() / 2;
    let zeros = |offset: usize| {
        sample
            .iter()
            .skip(offset)
            .step_by(2)
            .filter(|b| **b == 0)
            .count()
    };
    match (zeros(0), zeros(1)) {
        (0, high) if high * 10 >= pairs * 7 => Some(true),
        (high, 0) if high * 10 >= pairs * 7 => Some(false),
        _ => None,
    }
}

pub(crate) fn windows_1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect()
}

/// Normalise les fins de ligne et retire les contrôles. `None` s'ils dominent.
fn clean(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let (mut total, mut dropped) = (0usize, 0usize);
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        total += 1;
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\r' => out.push('\n'),
            '\n' | '\t' => out.push(c),
            '\u{0C}' => {}
            c if c.is_control() => dropped += 1,
            c if reorders_display(c) => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
    (dropped * 10 <= total * 3).then_some(out)
}
