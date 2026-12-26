//! Sous-titres posés à côté d'une vidéo : SubRip (.srt) et WebVTT (.vtt).
use std::path::{Path, PathBuf};

/// Au-delà, ce n'est plus un fichier de sous-titres.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CUES: usize = 20_000;
const MAX_TEXT: usize = 500;

/// Texte affiché entre deux instants, en millisecondes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

/// Lit les deux formats, triés par début. Un bloc incompréhensible est ignoré.
pub fn parse(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut lines = text.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        let Some((start, end)) = times(line) else {
            continue;
        };
        let mut said = String::new();
        while let Some(line) = lines.next_if(|l| !l.is_empty()) {
            let line = plain(line);
            let line = line.trim();
            if line.is_empty() || said.len() + line.len() > MAX_TEXT {
                continue;
            }
            if !said.is_empty() {
                said.push('\n');
            }
            said.push_str(line);
        }
        if end > start && !said.is_empty() {
            cues.push(Cue {
                start,
                end,
                text: said,
            });
        }
        if cues.len() == MAX_CUES {
            break;
        }
    }
    cues.sort_by_key(|c| c.start);
    cues
}

/// « 00:01:02,500 --> 00:01:04,000 », heures facultatives, réglages WebVTT ignorés.
fn times(line: &str) -> Option<(u64, u64)> {
    let (start, end) = line.split_once("-->")?;
    Some((
        instant(start.trim())?,
        instant(end.split_whitespace().next()?)?,
    ))
}

fn instant(text: &str) -> Option<u64> {
    let (clock, fraction) = text.split_once([',', '.']).unwrap_or((text, "0"));
    let mut seconds = 0u64;
    let mut parts = 0;
    for part in clock.split(':') {
        let value: u64 = part.trim().parse().ok().filter(|v| *v < 1000)?;
        seconds = seconds * 60 + value;
        parts += 1;
    }
    if !(2..=3).contains(&parts) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let millis: u64 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
    Some(seconds * 1000 + millis)
}

/// Retire balises `<i>` et consignes `{\an8}`, décode les entités courantes.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let close = match c {
            '<' => rest.find('>'),
            '{' if rest.starts_with("{\\") => rest.find('}'),
            _ => None,
        };
        if let Some(close) = close {
            rest = &rest[close + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    crate::text::display_name(&out)
}

/// Texte à montrer à cet instant ; plusieurs répliques simultanées s'empilent.
pub fn at(cues: &[Cue], seconds: f64) -> Option<String> {
    let now = (seconds.max(0.0) * 1000.0) as u64;
    let begun = cues.partition_point(|c| c.start <= now);
    // Une réplique très longue ne vaut pas un parcours complet à chaque image.
    let recent = &cues[begun.saturating_sub(16)..begun];
    let lines: Vec<&str> = recent
        .iter()
        .filter(|c| c.end > now)
        .map(|c| c.text.as_str())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Fichiers voisins possibles, par préférence : « film.srt », puis « film.fr.srt ».
pub fn beside(video: &Path, language: &str) -> Vec<PathBuf> {
    let Some(stem) = video.file_stem() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for middle in ["", language] {
        for extension in ["srt", "vtt"] {
            let mut name = stem.to_owned();
            if !middle.is_empty() {
                name.push(".");
                name.push(middle);
            }
            name.push(".");
            name.push(extension);
            found.push(video.with_file_name(name));
        }
    }
    found
}
