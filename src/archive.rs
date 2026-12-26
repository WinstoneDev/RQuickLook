//! Sommaire d'archive ZIP lu dans le répertoire central.
//!
//! Rien n'est décompressé : une archive récursive ou une bombe de décompression
//! n'est qu'une ligne de plus dans la liste.
use crate::preview::{Entry, Listing, PreviewError};
use crate::text::display_name;
use std::io::{Read, Seek, SeekFrom};

const END: &[u8] = b"PK\x05\x06";
const END_LEN: usize = 22;
/// Fin d'archive et commentaire maximal autorisé par le format.
const TAIL: u64 = 65_535 + END_LEN as u64;

pub fn list_zip(
    file: &mut (impl Read + Seek),
    max_entries: usize,
    max_directory: u64,
) -> Result<Listing, PreviewError> {
    let bad = |why: &str| PreviewError::Corrupt(why.into());
    let size = file.seek(SeekFrom::End(0))?;
    let tail_start = size.saturating_sub(TAIL);
    let tail = read_at(file, tail_start, TAIL)?;
    let end = tail
        .windows(END.len())
        .rposition(|w| w == END)
        .filter(|p| p + END_LEN <= tail.len())
        .ok_or_else(|| bad("fin d’archive absente"))?;

    let mut total = u64::from(u16_at(&tail, end + 10));
    let mut length = u64::from(u32_at(&tail, end + 12));
    let mut offset = u64::from(u32_at(&tail, end + 16));
    if (total == 0xFFFF || length == 0xFFFF_FFFF || offset == 0xFFFF_FFFF)
        && end >= 20
        && tail[end - 20..].starts_with(b"PK\x06\x07")
    {
        let record = read_at(file, u64_at(&tail, end - 12), 56)?;
        if record.len() < 56 || !record.starts_with(b"PK\x06\x06") {
            return Err(bad("en-tête ZIP64 invalide"));
        }
        total = u64_at(&record, 32);
        length = u64_at(&record, 40);
        offset = u64_at(&record, 48);
    }
    if offset.checked_add(length).is_none_or(|e| e > size) {
        return Err(bad("sommaire hors du fichier"));
    }

    let directory = read_at(file, offset, length.min(max_directory))?;
    let mut entries = Vec::new();
    let mut rest = &directory[..];
    while entries.len() < max_entries && rest.len() >= 46 && rest.starts_with(b"PK\x01\x02") {
        let bytes = u64::from(u32_at(rest, 24));
        let name_len = usize::from(u16_at(rest, 28));
        let next = 46 + name_len + usize::from(u16_at(rest, 30)) + usize::from(u16_at(rest, 32));
        let Some(name) = rest.get(46..46 + name_len) else {
            break;
        };
        // Les vieux noms en CP437 affichent des caractères de remplacement.
        let name = display_name(&String::from_utf8_lossy(name));
        entries.push(Entry {
            directory: name.ends_with('/'),
            size: (bytes != 0xFFFF_FFFF).then_some(bytes),
            name,
        });
        rest = rest.get(next..).unwrap_or_default();
    }
    if entries.is_empty() && total > 0 {
        return Err(bad("sommaire illisible"));
    }
    Ok(Listing {
        total: total.max(entries.len() as u64),
        entries,
    })
}

fn read_at(
    file: &mut (impl Read + Seek),
    offset: u64,
    limit: u64,
) -> Result<Vec<u8>, PreviewError> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from(u32_at(b, o)) | u64::from(u32_at(b, o + 4)) << 32
}
