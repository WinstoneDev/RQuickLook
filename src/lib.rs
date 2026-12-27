//! Noyau de RQuickLook : règles et types, sans appel Windows ni code `unsafe`.
#![forbid(unsafe_code)]

pub mod archive;
pub mod cache;
pub mod config;
pub mod dialog;
pub mod highlight;
pub mod keys;
pub mod lang;
pub mod layout;
pub mod marking;
pub mod office;
pub mod page;
pub mod playback;
pub mod preview;
pub mod provider;
pub mod search;
pub mod selection;
pub mod session;
pub mod sniff;
pub mod subtitles;
pub mod text;
pub mod update;
pub mod wire;

use std::io::Read;

/// Extrait affiché par l'outil de diagnostic.
const CLI_LIMIT: usize = 65_536;

/// Aperçu textuel d'un contenu, pour l'outil de diagnostic.
pub fn preview(data: &[u8]) -> String {
    let cut = data.len() > CLI_LIMIT;
    let bytes = &data[..data.len().min(CLI_LIMIT)];
    let format = sniff::detect(bytes);
    if format != sniff::Format::Unknown {
        return format.label().into();
    }
    match text::decode(bytes, cut) {
        Some((mut text, _)) => {
            if cut {
                text.push_str("\n[… extrait limité …]");
            }
            text
        }
        None => format.label().into(),
    }
}

/// Point d'entrée de l'outil de diagnostic : un chemin, un aperçu textuel.
pub fn run(args: &[String]) -> Result<String, String> {
    let path = args.first().ok_or("Arguments manquants")?;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Fichier requis".into());
    }
    let mut bytes = Vec::new();
    file.take(CLI_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(preview(&bytes))
}
